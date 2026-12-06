#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assistant;
mod deco;
mod epg;
mod settings;
mod store;
mod stream;
mod ts;
mod xml;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::{header, HeaderValue, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::middleware::{self, Next};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Mutex, RwLock};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use deco::{Deco, DecoError};
use settings::SettingsStore;
use store::Store;
use stream::Hub;
use ts::AudioTrack;

const MAX_BODY: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub defaults: settings::Settings,
}

fn portable_data_dir() -> PathBuf {
    if let Ok(value) = std::env::var("KUA_DATA_DIR") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
}

#[derive(rust_embed::RustEmbed)]
#[folder = "static/"]
struct Assets;

async fn asset(uri: axum::http::Uri) -> Response {
    let raw = uri.path().trim_start_matches('/');
    let path = if raw.is_empty() { "index.html" } else { raw };
    match Assets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            let kind = HeaderValue::from_str(mime.as_ref())
                .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, kind),
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                ],
                content.data.into_owned(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(windows)]
static FFMPEG_BYTES: &[u8] = include_bytes!("../assets/ffmpeg.exe");

/// ffmpeg del sistema, junto al .exe o, en Windows, extraído del propio ejecutable.
fn ensure_ffmpeg(data_dir: &std::path::Path) -> PathBuf {
    if let Ok(value) = std::env::var("FFMPEG") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join(name);
            if beside.is_file() {
                return beside;
            }
        }
    }
    #[cfg(windows)]
    {
        let target = data_dir.join("bin").join("ffmpeg.exe");
        if !target.is_file() {
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&target, FFMPEG_BYTES);
        }
        if target.is_file() {
            return target;
        }
    }
    PathBuf::from(name)
}

/// Los ffmpeg hijos mueren con el proceso: al cerrar la app no queda ningún stream vivo.
#[cfg(windows)]
fn tie_children_to_process() {
    use win32job::{ExtendedLimitInfo, Job};
    if let Ok(job) = Job::create() {
        let mut info = ExtendedLimitInfo::new();
        info.limit_kill_on_job_close();
        if job.set_extended_limit_info(&mut info).is_ok() && job.assign_current_process().is_ok() {
            // El handle debe seguir abierto: al cerrarse, Windows mata a los hijos.
            std::mem::forget(job);
        }
    }
}

fn init_logging(data_dir: &std::path::Path) {
    #[cfg(windows)]
    {
        if let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(data_dir.join("kuaenigma2rs.log"))
        {
            tracing_subscriber::fmt()
                .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
                .with_writer(std::sync::Mutex::new(file))
                .init();
            return;
        }
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();
}

impl Config {
    fn from_env() -> Self {
        fn env(name: &str, default: &str) -> String {
            std::env::var(name).unwrap_or_else(|_| default.to_string())
        }
        fn num(name: &str, default: u16) -> u16 {
            std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
        }
        let mut defaults = settings::Settings::default();
        defaults.e2_host = env("E2_HOST", "");
        defaults.e2_port = num("E2_PORT", 888);
        defaults.e2_stream_port = num("E2_STREAM_PORT", 8001);
        defaults.e2_bouquet = env("E2_BOUQUET", &defaults.e2_bouquet);
        Self {
            host: env("KUA_HOST", "0.0.0.0"),
            port: num("KUA_PORT", 8790),
            data_dir: portable_data_dir(),
            defaults,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedTracks {
    tracks: Vec<AudioTrack>,
    default: usize,
    #[serde(default)]
    mode: String,
}

struct App {
    cfg: Arc<Config>,
    settings: Arc<RwLock<SettingsStore>>,
    store: Arc<RwLock<Store>>,
    hub: Arc<Hub>,
    about: Arc<Mutex<Option<deco::About>>>,
    tracks: Arc<Mutex<HashMap<String, CachedTracks>>>,
    tracks_path: PathBuf,
    probe_lock: Arc<Mutex<()>>,
}

impl App {
    fn new(cfg: Config) -> Self {
        let settings_path = cfg.data_dir.join("settings.json");
        let settings = SettingsStore::load(settings_path, cfg.defaults.clone());
        let store = Store::load(&cfg.data_dir);
        let tracks_path = cfg.data_dir.join("tracks.json");
        let tracks = std::fs::read_to_string(&tracks_path)
            .ok()
            .and_then(|text| serde_json::from_str::<HashMap<String, CachedTracks>>(&text).ok())
            .unwrap_or_default();
        Self {
            cfg: Arc::new(cfg),
            settings: Arc::new(RwLock::new(settings)),
            store: Arc::new(RwLock::new(store)),
            hub: Hub::new(),
            about: Arc::new(Mutex::new(None)),
            tracks: Arc::new(Mutex::new(tracks)),
            tracks_path,
            probe_lock: Arc::new(Mutex::new(())),
        }
    }

    async fn deco(&self) -> Deco {
        let s = self.settings.read().await;
        Deco::new(
            &s.current.e2_host,
            s.current.e2_port,
            s.current.e2_stream_port,
            &s.current.e2_user,
            &s.current.e2_password,
        )
    }

    async fn configured(&self) -> bool {
        !self.settings.read().await.current.e2_host.is_empty()
    }

    async fn about(&self) -> Result<deco::About, DecoError> {
        let mut slot = self.about.lock().await;
        if let Some(about) = slot.as_ref() {
            return Ok(about.clone());
        }
        let deco = self.deco().await;
        let about = deco.about().await?;
        *slot = Some(about.clone());
        Ok(about)
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fail(code: StatusCode, message: impl Into<String>) -> (StatusCode, Json<Value>) {
    (code, Json(json!({ "error": message.into() })))
}

fn sanitize_ref(reference: &str) -> bool {
    !reference.is_empty()
        && reference.len() <= 200
        && reference.contains(':')
        && reference
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == ':')
}

async fn sync_channels(app: &App) -> Result<usize, String> {
    let (deco, bouquet) = {
        let s = app.settings.read().await;
        (
            Deco::new(
                &s.current.e2_host,
                s.current.e2_port,
                s.current.e2_stream_port,
                &s.current.e2_user,
                &s.current.e2_password,
            ),
            s.current.e2_bouquet.clone(),
        )
    };
    if deco.host.is_empty() {
        return Err("falta la dirección del deco".into());
    }
    let list = deco.channels(&bouquet).await.map_err(|e| e.to_string())?;
    let count = list.len();
    {
        let mut store = app.store.write().await;
        store.channels = list;
        let t = now();
        store.meta.checked = Some(t);
        store.meta.updated = Some(t);
        store.meta.error = None;
        store.meta.bouquet = bouquet;
        store.meta.count = count;
        store.apply_epg_map();
        store.save_channels();
    }
    Ok(count)
}

async fn sync_epg(app: &App) -> Result<usize, String> {
    let (map_url, guide_url, enabled) = {
        let s = app.settings.read().await;
        (
            s.current.epg_map_source.clone(),
            s.current.epg_source.clone(),
            s.current.epg_enabled,
        )
    };
    if !enabled {
        return Ok(0);
    }
    let map_body = epg::gunzip(epg::fetch(&map_url, 15_000_000).await?)?;
    let mapping = epg::parse_map(&map_body);
    let guide_body = epg::gunzip(epg::fetch(&guide_url, 15_000_000).await?)?;
    let guide = epg::parse_xmltv(&guide_body, now());
    let mut store = app.store.write().await;
    store.epg_map = mapping;
    for channel in &mut store.channels {
        if channel.epg.is_empty() {
            if let Some(id) = guide.names.get(&epg::normalize(&channel.name)) {
                channel.epg = id.clone();
            }
        }
    }
    store.apply_epg_map();
    store.epg = guide.programmes;
    store.epg_meta.checked = Some(now());
    store.epg_meta.updated = Some(now());
    store.epg_meta.error = None;
    store.epg_meta.channels = store.channels.iter().filter(|c| !c.epg.is_empty()).count();
    let count = store.epg_meta.channels;
    store.save_channels();
    store.save_map();
    Ok(count)
}

async fn background(app: Arc<App>) {
    let mut last_channels = 0i64;
    let mut last_epg = 0i64;
    loop {
        let (configured, minutes, epg_enabled, epg_hours) = {
            let s = app.settings.read().await;
            (
                !s.current.e2_host.is_empty(),
                s.current.update_minutes as i64 * 60,
                s.current.epg_enabled,
                s.current.epg_hours as i64 * 3600,
            )
        };
        let t = now();
        if configured && (last_channels == 0 || t - last_channels >= minutes) {
            match sync_channels(&app).await {
                Ok(count) => {
                    tracing::info!("canales al día: {count}");
                    last_channels = t;
                }
                Err(e) => {
                    tracing::warn!("no se pudo leer la lista del deco: {e}");
                    let mut store = app.store.write().await;
                    store.meta.error = Some(e);
                    store.save_channels();
                    last_channels = t - minutes + 300;
                }
            }
        }
        if epg_enabled && (last_epg == 0 || t - last_epg >= epg_hours) {
            match sync_epg(&app).await {
                Ok(count) => {
                    tracing::info!("guía al día: {count} canales");
                    last_epg = t;
                }
                Err(e) => {
                    tracing::warn!("no se pudo descargar la guía: {e}");
                    let mut store = app.store.write().await;
                    store.epg_meta.error = Some(e);
                    last_epg = t - epg_hours + 600;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

// ---------------------------------------------------------------- API

async fn version() -> Json<Value> {
    Json(json!({
        "name": "kuaenigma-rs",
        "version": env!("CARGO_PKG_VERSION"),
        "engine": "rust",
    }))
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "pid": std::process::id() }))
}

async fn channels(State(app): State<Arc<App>>) -> Response {
    let store = app.store.read().await;
    let cached = app.tracks.lock().await;
    let channels: Vec<Value> = store
        .channels
        .iter()
        .map(|c| {
            let extra = cached.get(&c.id);
            json!({
                "id": c.id,
                "name": c.name,
                "ref": c.id,
                "kind": "tv",
                "category": c.category,
                "group": c.bouquet,
                "logo": c.logo,
                "epg": store.epg_id_of(c),
                "tracks": extra.map(|t| t.tracks.clone()).unwrap_or_default(),
                "audio_default": extra.map(|t| t.default).unwrap_or(0),
                "mode": extra.map(|t| t.mode.clone()).unwrap_or_default(),
                "sources": [{ "u": format!("/stream?ref={}", urlencoding::encode(&c.id)) }],
            })
        })
        .collect();
    let mut meta = json!(store.meta);
    meta["epg"] = json!(store.epg_meta);
    meta["version"] = json!(env!("CARGO_PKG_VERSION"));
    let ai = app.settings.read().await.current.ai_enabled;
    meta["ai"] = json!(ai);
    Json(json!({ "meta": meta, "channels": channels })).into_response()
}

async fn status(State(app): State<Arc<App>>) -> Response {
    if !app.configured().await {
        return fail(StatusCode::BAD_REQUEST, "falta la dirección del deco").into_response();
    }
    match app.about().await {
        Ok(about) => {
            let deco = app.deco().await;
            // `getcurrent` es la prueba viva: el modelo cacheado no dice si el deco sigue ahí.
            match deco.current().await {
                Ok(current) => {
                    let s = app.settings.read().await;
                    Json(json!({
                        "ok": true,
                        "about": about,
                        "current": { "ref": current.0, "name": current.1 },
                        "bouquet": s.current.e2_bouquet,
                        "stream": deco.stream_base(),
                        "host": deco.host,
                    }))
                    .into_response()
                }
                Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            }
        }
        Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

async fn bouquets(State(app): State<Arc<App>>) -> Response {
    let deco = app.deco().await;
    if deco.host.is_empty() {
        return fail(StatusCode::BAD_REQUEST, "falta la dirección del deco").into_response();
    }
    match deco.bouquets().await {
        Ok(list) => Json(json!({ "bouquets": list })).into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

async fn refresh(State(app): State<Arc<App>>) -> Response {
    match sync_channels(&app).await {
        Ok(count) => {
            let epg_result = sync_epg(&app).await;
            let (epg_count, epg_error) = match epg_result {
                Ok(n) => (n, Value::Null),
                Err(e) => (0, json!(e)),
            };
            Json(json!({
                "ok": true,
                "count": count,
                "epg": { "channels": epg_count, "error": epg_error },
            }))
            .into_response()
        }
        Err(e) => fail(StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

async fn epg_now(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let store = app.store.read().await;
    let t = now();
    if let Some(id) = query.get("id").filter(|v| !v.is_empty()) {
        return Json(store.guide(id, t)).into_response();
    }
    Json(store.upcoming(t)).into_response()
}

/// Lee el PMT del canal sin reproducirlo: alcanza con los primeros paquetes, aunque el vídeo venga cifrado.
async fn probe_tracks(deco: &Deco, reference: &str) -> Option<Vec<AudioTrack>> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .no_proxy()
        .build()
        .ok()?;
    let mut request = client.get(format!("{}/{}", deco.stream_base(), reference));
    if !deco.user.is_empty() {
        request = request.basic_auth(&deco.user, Some(&deco.password));
    }
    let mut response = request.send().await.ok()?;
    let deadline = Instant::now() + Duration::from_millis(3000);
    let mut data: Vec<u8> = Vec::with_capacity(300_000);
    while Instant::now() < deadline && data.len() < 600_000 {
        let left = deadline.saturating_duration_since(Instant::now());
        let chunk = match tokio::time::timeout(left, response.chunk()).await {
            Ok(Ok(Some(chunk))) => chunk,
            _ => break,
        };
        data.extend_from_slice(&chunk);
        let probe = ts::parse_probe(&data, reference);
        if probe.pmt_pid != 0 && !probe.audio_tracks.is_empty() {
            return Some(probe.audio_tracks);
        }
    }
    let probe = ts::parse_probe(&data, reference);
    (!probe.audio_tracks.is_empty()).then_some(probe.audio_tracks)
}

async fn epg_grid(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let from: i64 = query.get("from").and_then(|v| v.parse().ok()).unwrap_or(0);
    let to: i64 = query.get("to").and_then(|v| v.parse().ok()).unwrap_or(0);
    if from <= 0 || to <= from || to - from > 8 * 86_400 {
        return fail(StatusCode::BAD_REQUEST, "rango de guía no válido").into_response();
    }
    let store = app.store.read().await;
    let mut channels = Vec::new();
    for channel in &store.channels {
        let epg_id = store.epg_id_of(channel);
        if epg_id.is_empty() {
            continue;
        }
        let programmes: Vec<&store::Programme> = store
            .epg
            .get(&epg_id)
            .map(|list| list.iter().filter(|p| p.end > from && p.start < to).collect())
            .unwrap_or_default();
        if programmes.is_empty() {
            continue;
        }
        channels.push(json!({
            "id": channel.id,
            "name": channel.name,
            "logo": channel.logo,
            "category": channel.category,
            "epg": epg_id,
            "programmes": programmes,
        }));
    }
    Json(json!({ "from": from, "to": to, "channels": channels })).into_response()
}

async fn tracks(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let reference = query.get("ref").cloned().unwrap_or_default();
    let probe = query.get("probe").map(|v| v == "1").unwrap_or(false);
    if !sanitize_ref(&reference) {
        return Json(json!({ "tracks": [], "default": 0 })).into_response();
    }
    {
        let cache = app.tracks.lock().await;
        if let Some(t) = cache.get(&reference) {
            return Json(json!({ "tracks": t.tracks, "default": t.default, "mode": t.mode })).into_response();
        }
    }
    if probe && !app.hub.active(&reference) {
        let _guard = app.probe_lock.lock().await;
        {
            let cache = app.tracks.lock().await;
            if let Some(t) = cache.get(&reference) {
                return Json(json!({ "tracks": t.tracks, "default": t.default, "mode": t.mode })).into_response();
            }
        }
        let deco = app.deco().await;
        if let Some(tracks) = probe_tracks(&deco, &reference).await {
            let entry = CachedTracks {
                tracks: tracks.clone(),
                default: 0,
                mode: String::new(),
            };
            let mut cache = app.tracks.lock().await;
            cache.insert(reference.clone(), entry);
            if let Ok(text) = serde_json::to_string(&*cache) {
                let _ = std::fs::write(&app.tracks_path, text);
            }
            return Json(json!({ "tracks": tracks, "default": 0, "mode": "" })).into_response();
        }
    }
    Json(json!({ "tracks": [], "default": 0 })).into_response()
}

async fn stop(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let reference = query.get("ref").cloned().unwrap_or_default();
    if !sanitize_ref(&reference) {
        return fail(StatusCode::BAD_REQUEST, "canal no válido").into_response();
    }
    let stopped = app.hub.stop(&reference);
    Json(json!({ "ok": true, "stopped": stopped })).into_response()
}

async fn timers(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let deco = app.deco().await;
    match deco.timers().await {
        Ok(mut list) => {
            if let Some(reference) = query.get("ref").filter(|v| !v.is_empty()) {
                list.retain(|t| &t.reference == reference);
            }
            Json(json!({ "timers": list })).into_response()
        }
        Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

async fn add_timer(State(app): State<Arc<App>>, body: String) -> Response {
    let Ok(payload) = serde_json::from_str::<Value>(&body) else {
        return fail(StatusCode::BAD_REQUEST, "JSON no válido").into_response();
    };
    let Some(reference) = payload.get("ref").and_then(Value::as_str) else {
        return fail(StatusCode::BAD_REQUEST, "canal no válido").into_response();
    };
    if !sanitize_ref(reference) {
        return fail(StatusCode::BAD_REQUEST, "canal no válido").into_response();
    }
    let (Some(begin), Some(end)) = (
        payload.get("begin").and_then(Value::as_i64),
        payload.get("end").and_then(Value::as_i64),
    ) else {
        return fail(StatusCode::BAD_REQUEST, "horas no válidas").into_response();
    };
    let t = now();
    if begin < t - 600 || end <= begin || end - begin > 86_400 || begin > t + 40 * 86_400 {
        return fail(StatusCode::BAD_REQUEST, "el horario del programa no es válido").into_response();
    }
    let name = payload.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if name.is_empty() {
        return fail(StatusCode::BAD_REQUEST, "falta el nombre del programa").into_response();
    }
    let description = payload.get("description").and_then(Value::as_str).unwrap_or("");
    let deco = app.deco().await;
    if let Ok(list) = deco.timers().await {
        if list.iter().any(|x| x.reference == reference && (x.begin - begin).abs() <= 90) {
            return fail(StatusCode::CONFLICT, "ese programa ya está programado").into_response();
        }
    }
    match deco.add_timer(reference, begin, end, &name, description).await {
        Ok(()) => Json(json!({
            "ok": true,
            "timer": { "ref": reference, "begin": begin, "end": end, "name": name }
        }))
        .into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

async fn delete_timer(State(app): State<Arc<App>>, body: String) -> Response {
    let Ok(payload) = serde_json::from_str::<Value>(&body) else {
        return fail(StatusCode::BAD_REQUEST, "JSON no válido").into_response();
    };
    let Some(reference) = payload.get("ref").and_then(Value::as_str) else {
        return fail(StatusCode::BAD_REQUEST, "canal no válido").into_response();
    };
    let (Some(begin), Some(end)) = (
        payload.get("begin").and_then(Value::as_i64),
        payload.get("end").and_then(Value::as_i64),
    ) else {
        return fail(StatusCode::BAD_REQUEST, "horas no válidas").into_response();
    };
    let deco = app.deco().await;
    match deco.delete_timer(reference, begin, end).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

async fn recordings(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let dir = query.get("dir").cloned().unwrap_or_default();
    if dir.contains("..") || (!dir.is_empty() && !dir.starts_with('/')) {
        return fail(StatusCode::BAD_REQUEST, "carpeta no válida").into_response();
    }
    let deco = app.deco().await;
    match deco.movies(&dir).await {
        Ok(page) => Json(page).into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

async fn recording(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let Some(file) = query
        .get("file")
        .filter(|f| f.starts_with('/') && !f.contains(".."))
    else {
        return fail(StatusCode::BAD_REQUEST, "grabación no válida").into_response();
    };
    let start: u64 = query.get("start").and_then(|v| v.parse().ok()).unwrap_or(0).min(86_400);
    let deco = app.deco().await;
    match app.hub.open_recording(&deco, file, start).await {
        Ok(opened) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("video/mp2t")),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
            opened.body,
        )
            .into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

fn image_type(body: &[u8]) -> Option<&'static str> {
    if body.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if body.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else {
        None
    }
}

async fn picon(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let Some(reference) = query.get("ref").filter(|r| r.contains(':')) else {
        return fail(StatusCode::BAD_REQUEST, "falta ref").into_response();
    };
    let deco = app.deco().await;
    let dir = app.cfg.data_dir.join("picons");
    let file = dir.join(format!("{}.img", deco::picon_name(reference)));
    let fresh = std::fs::metadata(&file)
        .and_then(|meta| meta.modified())
        .map(|modified| modified.elapsed().map(|age| age.as_secs() < 7 * 86400).unwrap_or(false))
        .unwrap_or(false);
    if fresh {
        if let Ok(body) = std::fs::read(&file) {
            if let Some(kind) = image_type(&body) {
                return (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, HeaderValue::from_static(kind)),
                        (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400")),
                    ],
                    body,
                )
                    .into_response();
            }
        }
    }
    let path = format!("/picon/{}.png", deco::picon_name(reference));
    let Ok(body) = deco.fetch(&path, &[]).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(kind) = image_type(&body) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&file, &body);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(kind)),
            (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400")),
        ],
        body,
    )
        .into_response()
}

async fn stream(State(app): State<Arc<App>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let reference = query.get("ref").cloned().unwrap_or_default();
    if !sanitize_ref(&reference) {
        return fail(StatusCode::BAD_REQUEST, "canal no válido").into_response();
    }
    {
        let store = app.store.read().await;
        if store.find(&reference).is_none() {
            return fail(StatusCode::NOT_FOUND, "canal desconocido").into_response();
        }
    }
    let audio = query.get("a").and_then(|v| v.parse::<usize>().ok());
    let low = query.get("q").map(|v| v == "low").unwrap_or(false);
    let (deco, mut mode, deinterlace, scaler, aspect, low_power) = {
        let s = app.settings.read().await;
        (
            Deco::new(
                &s.current.e2_host,
                s.current.e2_port,
                s.current.e2_stream_port,
                &s.current.e2_user,
                &s.current.e2_password,
            ),
            s.current.video_mode.clone(),
            s.current.video_deinterlace.clone(),
            s.current.video_scaler.clone(),
            s.current.video_aspect.clone(),
            s.current.low_power,
        )
    };
    if low_power {
        mode = "direct".into();
    }
    match app
        .hub
        .open(&deco, &reference, audio, low, &mode, &deinterlace, &scaler, &aspect, low_power)
        .await
    {
        Ok(opened) => {
            {
                let mut cache = app.tracks.lock().await;
                cache.insert(
                    reference.clone(),
                    CachedTracks {
                        tracks: opened.probe.audio_tracks.clone(),
                        default: opened.probe.audio_default,
                        mode: opened.mode.to_string(),
                    },
                );
                if let Ok(text) = serde_json::to_string(&*cache) {
                    let _ = std::fs::write(&app.tracks_path, text);
                }
            }
            tracing::info!(
                "stream {} · {} · {} ({}, directo={}, copiable={}, {} pistas)",
                reference,
                opened.mode,
                opened.probe.vcodec,
                opened.probe.acodecs.join(","),
                opened.probe.direct,
                opened.probe.copyable,
                opened.probe.audio_tracks.len()
            );
            let mode_value = match opened.mode {
                "direct" => "direct",
                "remux" => "remux",
                _ => "transcode",
            };
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, HeaderValue::from_static("video/mp2t")),
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
                    (
                        header::HeaderName::from_static("x-kua-mode"),
                        HeaderValue::from_static(mode_value),
                    ),
                ],
                opened.body,
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!("stream {reference}: {e}");
            fail(StatusCode::BAD_GATEWAY, e).into_response()
        }
    }
}

fn catalogue(store: &Store) -> String {
    let t = now();
    store
        .channels
        .iter()
        .take(220)
        .map(|c| {
            let id = store.epg_id_of(c);
            let now_title = store
                .epg
                .get(&id)
                .and_then(|list| list.iter().find(|p| p.start <= t && p.end > t))
                .map(|p| p.title.clone())
                .unwrap_or_default();
            if now_title.is_empty() {
                format!("- {} | {} | {}", c.id, c.name, c.category)
            } else {
                format!("- {} | {} | {} | ahora: {}", c.id, c.name, c.category, now_title)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn ask_ai(State(app): State<Arc<App>>, body: String) -> Response {
    let settings = app.settings.read().await.current.clone();
    if !settings.ai_enabled {
        return fail(StatusCode::NOT_FOUND, "la IA está desactivada (Ajustes ▸ Asistente de IA)").into_response();
    }
    let Ok(payload) = serde_json::from_str::<Value>(&body) else {
        return fail(StatusCode::BAD_REQUEST, "JSON no válido").into_response();
    };
    let question = payload.get("q").and_then(Value::as_str).unwrap_or("");
    let (catalog, ids) = {
        let store = app.store.read().await;
        (catalogue(&store), store.channels.iter().map(|c| c.id.clone()).collect::<Vec<_>>())
    };
    match assistant::ask(&settings, &catalog, question, &ids).await {
        Ok(reply) => Json(reply).into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

async fn test_ai(State(app): State<Arc<App>>) -> Response {
    let settings = app.settings.read().await.current.clone();
    match assistant::list_models(&settings).await {
        Ok(models) => Json(json!({ "ok": true, "models": models })).into_response(),
        Err(e) => Json(json!({ "ok": false, "error": e })).into_response(),
    }
}

async fn stats(State(app): State<Arc<App>>) -> Json<Value> {
    let rss_kb = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()))
        })
        .unwrap_or(0);
    let mut ffmpeg = 0u32;
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let path = entry.path().join("comm");
            if let Ok(comm) = std::fs::read_to_string(path) {
                if comm.trim() == "ffmpeg" {
                    ffmpeg += 1;
                }
            }
        }
    }
    Json(json!({
        "streams": app.hub.count(),
        "ffmpeg": ffmpeg,
        "rss_mb": (rss_kb as f64 / 1024.0 * 10.0).round() / 10.0,
    }))
}

async fn get_settings(State(app): State<Arc<App>>) -> Response {
    Json(app.settings.read().await.snapshot()).into_response()
}

async fn post_settings(State(app): State<Arc<App>>, body: String) -> Response {
    if body.len() > MAX_BODY {
        return fail(StatusCode::PAYLOAD_TOO_LARGE, "cuerpo demasiado grande").into_response();
    }
    let Ok(payload) = serde_json::from_str::<Value>(&body) else {
        return fail(StatusCode::BAD_REQUEST, "JSON no válido").into_response();
    };
    let changes = payload.get("changes").cloned().unwrap_or(Value::Null);
    let (changed, snapshot) = {
        let mut settings = app.settings.write().await;
        match settings.update(&changes) {
            Ok(changed) => (changed, settings.snapshot()),
            Err(errors) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "errors": errors })),
                )
                    .into_response()
            }
        }
    };
    *app.about.lock().await = None;
    if changed.iter().any(|n| {
        matches!(
            n.as_str(),
            "e2_host" | "e2_port" | "e2_stream_port" | "e2_user" | "e2_password" | "e2_bouquet"
        )
    }) {
        let app2 = Arc::clone(&app);
        tokio::spawn(async move {
            if let Err(e) = sync_channels(&app2).await {
                tracing::warn!("tras cambiar el deco: {e}");
            }
        });
    }
    if changed.iter().any(|n| n.starts_with("epg_")) {
        let app2 = Arc::clone(&app);
        tokio::spawn(async move {
            let _ = sync_epg(&app2).await;
        });
    }
    Json(json!({ "ok": true, "changed": changed, "settings": snapshot })).into_response()
}

async fn test_deco(State(app): State<Arc<App>>, body: String) -> Response {
    let payload: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let current = app.settings.read().await.current.clone();
    let deco = Deco::new(
        payload.get("e2_host").and_then(Value::as_str).unwrap_or(&current.e2_host),
        payload
            .get("e2_port")
            .and_then(Value::as_u64)
            .map(|v| v as u16)
            .unwrap_or(current.e2_port),
        payload
            .get("e2_stream_port")
            .and_then(Value::as_u64)
            .map(|v| v as u16)
            .unwrap_or(current.e2_stream_port),
        payload.get("e2_user").and_then(Value::as_str).unwrap_or(&current.e2_user),
        payload
            .get("e2_password")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .unwrap_or(&current.e2_password),
    );
    match deco.about().await {
        Ok(about) => {
            let bouquets = deco.bouquets().await.unwrap_or_default();
            Json(json!({ "ok": true, "about": about, "bouquets": bouquets })).into_response()
        }
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })).into_response(),
    }
}

fn host_only(value: &str) -> String {
    let value = value.trim().to_lowercase();
    let rest = match value.split_once("://") {
        Some((_, rest)) => rest,
        None => value.as_str(),
    };
    let rest = rest.split('/').next().unwrap_or(rest);
    if let Some(stripped) = rest.strip_prefix('[') {
        // IPv6 entre corchetes: se conserva el corchete, se descarta el puerto.
        if let Some(end) = stripped.find(']') {
            return format!("[{}]", &stripped[..end]);
        }
    }
    rest.split(':').next().unwrap_or(rest).to_string()
}

fn is_loopback(name: &str) -> bool {
    matches!(name, "localhost" | "127.0.0.1" | "::1" | "[::1]")
}

/// Reglas del guardián de origen del proyecto original, adaptadas a Rust.
/// Devuelve `Err(mensaje)` cuando la petición debe rechazarse.
#[allow(clippy::too_many_arguments)]
fn origin_verdict(
    method: &str,
    path: &str,
    fetch_site: Option<&str>,
    fetch_mode: Option<&str>,
    fetch_dest: Option<&str>,
    origin: Option<&str>,
    host: Option<&str>,
    loopback_only: bool,
) -> Result<(), &'static str> {
    let site = fetch_site.unwrap_or("same-origin");
    let sensitive = path.starts_with("/api/")
        || path.starts_with("/proxy")
        || path.starts_with("/stream")
        || path.starts_with("/rec")
        || path.starts_with("/picon");
    let incoming_link = matches!(method, "GET" | "HEAD")
        && fetch_mode == Some("navigate")
        && fetch_dest == Some("document")
        && !sensitive;
    if !incoming_link && !matches!(site, "same-origin" | "none") {
        return Err("petición de otro origen");
    }

    let host_name = host.map(host_only).unwrap_or_default();
    if loopback_only && !is_loopback(&host_name) {
        return Err("host no permitido");
    }

    if let Some(origin) = origin {
        let origin_host = host_only(origin);
        if origin_host != host_name {
            return Err("origen no permitido");
        }
    }
    Ok(())
}

async fn origin_guard(
    State(app): State<Arc<App>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let headers = request.headers();
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let loopback_only = matches!(app.cfg.host.as_str(), "127.0.0.1" | "localhost" | "::1");
    match origin_verdict(
        request.method().as_str(),
        request.uri().path(),
        text("sec-fetch-site"),
        text("sec-fetch-mode"),
        text("sec-fetch-dest"),
        text("origin"),
        text("host"),
        loopback_only,
    ) {
        Ok(()) => next.run(request).await,
        Err(message) => fail(StatusCode::FORBIDDEN, message).into_response(),
    }
}

const CSP: &str = "default-src 'self'; img-src 'self' data:; font-src 'self' data:; media-src 'self' blob:; \
connect-src 'self'; worker-src 'self' blob:; script-src 'self'; style-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

async fn security(request: Request<axum::body::Body>, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    response
}

fn build_router(app: &Arc<App>) -> Router {
    let guard_state = Arc::clone(app);
    Router::new()
        .route("/api/version", get(version))
        .route("/api/health", get(health))
        .route("/api/status", get(status))
        .route("/api/bouquets", get(bouquets))
        .route("/api/channels", get(channels))
        .route("/api/refresh", post(refresh))
        .route("/api/epg", get(epg_now))
        .route("/api/tracks", get(tracks))
        .route("/api/epg/grid", get(epg_grid))
        .route("/api/stop", post(stop))
        .route("/api/timers", get(timers).post(add_timer))
        .route("/api/timers/delete", post(delete_timer))
        .route("/api/recordings", get(recordings))
        .route("/api/settings", get(get_settings).post(post_settings))
        .route("/api/settings/test/deco", post(test_deco))
        .route("/api/settings/test/ai", post(test_ai))
        .route("/api/ai", post(ask_ai))
        .route("/api/stats", get(stats))
        .route("/stream", get(stream))
        .route("/rec", get(recording))
        .route("/picon", get(picon))
        .fallback(asset)
        .layer(middleware::from_fn_with_state(guard_state, origin_guard))
        .layer(middleware::from_fn(security))
        .layer(TraceLayer::new_for_http())
        .with_state(Arc::clone(app))
}

fn run_server(router: Router, addr: SocketAddr, app: Arc<App>) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async move {
        tokio::spawn(background(Arc::clone(&app)));
        let listener = tokio::net::TcpListener::bind(addr).await?;
        axum::serve(listener, router).await?;
        Ok::<(), anyhow::Error>(())
    })
}

#[cfg(windows)]
const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../assets/icon.rgba");

/// Identidad propia en la barra de tareas: sin esto Windows agrupa por ruta y puede reutilizar el icono viejo.
#[cfg(windows)]
fn set_app_user_model_id() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = "KuaEnigma2.RS\0".encode_utf16().collect();
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

/// Ventana nativa con WebView2: sin navegador visible. Al cerrarla, el proceso y sus hijos mueren.
#[cfg(windows)]
fn run_webapp(router: Router, addr: SocketAddr, port: u16, app: Arc<App>) -> anyhow::Result<()> {
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_multi_thread().enable_all().build() else {
            ready_tx.send(Err("no se pudo crear el runtime".into())).ok();
            return;
        };
        runtime.block_on(async move {
            match tokio::net::TcpListener::bind(addr).await {
                Ok(listener) => {
                    ready_tx.send(Ok(())).ok();
                    tokio::spawn(background(Arc::clone(&app)));
                    if let Err(e) = axum::serve(listener, router).await {
                        tracing::error!("servidor: {e}");
                    }
                }
                Err(e) => {
                    ready_tx.send(Err(e.to_string())).ok();
                }
            }
        });
    });
    match ready_rx.recv_timeout(std::time::Duration::from_secs(15)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(anyhow::anyhow!("no se pudo abrir el servidor: {e}")),
        Err(_) => return Err(anyhow::anyhow!("el servidor no arrancó a tiempo")),
    }

    set_app_user_model_id();
    let event_loop = EventLoop::new();
    let mut builder = WindowBuilder::new()
        .with_title("KuaEnigma2 RS")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(900.0, 600.0));
    if let Ok(icon) = tao::window::Icon::from_rgba(WINDOW_ICON_RGBA.to_vec(), 256, 256) {
        builder = builder.with_window_icon(Some(icon));
    }
    let window = builder.build(&event_loop)?;
    let url = format!("http://127.0.0.1:{port}/");
    let webview = wry::WebViewBuilder::new().with_url(url).build(&window)?;
    let _webview = webview;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            // El Job Object de Windows se lleva por delante ffmpeg y los procesos de WebView2.
            std::process::exit(0);
        }
    });
    #[allow(unreachable_code)]
    Ok(())
}

fn main() -> anyhow::Result<()> {
    if let Ok(path) = std::env::var("KUA_FILTER_FILE") {
        let data = std::fs::read(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        let reference = std::env::var("KUA_FILTER_REF").unwrap_or_else(|_| "1:0:1:1:1:1:C00000:0:0:0:".into());
        let track: usize = std::env::var("KUA_FILTER_TRACK").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let out = stream::debug_filter(&data, &reference, track).map_err(|e| anyhow::anyhow!(e))?;
        std::fs::write(std::env::var("KUA_FILTER_OUT").unwrap_or_else(|_| "filtered.ts".into()), out)?;
        return Ok(());
    }

    let cfg = Config::from_env();
    std::fs::create_dir_all(&cfg.data_dir).ok();
    #[cfg(windows)]
    tie_children_to_process();
    init_logging(&cfg.data_dir);

    let addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port).parse()?;
    let port = cfg.port;
    let data_dir = cfg.data_dir.clone();
    let ffmpeg = ensure_ffmpeg(&data_dir);
    if ffmpeg.is_file() {
        std::env::set_var("FFMPEG", &ffmpeg);
    }
    tracing::info!("ffmpeg: {}", ffmpeg.display());
    let app = Arc::new(App::new(cfg));

    let router = build_router(&app);
    tracing::info!("KuaEnigma2 RS {} en http://{}", env!("CARGO_PKG_VERSION"), addr);

    #[cfg(windows)]
    {
        if std::env::var("KUA_NO_WEBAPP").is_err() {
            return run_webapp(router, addr, port, Arc::clone(&app));
        }
        if std::env::var("KUA_NO_BROWSER").is_err() {
            let url = format!("http://127.0.0.1:{port}/");
            let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
        }
    }
    run_server(router, addr, app)
}

#[cfg(test)]
mod origin_tests {
    use super::origin_verdict;

    const NAV: (&str, Option<&str>, Option<&str>, Option<&str>) =
        ("cross-site", Some("navigate"), Some("document"), None);

    #[test]
    fn un_enlace_de_otro_sitio_abre_la_pagina() {
        let (site, mode, dest, origin) = NAV;
        assert!(origin_verdict("GET", "/", Some(site), mode, dest, origin, Some("192.168.1.50:8790"), false).is_ok());
    }

    #[test]
    fn un_enlace_de_otro_sitio_no_pide_la_api() {
        let (site, mode, dest, origin) = NAV;
        assert_eq!(
            origin_verdict("GET", "/api/version", Some(site), mode, dest, origin, Some("192.168.1.50:8790"), false),
            Err("petición de otro origen")
        );
    }

    #[test]
    fn un_fetch_de_otro_sitio_no_pasa() {
        assert_eq!(
            origin_verdict("GET", "/api/version", Some("cross-site"), Some("cors"), Some("empty"), None, Some("h"), false),
            Err("petición de otro origen")
        );
    }

    #[test]
    fn el_mismo_origen_sigue_pasando() {
        assert!(origin_verdict("GET", "/api/version", Some("same-origin"), Some("cors"), Some("empty"), None, Some("h"), false).is_ok());
    }

    #[test]
    fn un_post_de_otro_sitio_no_pasa() {
        let (site, mode, dest, _) = NAV;
        assert!(origin_verdict("POST", "/api/refresh", Some(site), mode, dest, Some("http://malo.example"), Some("h"), false).is_err());
    }

    #[test]
    fn un_origin_de_otro_host_no_pasa() {
        assert_eq!(
            origin_verdict("GET", "/api/version", Some("same-origin"), Some("cors"), Some("empty"), Some("http://malo.example"), Some("kua.local"), false),
            Err("origen no permitido")
        );
    }

    #[test]
    fn el_origin_https_detras_del_proxy_no_se_rechaza() {
        assert!(origin_verdict(
            "GET",
            "/api/version",
            Some("same-origin"),
            Some("cors"),
            Some("empty"),
            Some("https://kuaenigma2-minipc.local.sendouken.com"),
            Some("kuaenigma2-minipc.local.sendouken.com"),
            false
        )
        .is_ok());
    }

    #[test]
    fn en_loopback_solo_se_acepta_localhost() {
        assert_eq!(
            origin_verdict("GET", "/", None, None, None, None, Some("192.168.1.50:8790"), true),
            Err("host no permitido")
        );
        assert!(origin_verdict("GET", "/", None, None, None, None, Some("localhost:8790"), true).is_ok());
    }
}

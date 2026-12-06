//! Vídeo del deco al navegador.
//!
//! El deco entrega el múltiplex completo. Aquí se sondea el PMT sobre la misma conexión que luego se
//! usa (el deco no admite dos clientes del mismo servicio) y se decide:
//!   - **directo**: H.264 con una sola pista AAC → se reenvían los bytes tal cual (0 % CPU);
//!   - **remux**: H.264 con SPS+IDR y audio no AAC → se copia el vídeo y solo se convierte el audio;
//!   - **transcode**: MPEG-2/HEVC o flujo sin IDR → ffmpeg recomprime.
//!
//! Cada reproducción tiene un `AbortHandle` registrado por canal: `/api/stop` los aborta y, al caer la
//! tarea, se cierra la conexión con el deco (o muere ffmpeg por `kill_on_drop`).

use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use bytes::Bytes;
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio_stream::wrappers::ReceiverStream;

use crate::deco::Deco;
use crate::ts::{self, Probe};

const CHUNK: usize = 65536;

/// En Windows, ffmpeg es un programa de consola: sin esto abre una ventana negra.
fn hide_console(command: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.as_std_mut().creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

fn pat_packet(sid: u16, pmt_pid: u16) -> Vec<u8> {
    let mut section = vec![0x00u8];
    let mut body = vec![0x00, 0x01, 0xC1, 0x00, 0x00];
    body.extend_from_slice(&[
        (sid >> 8) as u8,
        sid as u8,
        0xE0 | ((pmt_pid >> 8) as u8 & 0x1F),
        pmt_pid as u8,
    ]);
    let length = body.len() + 4;
    section.push(0xB0 | ((length >> 8) as u8 & 0x0F));
    section.push(length as u8);
    section.extend_from_slice(&body);
    section.extend_from_slice(&ts::crc32_mpeg(&section).to_be_bytes());
    let mut packet = vec![0x47, 0x40, 0x00, 0x10, 0x00];
    packet.extend_from_slice(&section);
    packet.resize(188, 0xFF);
    packet
}

/// Deja un solo programa: PAT reescrita y solo los PIDs del canal. Así ffmpeg ve una sola
/// lista de audio y `0:a:N` corresponde exactamente con la pista que eligió el usuario.
struct ProgramFilter {
    keep: HashSet<u16>,
    es_pids: Vec<u16>,
    pmt_pid: u16,
    pat: Vec<u8>,
    pmt: Option<Vec<u8>>,
    cc0: u8,
    ccpmt: u8,
    since_pat: u32,
    started: bool,
    carry: Vec<u8>,
}

/// Diagnóstico: filtra un TS de fichero a un solo programa y una sola pista de audio.
pub fn debug_filter(data: &[u8], reference: &str, track: usize) -> Result<Vec<u8>, String> {
    let probe = ts::parse_probe(data, reference);
    if probe.pmt_pid == 0 {
        return Err("sin PMT".into());
    }
    let audio_pid = probe.audio_tracks.get(track).map(|t| t.pid);
    let mut filter = ProgramFilter::new(&probe, audio_pid, data);
    Ok(filter.push(data))
}

fn psi_packet(pid: u16, section: &[u8], cc: u8) -> Option<Vec<u8>> {
    if section.len() > 183 {
        return None;
    }
    let mut packet = vec![0x47, 0x40 | ((pid >> 8) as u8 & 0x1F), pid as u8, 0x10 | (cc & 0x0F), 0x00];
    packet.extend_from_slice(section);
    packet.resize(188, 0xFF);
    Some(packet)
}

impl ProgramFilter {
    fn new(probe: &Probe, audio_pid: Option<u16>, data: &[u8]) -> Self {
        let mut keep: HashSet<u16> = HashSet::new();
        keep.insert(probe.pmt_pid);
        keep.insert(probe.pcr_pid);
        if probe.video_pid != 0 {
            keep.insert(probe.video_pid);
        }
        if let Some(pid) = audio_pid {
            keep.insert(pid);
        }
        keep.remove(&0);

        let pmt = ts::sections(data, Some(probe.pmt_pid))
            .into_iter()
            .find(|(_, section)| section.first() == Some(&0x02))
            .and_then(|(_, section)| {
                let keep_pids: Vec<u16> = keep.iter().copied().collect();
                ts::filter_pmt(&section, &keep_pids)
            });

        Self {
            keep,
            es_pids: probe.es_pids.clone(),
            pmt_pid: probe.pmt_pid,
            pat: pat_packet(probe.sid, probe.pmt_pid),
            pmt,
            cc0: 0,
            ccpmt: 0,
            since_pat: 40,
            started: false,
            carry: Vec::with_capacity(4096),
        }
    }

    fn has_filtered_pmt(&self) -> bool {
        self.pmt.is_some()
    }

    fn emit_pat(&mut self, out: &mut Vec<u8>) {
        let mut pat = self.pat.clone();
        pat[3] = 0x10 | (self.cc0 & 0x0F);
        self.cc0 = (self.cc0 + 1) & 0x0F;
        out.extend_from_slice(&pat);
    }

    fn emit_pmt(&mut self, out: &mut Vec<u8>) {
        if let Some(pmt) = &self.pmt {
            if let Some(packet) = psi_packet(self.pmt_pid, pmt, self.ccpmt) {
                out.extend_from_slice(&packet);
                self.ccpmt = (self.ccpmt + 1) & 0x0F;
            }
        }
    }

    fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(self.carry.len() + chunk.len());
        buf.extend_from_slice(&self.carry);
        buf.extend_from_slice(chunk);
        let mut start = 0usize;
        while start + 188 < buf.len() {
            if buf[start] == 0x47 && buf[start + 188] == 0x47 {
                break;
            }
            start += 1;
        }
        let mut out = Vec::with_capacity(buf.len() + 376);
        if !self.started {
            self.started = true;
            self.emit_pat(&mut out);
            self.emit_pmt(&mut out);
        }
        let mut i = start;
        while i + 188 <= buf.len() {
            let packet = &buf[i..i + 188];
            if packet[0] != 0x47 {
                i += 1;
                continue;
            }
            let pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
            if pid == 0 {
                self.since_pat += 1;
                if self.since_pat >= 40 {
                    self.since_pat = 0;
                    self.emit_pat(&mut out);
                }
                i += 188;
                continue;
            }
            if pid == self.pmt_pid && self.pmt.is_some() {
                self.emit_pmt(&mut out);
                i += 188;
                continue;
            }
            if self.keep.contains(&pid) {
                let drop = self.es_pids.contains(&pid) && (packet[3] >> 6) & 0x03 != 0;
                if !drop {
                    out.extend_from_slice(packet);
                }
            }
            i += 188;
        }
        self.carry = buf[i.min(buf.len())..].to_vec();
        out
    }
}

/// Deja pasar solo paquetes completos y en claro de los PIDs del programa. Reensambla entre trozos.
struct Scrubber {
    carry: Vec<u8>,
    pids: Vec<u16>,
}

impl Scrubber {
    fn new(pids: Vec<u16>) -> Self {
        Self { carry: Vec::with_capacity(4096), pids }
    }

    fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(self.carry.len() + chunk.len());
        buf.extend_from_slice(&self.carry);
        buf.extend_from_slice(chunk);
        let mut start = 0usize;
        while start + 188 < buf.len() {
            if buf[start] == 0x47 && buf[start + 188] == 0x47 {
                break;
            }
            start += 1;
        }
        let mut out = Vec::with_capacity(buf.len().saturating_sub(start));
        let mut i = start;
        while i + 188 <= buf.len() {
            let packet = &buf[i..i + 188];
            if packet[0] != 0x47 {
                i += 1;
                continue;
            }
            let pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
            let drop = self.pids.contains(&pid) && (packet[3] >> 6) & 0x03 != 0;
            if !drop {
                out.extend_from_slice(packet);
            }
            i += 188;
        }
        self.carry = buf[i.min(buf.len())..].to_vec();
        out
    }
}

pub struct Hub {
    streams: Mutex<HashMap<String, Vec<(u64, AbortHandle)>>>,
    next_id: AtomicU64,
    client: reqwest::Client,
}

pub struct Opened {
    pub body: Body,
    pub mode: &'static str,
    pub probe: Probe,
}

fn register(hub: &Arc<Hub>, reference: &str, id: u64, handle: AbortHandle) {
    let mut map = hub.streams.lock().unwrap();
    map.entry(reference.to_string()).or_default().push((id, handle));
}

fn unregister(hub: &Hub, reference: &str, id: u64) {
    let mut map = hub.streams.lock().unwrap();
    if let Some(list) = map.get_mut(reference) {
        list.retain(|(other, _)| *other != id);
        if list.is_empty() {
            map.remove(reference);
        }
    }
}

impl Hub {
    pub fn new() -> Arc<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .no_proxy()
            .build()
            .expect("cliente de vídeo");
        Arc::new(Self {
            streams: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            client,
        })
    }

    /// Cierra las conexiones de ese canal: el deco deja de emitir al soltar el socket.
    pub fn stop(&self, reference: &str) -> usize {
        let handles: Vec<AbortHandle> = {
            let mut map = self.streams.lock().unwrap();
            map.remove(reference)
                .map(|list| list.into_iter().map(|(_, h)| h).collect())
                .unwrap_or_default()
        };
        let count = handles.len();
        for handle in handles {
            handle.abort();
        }
        count
    }

    pub fn count(&self) -> usize {
        self.streams.lock().unwrap().len()
    }

    pub fn active(&self, reference: &str) -> bool {
        self.streams.lock().unwrap().contains_key(reference)
    }

    fn auth(&self, deco: &Deco) -> Option<String> {
        if deco.user.is_empty() {
            None
        } else {
            use base64::Engine;
            let token = base64::engine::general_purpose::STANDARD
                .encode(format!("{}:{}", deco.user, deco.password));
            Some(format!("Basic {token}"))
        }
    }

    async fn open_upstream(
        &self,
        deco: &Deco,
        url: &str,
    ) -> Result<reqwest::Response, String> {
        let mut request = self.client.get(url).header("Accept", "*/*");
        if let Some(auth) = self.auth(deco) {
            request = request.header("Authorization", auth);
        }
        let response = request
            .send()
            .await
            .map_err(|e| format!("no se pudo abrir el canal en el deco: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("el deco respondió HTTP {}", response.status()));
        }
        Ok(response)
    }

    /// Sondea sobre la conexión que se va a usar y arranca el camino elegido.
    pub async fn open(
        self: &Arc<Self>,
        deco: &Deco,
        reference: &str,
        audio: Option<usize>,
        low: bool,
        mode: &str,
        deinterlace: &str,
        scaler: &str,
        aspect: &str,
        never_transcode: bool,
    ) -> Result<Opened, String> {
        let first = deco.stream_port;
        let second = if first == 8001 { 8002 } else { 8001 };
        let mut last_error = String::from("no se pudo leer el flujo del deco");
        let busy = !self.streams.lock().unwrap().is_empty();
        let mut saw_scrambled = false;
        let max_attempts = if never_transcode { 1 } else { 4 };
        for attempt in 0..max_attempts {
            let ports = vec![first, second];
            for port in ports {
                let url = format!("http://{}:{port}/{reference}", deco.host);
                let allow_copy = port == first;
                match self.try_open(deco, &url, reference, audio, low, mode, deinterlace, scaler, aspect, allow_copy, never_transcode).await {
                    Ok(opened) => return Ok(opened),
                    Err(e) => {
                        // El deco tarda uno o dos segundos en descifrar: no es un canal cifrado, es calentamiento.
                        // Se sigue con el otro puerto (8002 despierta a OSCam) y se reintenta en la vuelta siguiente.
                        if e.starts_with("modo ahorro") {
                            return Err(e);
                        }
                        tracing::info!("probe {port}: {e}");
                        if e == "cifrado temporal" {
                            saw_scrambled = true;
                        }
                        last_error = e;
                        tokio::time::sleep(Duration::from_millis(900)).await;
                    }
                }
            }
            if last_error == "sin video" && !busy {
                break; // el deco no emite ese canal y no hay nada más abierto: reintentar no arregla nada
            }
            if attempt < 3 {
                tokio::time::sleep(Duration::from_millis(600 * (attempt + 1) as u64)).await;
            }
        }
        if saw_scrambled {
            Err("el deco no descifra este canal ahora mismo (OSCam); inténtalo de nuevo en unos segundos".into())
        } else {
            Err(last_error)
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn try_open(
        self: &Arc<Self>,
        deco: &Deco,
        url: &str,
        reference: &str,
        audio: Option<usize>,
        low: bool,
        mode: &str,
        deinterlace: &str,
        scaler: &str,
        aspect: &str,
        allow_copy: bool,
        never_transcode: bool,
    ) -> Result<Opened, String> {
        let response = self.open_upstream(deco, url).await?;
        let mut stream = Box::pin(response.bytes_stream());
        let deadline = Instant::now() + Duration::from_secs_f64(ts::PROBE_SECONDS);
        let mut data: Vec<u8> = Vec::with_capacity(ts::PROBE_BYTES);
        let mut ended = false;
        while data.len() < ts::PROBE_BYTES && Instant::now() < deadline {
            let next = tokio::time::timeout_at(
                tokio::time::Instant::from_std(deadline),
                stream.next(),
            )
            .await;
            match next {
                Ok(Some(Ok(chunk))) => {
                    data.extend_from_slice(&chunk);
                    if data.len() >= 256_000 && ts::has_video(&data, ts::service_id(reference)) {
                        break;
                    }
                }
                Ok(Some(Err(e))) => return Err(format!("se cortó el flujo del deco: {e}")),
                Ok(None) => {
                    ended = true;
                    break;
                }
                Err(_) => break,
            }
        }
        if data.len() < 188 {
            return Err("sin video".into());
        }
        let probe = ts::parse_probe(&data, reference);
        if probe.pmt_pid == 0 || probe.es_pids.is_empty() {
            if ts::scrambled(&data) {
                return Err("cifrado temporal".into());
            }
            return Err("el deco no entrega este canal en claro".into());
        }
        let (cifrados, _total) = ts::scrambled_stats(&data, &probe.es_pids);
        if cifrados > 0 && !ts::tail_clear(&data, &probe.es_pids) {
            return Err("cifrado temporal".into());
        }
        // Los paquetes cifrados del principio no se reenvían: se descartan y se sigue con lo claro.
        let mut scrubber = Scrubber::new(probe.es_pids.clone());
        let initial = scrubber.push(&data);
        let mut probe = probe;
        probe.copyable = probe.vcodec == "h264" && ts::clean_start(&initial, probe.video_pid);
        let track = audio
            .filter(|i| *i < probe.audio_tracks.len())
            .unwrap_or(probe.audio_default);

        let force_aspect = aspect != "auto";
        let want_direct = allow_copy
            && !force_aspect
            && mode != "transcode"
            && !low
            && probe.direct
            && probe.audio_tracks.len() <= 1
            && audio.is_none_or(|i| i == probe.audio_default);
        let want_copy = allow_copy
            && !force_aspect
            && !want_direct
            && mode != "transcode"
            && !low
            && probe.copyable
            && probe.vcodec == "h264";

        if never_transcode {
            return Err("modo ahorro: este canal necesita transcodificación".into());
        }

        if want_direct {
            let mode_name = "direct";
            let body = self.relay_upstream(reference, stream, initial, ended, probe.es_pids.clone());
            return Ok(Opened { body, mode: mode_name, probe });
        }

        // Se reescribe el PMT dejando solo el audio elegido: ffmpeg verá una única pista y no
        // podrá confundir el índice con los audios de otros programas del múltiplex.
        let audio_pid = probe.audio_tracks.get(track).map(|t| t.pid);
        let mut filter = ProgramFilter::new(&probe, audio_pid, &initial);
        let audio_index = if filter.has_filtered_pmt() { 0 } else { track };
        let command = ffmpeg_command(&probe, audio_index, low, want_copy, deinterlace, scaler, aspect);
        let mut ffmpeg = tokio::process::Command::new(&command[0]);
        ffmpeg.args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        hide_console(&mut ffmpeg);
        let mut child = ffmpeg.spawn().map_err(|e| format!("no se pudo arrancar ffmpeg: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("ffmpeg no abrió su entrada")?;
        let stdout = child.stdout.take().ok_or("ffmpeg no abrió su salida")?;

        // Alimenta ffmpeg con la conexión ya abierta (sin una segunda conexión al deco).
        let mut pump_stream = stream;
        let first = initial;
        tokio::spawn(async move {
            if stdin.write_all(&filter.push(&first)).await.is_ok() && !ended {
                while let Some(item) = pump_stream.next().await {
                    match item {
                        Ok(chunk) => {
                            let clear = filter.push(&chunk);
                            if clear.is_empty() {
                                continue;
                            }
                            if stdin.write_all(&clear).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
            let _ = stdin.shutdown().await;
        });

        let mode_name = if want_copy { "remux" } else { "transcode" };
        let body = self.relay_child(reference, child, stdout);
        Ok(Opened { body, mode: mode_name, probe })
    }

    fn channel(&self) -> (mpsc::Sender<Result<Bytes, std::io::Error>>, ReceiverStream<Result<Bytes, std::io::Error>>) {
        let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(8);
        (tx, ReceiverStream::new(rx))
    }

    fn relay_upstream(
        self: &Arc<Self>,
        reference: &str,
        mut stream: impl futures_util::Stream<Item = Result<Bytes, reqwest::Error>> + Unpin + Send + 'static,
        initial: Vec<u8>,
        ended: bool,
        pids: Vec<u16>,
    ) -> Body {
        let (tx, rx) = self.channel();
        let hub = Arc::clone(self);
        let key = reference.to_string();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let handle = tokio::spawn(async move {
            let mut scrubber = Scrubber::new(pids);
            if tx.send(Ok(Bytes::from(scrubber.push(&initial)))).await.is_err() {
                return;
            }
            if !ended {
                while let Some(item) = stream.next().await {
                    match item {
                        Ok(chunk) => {
                            let clear = scrubber.push(&chunk);
                            if clear.is_empty() {
                                continue;
                            }
                            if tx.send(Ok(Bytes::from(clear))).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
            unregister(&hub, &key, id);
        });
        register(self, reference, id, handle.abort_handle());
        Body::from_stream(rx)
    }

    fn relay_child(
        self: &Arc<Self>,
        reference: &str,
        child: tokio::process::Child,
        mut stdout: tokio::process::ChildStdout,
    ) -> Body {
        let (tx, rx) = self.channel();
        let hub = Arc::clone(self);
        let key = reference.to_string();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let handle = tokio::spawn(async move {
            let mut child = child; // kill_on_drop: al abortar la tarea muere ffmpeg
            let mut buffer = vec![0u8; CHUNK];
            loop {
                use tokio::io::AsyncReadExt;
                match stdout.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(Ok(Bytes::copy_from_slice(&buffer[..n]))).await.is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = child.kill().await;
            unregister(&hub, &key, id);
        });
        register(self, reference, id, handle.abort_handle());
        Body::from_stream(rx)
    }

    /// Grabaciones del deco: ffmpeg lee la referencia de fichero y la deja en un TS que el navegador entiende.
    pub async fn open_recording(
        self: &Arc<Self>,
        deco: &Deco,
        path: &str,
        start: u64,
    ) -> Result<Opened, String> {
        let reference = format!("1:0:0:0:0:0:0:0:0:0:{path}");
        let encoded: String = reference
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '-' | '_' | '.' | '~') {
                    c.to_string()
                } else {
                    urlencoding::encode(&c.to_string()).to_string()
                }
            })
            .collect();
        let url = format!("http://{}:8001/{encoded}", deco.host);
        let ffmpeg = std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        let mut command = tokio::process::Command::new(ffmpeg);
        command.args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &start.to_string(),
                "-probesize",
                "1000000",
                "-analyzeduration",
                "1000000",
                "-i",
                &url,
                "-map",
                "0:v:0?",
                "-map",
                "0:a:0?",
                "-vf",
                "scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-tune",
                "zerolatency",
                "-profile:v",
                "main",
                "-pix_fmt",
                "yuv420p",
                "-b:v",
                "2500k",
                "-maxrate",
                "3000k",
                "-bufsize",
                "6000k",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-ac",
                "2",
                "-avoid_negative_ts",
                "make_zero",
                "-f",
                "mpegts",
                "-flush_packets",
                "1",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        hide_console(&mut command);
        let mut child = command.spawn().map_err(|e| format!("no se pudo arrancar ffmpeg: {e}"))?;
        let stdout = child.stdout.take().ok_or("ffmpeg no abrió su salida")?;
        let key = format!("rec:{path}");
        let body = self.relay_child(&key, child, stdout);
        Ok(Opened {
            body,
            mode: "transcode",
            probe: Probe::default(),
        })
    }
}

fn ffmpeg_command(
    _probe: &Probe,
    track: usize,
    low: bool,
    copy_video: bool,
    deinterlace: &str,
    scaler: &str,
    aspect: &str,
) -> Vec<String> {
    let ffmpeg = std::env::var("FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    let pre: &[&str] = match deinterlace {
        "yadif" => &["yadif=deint=all"],
        "bwdif" => &["bwdif=deint=all"],
        "off" => &[],
        _ => &["yadif=deint=interlaced"],
    };
    let mut args: Vec<String> = vec![
        ffmpeg,
        "-nostdin".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-fflags".into(),
        "+nobuffer+genpts".into(),
        "-probesize".into(),
        "200000".into(),
        "-analyzeduration".into(),
        "150000".into(),
        "-i".into(),
        "pipe:0".into(),
        "-map".into(),
        "0:v:0?".into(),
        "-map".into(),
        format!("0:a:{track}?"),
        "-sws_flags".into(),
        format!("{scaler}+accurate_rnd+full_chroma_int"),
    ];
    if copy_video {
        // El deco no repite SPS/PPS en cada IDR: se inyectan para que el navegador arranque.
        args.extend(["-c:v", "copy", "-bsf:v", "dump_extra"].map(String::from));
        args.extend(["-c:a", "aac", "-b:a", "160k", "-ac", "2"].map(String::from));
    } else if low {
        let scale = match aspect {
            "auto" => "854:480:force_original_aspect_ratio=decrease,pad=854:480:(ow-iw)/2:(oh-ih)/2",
            "zoom" => "854:480:force_original_aspect_ratio=increase,crop=854:480,setsar=1",
            _ => "854:480,setsar=1",
        };
        let filter = if pre.is_empty() {
            format!("scale={scale}")
        } else {
            format!("{},scale={scale}", pre.join(","))
        };
        args.extend(["-vf".into(), filter]);
        args.extend(
            [
                "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "1300k", "-maxrate", "1600k",
                "-bufsize", "3200k", "-tune", "zerolatency", "-profile:v", "main", "-pix_fmt",
                "yuv420p", "-c:a", "aac", "-b:a", "128k", "-ac", "2",
            ]
            .map(String::from),
        );
    } else {
        let scale = match aspect {
            "16:9" => "scale=iw*sar:ih,setsar=1,scale=w='min(1920,trunc(ih*16/9/2)*2)':h='min(1080,ih)'",
            "4:3" => "scale=iw*sar:ih,setsar=1,scale=w='min(1920,trunc(ih*4/3/2)*2)':h='min(1080,ih)'",
            "zoom" => "scale=iw*sar:ih,setsar=1,crop=w='trunc(min(iw,ih*16/9)/2)*2':h='trunc(min(ih,iw*9/16)/2)*2',scale=w='min(1920,iw)':h='min(1080,ih)'",
            _ => "scale=iw*sar:ih,setsar=1,scale=w='min(1920,iw)':h='min(1080,ih)'",
        };
        let filter = if pre.is_empty() {
            scale.to_string()
        } else {
            format!("{},{}", pre.join(","), scale)
        };
        args.extend(["-vf".into(), filter]);
        args.extend(
            [
                "-c:v", "libx264", "-preset", "medium", "-crf", "20", "-maxrate", "12M",
                "-bufsize", "24M", "-tune", "zerolatency", "-profile:v", "high", "-pix_fmt",
                "yuv420p", "-c:a", "aac", "-b:a", "160k", "-ac", "2",
            ]
            .map(String::from),
        );
    }
    args.extend(
        [
            "-muxdelay", "0", "-muxpreload", "0", "-f", "mpegts", "-flush_packets", "1", "pipe:1",
        ]
        .map(String::from),
    );
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_pat_reescrita_es_una_pat_valida() {
        let packet = pat_packet(0x76C2, 0x40D);
        assert_eq!(packet.len(), 188);
        assert_eq!(packet[0], 0x47);
        let programs = ts::parse_pat(&packet[5..]);
        assert_eq!(programs, vec![(0x76C2, 0x40D)]);
    }
}

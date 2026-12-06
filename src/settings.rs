//! Ajustes del servidor: valores por defecto, validación y persistencia en `settings.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub e2_host: String,
    pub e2_port: u16,
    pub e2_stream_port: u16,
    pub e2_user: String,
    pub e2_password: String,
    pub e2_bouquet: String,
    pub video_deinterlace: String,
    pub video_scaler: String,
    pub video_aspect: String,
    pub update_minutes: u32,
    pub epg_enabled: bool,
    pub epg_hours: u32,
    pub epg_source: String,
    pub epg_map_source: String,
    pub ai_enabled: bool,
    pub llm_url: String,
    pub llm_model: String,
    pub llm_api_key: String,
    pub llm_temperature: f64,
    pub llm_max_tokens: u32,
    pub llm_timeout: f64,
    /// `auto` (directo → remux → transcode), `direct` (nunca transcode) o `transcode` (siempre recomprime).
    pub video_mode: String,
    pub low_power: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            e2_host: String::new(),
            e2_port: 888,
            e2_stream_port: 8001,
            e2_user: String::new(),
            e2_password: String::new(),
            e2_bouquet: "Movistar+ IPLUSHD".into(),
            video_deinterlace: "auto".into(),
            video_scaler: "lanczos".into(),
            video_aspect: "auto".into(),
            update_minutes: 30,
            epg_enabled: true,
            epg_hours: 6,
            epg_source: "http://tropical.jungle-team.online/epg/koala7.xml.gz".into(),
            epg_map_source: "http://tropical.jungle-team.online/epg/koala7.channels.xml.gz".into(),
            ai_enabled: false,
            llm_url: "http://127.0.0.1:8080/v1".into(),
            llm_model: String::new(),
            llm_api_key: String::new(),
            llm_temperature: 0.2,
            llm_max_tokens: 500,
            llm_timeout: 120.0,
            video_mode: "auto".into(),
            low_power: false,
        }
    }
}

const SECTIONS: &[(&str, &str)] = &[
    ("deco", "Deco"),
    ("video", "Imagen y consumo"),
    ("lists", "Listas y guía"),
    ("ai", "Asistente de IA"),
];

pub struct Field {
    pub name: &'static str,
    pub section: &'static str,
    pub kind: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: &'static [&'static str],
    pub secret: bool,
}

pub const FIELDS: &[Field] = &[
    Field { name: "e2_host", section: "deco", kind: "text", label: "Dirección del deco", hint: "IP o nombre en la red local. Ejemplo: 192.168.1.50", min: None, max: None, options: &[], secret: false },
    Field { name: "e2_port", section: "deco", kind: "int", label: "Puerto del webif", hint: "El de OpenWebif (donde abres el deco en el navegador).", min: Some(1.0), max: Some(65535.0), options: &[], secret: false },
    Field { name: "e2_stream_port", section: "deco", kind: "int", label: "Puerto de streaming", hint: "Casi siempre 8001.", min: Some(1.0), max: Some(65535.0), options: &[], secret: false },
    Field { name: "e2_user", section: "deco", kind: "text", label: "Usuario del webif (opcional)", hint: "Déjalo vacío si el webif no pide usuario.", min: None, max: None, options: &[], secret: false },
    Field { name: "e2_password", section: "deco", kind: "secret", label: "Contraseña del webif (opcional)", hint: "Se guarda en el servidor y no se vuelve a mostrar.", min: None, max: None, options: &[], secret: true },
    Field { name: "e2_bouquet", section: "deco", kind: "text", label: "Bouquet de canales", hint: "Vacío = todos los bouquets, sin repetir canales.", min: None, max: None, options: &[], secret: false },
    Field { name: "video_mode", section: "video", kind: "choice", label: "Camino del vídeo", hint: "Auto intenta directo, luego remux y solo transcodifica si no hay otra forma.", min: None, max: None, options: &["auto", "direct", "transcode"], secret: false },
    Field { name: "low_power", section: "video", kind: "bool", label: "Modo ahorro: no transcodificar nunca", hint: "Si un canal no se puede ver en directo o con copia de vídeo, se avisa en vez de arrancar ffmpeg.", min: None, max: None, options: &[], secret: false },
    Field { name: "video_deinterlace", section: "video", kind: "choice", label: "Desentrelazado", hint: "Auto aplica yadif solo a la señal entrelazada, como VLC.", min: None, max: None, options: &["auto", "yadif", "bwdif", "off"], secret: false },
    Field { name: "video_scaler", section: "video", kind: "choice", label: "Remuestreo al escalar", hint: "Lanczos es el más nítido; bilineal el más barato.", min: None, max: None, options: &["lanczos", "bicubic", "bilinear"], secret: false },
    Field { name: "video_aspect", section: "video", kind: "choice", label: "Relación de aspecto", hint: "Auto respeta la que trae el deco. Forzar 16:9 o 4:3 corrige canales que llegan estirados; Zoom recorta para llenar.", min: None, max: None, options: &["auto", "16:9", "4:3", "zoom"], secret: false },
    Field { name: "update_minutes", section: "lists", kind: "int", label: "Releer los canales cada (minutos)", hint: "", min: Some(5.0), max: Some(1440.0), options: &[], secret: false },
    Field { name: "epg_enabled", section: "lists", kind: "bool", label: "Descargar la guía de Koala", hint: "", min: None, max: None, options: &[], secret: false },
    Field { name: "epg_hours", section: "lists", kind: "int", label: "Actualizar la guía cada (horas)", hint: "", min: Some(1.0), max: Some(72.0), options: &[], secret: false },
    Field { name: "epg_source", section: "lists", kind: "url", label: "XMLTV de Koala (7 días)", hint: "", min: None, max: None, options: &[], secret: false },
    Field { name: "epg_map_source", section: "lists", kind: "url", label: "Mapa referencia → canal de Koala", hint: "", min: None, max: None, options: &[], secret: false },
    Field { name: "ai_enabled", section: "ai", kind: "bool", label: "Activar el asistente de IA", hint: "", min: None, max: None, options: &[], secret: false },
    Field { name: "llm_url", section: "ai", kind: "url", label: "Servidor compatible con OpenAI", hint: "", min: None, max: None, options: &[], secret: false },
    Field { name: "llm_model", section: "ai", kind: "text", label: "Modelo", hint: "", min: None, max: None, options: &[], secret: false },
    Field { name: "llm_api_key", section: "ai", kind: "secret", label: "Clave de API (opcional)", hint: "", min: None, max: None, options: &[], secret: true },
    Field { name: "llm_temperature", section: "ai", kind: "float", label: "Temperatura", hint: "", min: Some(0.0), max: Some(2.0), options: &[], secret: false },
    Field { name: "llm_max_tokens", section: "ai", kind: "int", label: "Máximo de tokens", hint: "", min: Some(16.0), max: Some(8192.0), options: &[], secret: false },
    Field { name: "llm_timeout", section: "ai", kind: "float", label: "Tiempo máximo (s)", hint: "", min: Some(5.0), max: Some(900.0), options: &[], secret: false },
];

pub struct SettingsStore {
    pub current: Settings,
    path: PathBuf,
    pub locked: Vec<&'static str>,
}

fn value_of(s: &Settings, name: &str) -> Value {
    match name {
        "e2_host" => json!(s.e2_host),
        "e2_port" => json!(s.e2_port),
        "e2_stream_port" => json!(s.e2_stream_port),
        "e2_user" => json!(s.e2_user),
        "e2_password" => json!(""),
        "e2_bouquet" => json!(s.e2_bouquet),
        "video_mode" => json!(s.video_mode),
        "low_power" => json!(s.low_power),
        "video_deinterlace" => json!(s.video_deinterlace),
        "video_scaler" => json!(s.video_scaler),
        "video_aspect" => json!(s.video_aspect),
        "update_minutes" => json!(s.update_minutes),
        "epg_enabled" => json!(s.epg_enabled),
        "epg_hours" => json!(s.epg_hours),
        "epg_source" => json!(s.epg_source),
        "epg_map_source" => json!(s.epg_map_source),
        "ai_enabled" => json!(s.ai_enabled),
        "llm_url" => json!(s.llm_url),
        "llm_model" => json!(s.llm_model),
        "llm_api_key" => json!(""),
        "llm_temperature" => json!(s.llm_temperature),
        "llm_max_tokens" => json!(s.llm_max_tokens),
        "llm_timeout" => json!(s.llm_timeout),
        _ => Value::Null,
    }
}

fn text(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(|v| v.trim().to_string())
        .ok_or_else(|| "tiene que ser texto".to_string())
}

fn number(value: &Value, min: Option<f64>, max: Option<f64>, integer: bool) -> Result<f64, String> {
    let n = match value {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    if !n.is_finite() {
        return Err("tiene que ser un número".into());
    }
    if integer && n.fract() != 0.0 {
        return Err("tiene que ser un número entero".into());
    }
    if let Some(min) = min {
        if n < min {
            return Err(format!("el mínimo es {min}"));
        }
    }
    if let Some(max) = max {
        if n > max {
            return Err(format!("el máximo es {max}"));
        }
    }
    Ok(n)
}

impl SettingsStore {
    pub fn load(path: PathBuf, mut defaults: Settings) -> Self {
        let mut locked: Vec<&'static str> = Vec::new();
        for (name, value) in [
            ("e2_host", std::env::var("E2_HOST").unwrap_or_default()),
            ("e2_user", std::env::var("E2_USER").unwrap_or_default()),
            ("e2_password", std::env::var("E2_PASSWORD").unwrap_or_default()),
            ("e2_bouquet", std::env::var("E2_BOUQUET").unwrap_or_default()),
        ] {
            if !value.is_empty() {
                locked.push(name);
                match name {
                    "e2_host" => defaults.e2_host = value,
                    "e2_user" => defaults.e2_user = value,
                    "e2_password" => defaults.e2_password = value,
                    "e2_bouquet" => defaults.e2_bouquet = value,
                    _ => {}
                }
            }
        }
        if let Ok(port) = std::env::var("E2_PORT") {
            if let Ok(port) = port.parse() {
                defaults.e2_port = port;
                locked.push("e2_port");
            }
        }
        if let Ok(port) = std::env::var("E2_STREAM_PORT") {
            if let Ok(port) = port.parse() {
                defaults.e2_stream_port = port;
                locked.push("e2_stream_port");
            }
        }

        let mut current = defaults;
        if let Ok(body) = std::fs::read_to_string(&path) {
            if let Ok(data) = serde_json::from_str::<BTreeMap<String, Value>>(&body) {
                for field in FIELDS {
                    if locked.contains(&field.name) {
                        continue;
                    }
                    if let Some(value) = data.get(field.name) {
                        let _ = apply(&mut current, field.name, value);
                    }
                }
            }
        }
        Self { current, path, locked }
    }

    pub fn snapshot(&self) -> Value {
        let mut values = serde_json::Map::new();
        let mut fields = Vec::new();
        for f in FIELDS {
            values.insert(f.name.to_string(), value_of(&self.current, f.name));
            fields.push(json!({
                "name": f.name,
                "section": f.section,
                "type": f.kind,
                "label": f.label,
                "hint": f.hint,
                "min": f.min,
                "max": f.max,
                "options": f.options,
                "secret": f.secret,
                "locked": self.locked.contains(&f.name),
                "has_value": if f.secret { !password_of(&self.current, f.name).is_empty() } else { false },
            }));
        }
        let sections: serde_json::Map<String, Value> = SECTIONS
            .iter()
            .map(|(id, label)| (id.to_string(), json!(label)))
            .collect();
        json!({
            "fields": fields,
            "sections": sections,
            "values": values,
            "locked": self.locked,
        })
    }

    /// Aplica un lote de cambios validados. Devuelve los nombres cambiados o los errores por campo.
    pub fn update(&mut self, changes: &Value) -> Result<Vec<String>, BTreeMap<String, String>> {
        let Some(changes) = changes.as_object() else {
            let mut errors = BTreeMap::new();
            errors.insert("_".to_string(), "los ajustes tienen que ser un objeto".to_string());
            return Err(errors);
        };
        let mut next = self.current.clone();
        let mut changed = Vec::new();
        let mut errors = BTreeMap::new();
        for (name, value) in changes {
            let Some(field) = FIELDS.iter().find(|f| f.name == name) else {
                continue;
            };
            if self.locked.contains(&field.name) {
                errors.insert(name.clone(), "este ajuste lo fija el arranque".into());
                continue;
            }
            if field.secret && value.as_str() == Some("") {
                continue;
            }
            match apply(&mut next, name, value) {
                Ok(()) => changed.push(name.clone()),
                Err(e) => {
                    errors.insert(name.clone(), e);
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        changed.retain(|name| value_of(&self.current, name) != value_of(&next, name) || name.contains("password"));
        self.current = next;
        if !changed.is_empty() {
            self.save();
        }
        Ok(changed)
    }

    pub fn save(&self) {
        let mut data = serde_json::Map::new();
        for f in FIELDS {
            data.insert(f.name.to_string(), raw_of(&self.current, f.name));
        }
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&Value::Object(data)) {
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, &self.path);
            }
        }
    }
}

fn raw_of(s: &Settings, name: &str) -> Value {
    if name == "e2_password" {
        json!(s.e2_password)
    } else if name == "llm_api_key" {
        json!(s.llm_api_key)
    } else {
        value_of(s, name)
    }
}

fn password_of<'a>(s: &'a Settings, name: &str) -> &'a str {
    match name {
        "e2_password" => &s.e2_password,
        "llm_api_key" => &s.llm_api_key,
        _ => "",
    }
}

fn apply(s: &mut Settings, name: &str, value: &Value) -> Result<(), String> {
    match name {
        "e2_host" => {
            let v = text(value)?;
            if !v.is_empty()
                && !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'))
            {
                return Err("escribe solo la dirección o el nombre".into());
            }
            s.e2_host = v;
        }
        "e2_port" => s.e2_port = number(value, Some(1.0), Some(65535.0), true)? as u16,
        "e2_stream_port" => s.e2_stream_port = number(value, Some(1.0), Some(65535.0), true)? as u16,
        "e2_user" => s.e2_user = text(value)?,
        "e2_password" => s.e2_password = text(value)?,
        "e2_bouquet" => s.e2_bouquet = text(value)?,
        "video_mode" => {
            let v = text(value)?;
            if !["auto", "direct", "transcode"].contains(&v.as_str()) {
                return Err("elige una de las opciones".into());
            }
            s.video_mode = v;
        }
        "low_power" => s.low_power = value.as_bool().ok_or("tiene que ser sí o no")?,
        "video_deinterlace" => {
            let v = text(value)?;
            if !["auto", "yadif", "bwdif", "off"].contains(&v.as_str()) {
                return Err("elige una de las opciones".into());
            }
            s.video_deinterlace = v;
        }
        "video_scaler" => {
            let v = text(value)?;
            if !["lanczos", "bicubic", "bilinear"].contains(&v.as_str()) {
                return Err("elige una de las opciones".into());
            }
            s.video_scaler = v;
        }
        "video_aspect" => {
            let v = text(value)?;
            if !["auto", "16:9", "4:3", "zoom"].contains(&v.as_str()) {
                return Err("elige una de las opciones".into());
            }
            s.video_aspect = v;
        }
        "update_minutes" => s.update_minutes = number(value, Some(5.0), Some(1440.0), true)? as u32,
        "epg_enabled" => s.epg_enabled = value.as_bool().ok_or("tiene que ser sí o no")?,
        "epg_hours" => s.epg_hours = number(value, Some(1.0), Some(72.0), true)? as u32,
        "epg_source" | "epg_map_source" | "llm_url" => {
            let v = text(value)?;
            if !v.starts_with("http://") && !v.starts_with("https://") {
                return Err("tiene que empezar por http:// o https://".into());
            }
            match name {
                "epg_source" => s.epg_source = v,
                "epg_map_source" => s.epg_map_source = v,
                _ => s.llm_url = v,
            }
        }
        "ai_enabled" => s.ai_enabled = value.as_bool().ok_or("tiene que ser sí o no")?,
        "llm_model" => s.llm_model = text(value)?,
        "llm_api_key" => s.llm_api_key = text(value)?,
        "llm_temperature" => s.llm_temperature = number(value, Some(0.0), Some(2.0), false)?,
        "llm_max_tokens" => s.llm_max_tokens = number(value, Some(16.0), Some(8192.0), true)? as u32,
        "llm_timeout" => s.llm_timeout = number(value, Some(5.0), Some(900.0), false)?,
        _ => {}
    }
    Ok(())
}

pub fn default_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> SettingsStore {
        SettingsStore {
            current: Settings::default(),
            path: std::env::temp_dir().join("krs-settings-test.json"),
            locked: Vec::new(),
        }
    }

    #[test]
    fn valida_puertos_y_opciones() {
        let mut s = store();
        let changes = serde_json::json!({ "e2_port": 99999 });
        assert!(s.update(&changes).is_err());
        let changes = serde_json::json!({ "video_mode": "magia" });
        assert!(s.update(&changes).is_err());
        let changes = serde_json::json!({ "video_deinterlace": "bwdif", "video_mode": "direct" });
        let changed = s.update(&changes).unwrap();
        assert!(changed.contains(&"video_deinterlace".to_string()));
        assert_eq!(s.current.video_mode, "direct");
    }

    #[test]
    fn un_secreto_vacio_no_borra_el_guardado() {
        let mut s = store();
        s.current.e2_password = "secreta".into();
        s.update(&serde_json::json!({ "e2_password": "" })).unwrap();
        assert_eq!(s.current.e2_password, "secreta");
    }

    #[test]
    fn el_snapshot_no_expone_el_secreto() {
        let mut s = store();
        s.current.e2_password = "secreta".into();
        let snap = s.snapshot();
        assert_eq!(snap["values"]["e2_password"], "");
        assert!(snap["fields"].as_array().unwrap().iter().any(|f| f["secret"] == true));
    }
}

//! Estado en memoria y persistencia en JSON: canales, guía y el mapa de referencias.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::deco::Channel;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Programme {
    pub start: i64,
    pub end: i64,
    pub title: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub cat: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Meta {
    pub updated: Option<i64>,
    pub checked: Option<i64>,
    pub error: Option<String>,
    #[serde(default)]
    pub bouquet: String,
    #[serde(default)]
    pub count: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EpgMeta {
    pub updated: Option<i64>,
    pub checked: Option<i64>,
    pub error: Option<String>,
    #[serde(default)]
    pub channels: usize,
}

#[derive(Default)]
pub struct Store {
    pub channels: Vec<Channel>,
    pub meta: Meta,
    pub epg: HashMap<String, Vec<Programme>>,
    pub epg_map: HashMap<String, String>,
    pub epg_meta: EpgMeta,
    channels_path: PathBuf,
    map_path: PathBuf,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let body = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&body).ok()
}

fn write_json(path: &Path, value: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(value) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

impl Store {
    pub fn load(data_dir: &Path) -> Self {
        let channels_path = data_dir.join("channels.json");
        let map_path = data_dir.join("epg_map.json");
        let mut store = Store {
            channels_path: channels_path.clone(),
            map_path: map_path.clone(),
            ..Store::default()
        };
        if let Some(cached) = read_json::<ChannelCache>(&channels_path) {
            store.channels = cached.channels;
            store.meta = cached.meta;
        }
        if let Some(mapped) = read_json::<MapCache>(&map_path) {
            store.epg_map = mapped.map;
        }
        store.apply_epg_map();
        store
    }

    pub fn apply_epg_map(&mut self) {
        for channel in &mut self.channels {
            if let Some(id) = self.epg_map.get(&channel.id) {
                channel.epg = id.clone();
            }
        }
    }

    pub fn save_channels(&self) {
        write_json(
            &self.channels_path,
            &json!({ "meta": self.meta, "channels": self.channels }),
        );
    }

    pub fn save_map(&self) {
        write_json(&self.map_path, &json!({ "map": self.epg_map }));
    }

    pub fn epg_id_of(&self, channel: &Channel) -> String {
        if !channel.epg.is_empty() {
            channel.epg.clone()
        } else {
            self.epg_map.get(&channel.id).cloned().unwrap_or_default()
        }
    }

    pub fn find(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn upcoming(&self, now: i64) -> Value {
        let mut out = serde_json::Map::new();
        for (id, programmes) in &self.epg {
            let head: Vec<&Programme> = programmes.iter().filter(|p| p.end > now).take(3).collect();
            if !head.is_empty() {
                out.insert(id.clone(), json!(head));
            }
        }
        json!({
            "updated": self.epg_meta.updated,
            "checked": self.epg_meta.checked,
            "error": self.epg_meta.error,
            "now": out,
        })
    }

    pub fn guide(&self, id: &str, now: i64) -> Value {
        let empty = Vec::new();
        let items = self.epg.get(id).unwrap_or(&empty);
        let list: Vec<&Programme> = items.iter().filter(|p| p.end > now).take(60).collect();
        json!({ "id": id, "programmes": list })
    }
}

#[derive(Serialize, Deserialize)]
struct ChannelCache {
    #[serde(default)]
    meta: Meta,
    #[serde(default)]
    channels: Vec<Channel>,
}

#[derive(Serialize, Deserialize)]
struct MapCache {
    #[serde(default)]
    map: HashMap<String, String>,
}

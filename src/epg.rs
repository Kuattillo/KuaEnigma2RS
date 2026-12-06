//! Guía de programación (XMLTV de Koala) y su mapa de referencias.
//!
//! El XMLTV se lee en streaming con quick-xml: no se construye un árbol de 80 MB, solo se guardan
//! los programas que aún no han terminado.

use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use chrono::NaiveDateTime;
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::store::Programme;

const MAX_GZ: usize = 15_000_000;
const MAX_XML: usize = 80_000_000;
const DESC_LIMIT: usize = 600;

pub fn xmltv_ts(value: &str) -> Option<i64> {
    let text = value.trim();
    if text.len() < 14 {
        return None;
    }
    let base = NaiveDateTime::parse_from_str(&text[..14], "%Y%m%d%H%M%S")
        .ok()?
        .and_utc()
        .timestamp();
    let rest = text[14..].trim();
    let mut offset = 0i64;
    if !rest.is_empty() && rest != "Z" {
        let bytes = rest.as_bytes();
        if bytes.len() >= 5 && (bytes[0] == b'+' || bytes[0] == b'-') {
            let hh = rest[1..3].parse::<i64>().ok()?;
            let mm = rest[3..5].parse::<i64>().ok()?;
            let sign = if bytes[0] == b'-' { -1 } else { 1 };
            offset = sign * (hh * 3600 + mm * 60);
        }
    }
    Some(base - offset)
}

/// Normaliza un nombre para casar canales que cambian de referencia al reescanear.
pub fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars().flat_map(|c| c.to_lowercase()) {
        match c {
            'á' | 'à' | 'ä' | 'â' => out.push('a'),
            'é' | 'è' | 'ë' | 'ê' => out.push('e'),
            'í' | 'ì' | 'ï' | 'î' => out.push('i'),
            'ó' | 'ò' | 'ö' | 'ô' => out.push('o'),
            'ú' | 'ù' | 'ü' | 'û' => out.push('u'),
            'ñ' => out.push('n'),
            'ç' => out.push('c'),
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out
}

pub async fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header("Accept", "*/*")
        .send()
        .await
        .map_err(|e| format!("no se pudo descargar la guía: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("la guía respondió HTTP {}", response.status()));
    }
    let body = response.bytes().await.map_err(|e| e.to_string())?;
    if body.len() > limit {
        return Err("la guía es demasiado grande".into());
    }
    Ok(body.to_vec())
}

pub fn gunzip(body: Vec<u8>) -> Result<Vec<u8>, String> {
    if body.len() < 2 || body[0] != 0x1f || body[1] != 0x8b {
        return Ok(body);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(body.as_slice())
        .take(MAX_XML as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("la guía comprimida no se puede abrir: {e}"))?;
    if out.len() > MAX_XML {
        return Err("la guía descomprimida es demasiado grande".into());
    }
    Ok(out)
}

/// Mapa `referencia de servicio -> id de la guía`.
///
/// Formato de Koala: `<channel id="LA 1 HD">1:0:1:…</channel>`.
pub fn parse_map(data: &[u8]) -> HashMap<String, String> {
    let text = String::from_utf8_lossy(data);
    let mut reader = Reader::from_str(&text);
    let mut out = HashMap::new();
    let mut current_id = String::new();
    let mut in_channel = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == b"channel" => {
                current_id = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == b"id")
                    .map(|a| String::from_utf8_lossy(&a.value).trim().to_string())
                    .unwrap_or_default();
                in_channel = true;
            }
            Ok(Event::Text(e)) if in_channel && !current_id.is_empty() => {
                if let Ok(value) = e.unescape() {
                    let reference = value.trim();
                    if reference.matches(':').count() >= 5 {
                        out.insert(reference.to_string(), current_id.clone());
                    }
                }
            }
            Ok(Event::End(e)) if e.name().as_ref() == b"channel" => {
                in_channel = false;
                current_id.clear();
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    out
}

fn push_limited(target: &mut String, text: &str, limit: usize) {
    for c in text.chars() {
        if target.len() + c.len_utf8() > limit {
            break;
        }
        target.push(c);
    }
}

pub struct Guide {
    pub programmes: HashMap<String, Vec<Programme>>,
    pub names: HashMap<String, String>,
}

/// Lee el XMLTV y devuelve solo lo que aún no ha terminado.
pub fn parse_xmltv(data: &[u8], now: i64) -> Guide {
    let text = String::from_utf8_lossy(data);
    let mut reader = Reader::from_str(&text);
    reader.config_mut().trim_text(false);
    let mut programmes: HashMap<String, Vec<Programme>> = HashMap::new();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut current: Option<(String, Programme)> = None;
    let mut field: Option<&'static str> = None;
    let mut channel_id = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"programme" => {
                    let mut channel = String::new();
                    let mut start = 0i64;
                    let mut end = 0i64;
                    for attr in e.attributes().flatten() {
                        let key = attr.key.as_ref();
                        let value = String::from_utf8_lossy(&attr.value).to_string();
                        match key {
                            b"channel" => channel = value,
                            b"start" => start = xmltv_ts(&value).unwrap_or(0),
                            b"stop" => end = xmltv_ts(&value).unwrap_or(0),
                            _ => {}
                        }
                    }
                    if !channel.is_empty() && end > start && end > now - 86_400 {
                        current = Some((
                            channel,
                            Programme {
                                start,
                                end,
                                title: String::new(),
                                desc: String::new(),
                                cat: String::new(),
                            },
                        ));
                    } else {
                        current = None;
                    }
                }
                b"channel" => {
                    channel_id = e
                        .attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == b"id")
                        .map(|a| String::from_utf8_lossy(&a.value).to_string())
                        .unwrap_or_default();
                }
                b"display-name" if !channel_id.is_empty() => field = Some("name"),
                b"title" if current.is_some() => field = Some("title"),
                b"desc" if current.is_some() => field = Some("desc"),
                b"category" if current.is_some() => field = Some("cat"),
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if let Some(which) = field {
                    if let Ok(value) = e.unescape() {
                        match which {
                            "name" => {
                                let name = value.trim();
                                if !name.is_empty() && !channel_id.is_empty() {
                                    names.entry(normalize(name)).or_insert_with(|| channel_id.clone());
                                }
                            }
                            "title" => {
                                if let Some((_, p)) = current.as_mut() {
                                    p.title.push_str(value.trim());
                                }
                            }
                            "desc" => {
                                if let Some((_, p)) = current.as_mut() {
                                    push_limited(&mut p.desc, value.trim(), DESC_LIMIT);
                                }
                            }
                            "cat" => {
                                if let Some((_, p)) = current.as_mut() {
                                    p.cat.push_str(value.trim());
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"title" | b"desc" | b"category" | b"display-name" => field = None,
                b"programme" => {
                    if let Some((channel, programme)) = current.take() {
                        if !programme.title.is_empty() {
                            programmes.entry(channel).or_default().push(programme);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    for list in programmes.values_mut() {
        list.sort_by_key(|p| p.start);
    }
    Guide { programmes, names }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_fechas_xmltv() {
        assert_eq!(xmltv_ts("20261206120000 +0100"), Some(1796554800));
        assert_eq!(xmltv_ts("20261206120000"), Some(1796558400));
        assert_eq!(xmltv_ts("vaya"), None);
    }

    #[test]
    fn normaliza_nombres() {
        assert_eq!(normalize("M+ Cine Español"), "mcineespanol");
        assert_eq!(normalize("LA 1 HD"), "la1hd");
    }

    #[test]
    fn lee_xmltv_conserva_el_dia_y_descarta_lo_viejo() {
        let xml = br#"<?xml version="1.0"?><tv>
          <channel id="canal.uno"><display-name>Canal Uno</display-name></channel>
          <programme start="20261205100000 +0100" stop="20261205110000 +0100" channel="canal.uno">
            <title>Viejo</title></programme>
          <programme start="20261206100000 +0100" stop="20261206110000 +0100" channel="canal.uno">
            <title>Pasado</title></programme>
          <programme start="20261206200000 +0100" stop="20261206213000 +0100" channel="canal.uno">
            <title>Futuro</title><desc>Una sinopsis</desc><category>Serie</category></programme>
        </tv>"#;
        let now = xmltv_ts("20261206120000 +0100").unwrap();
        let guide = parse_xmltv(xml, now);
        let list = guide.programmes.get("canal.uno").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "Pasado");
        assert_eq!(list[1].title, "Futuro");
        assert!(list.iter().all(|p| p.title != "Viejo"));
        assert_eq!(list[1].desc, "Una sinopsis");
        assert_eq!(guide.names.get("canaluno").map(String::as_str), Some("canal.uno"));
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;

    #[test]
    fn lee_el_mapa_de_koala() {
        let xml = br#"<channels><channel id="LA 1 HD">1:0:1:76C2:40E:1:C00000:0:0:0:</channel>
        <channel id="M+ Cine">1:0:19:7539:426:1:C00000:0:0:0:</channel></channels>"#;
        let map = parse_map(xml);
        assert_eq!(map.get("1:0:1:76C2:40E:1:C00000:0:0:0:").map(String::as_str), Some("LA 1 HD"));
        assert_eq!(map.len(), 2);
    }
}

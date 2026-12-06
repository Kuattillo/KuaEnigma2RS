//! Lectura del MPEG-TS que entrega el deco: PAT, PMT, códecs, pistas de audio y si el navegador
//! puede reproducirlo tal cual. Sin dependencias externas: son 188 bytes por paquete y PSI.

use std::collections::HashMap;

pub const PROBE_BYTES: usize = 1_500_000;
pub const PROBE_SECONDS: f64 = 6.0;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct AudioTrack {
    pub index: usize,
    pub pid: u16,
    pub codec: String,
    pub lang: String,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct Probe {
    pub vcodec: String,
    pub acodecs: Vec<String>,
    pub direct: bool,
    pub sid: u16,
    pub pmt_pid: u16,
    pub es_pids: Vec<u16>,
    pub pcr_pid: u16,
    pub program_index: usize,
    pub audio_tracks: Vec<AudioTrack>,
    pub audio_default: usize,
    pub copyable: bool,
    pub video_pid: u16,
    pub programs: usize,
}

pub fn service_id(reference: &str) -> u16 {
    reference
        .split(':')
        .nth(3)
        .and_then(|v| u16::from_str_radix(v, 16).ok())
        .unwrap_or(0)
}

pub fn align(data: &[u8]) -> usize {
    if data.len() < 377 {
        return 0;
    }
    for offset in 0..376.min(data.len() - 376) {
        if data[offset] == 0x47 && data[offset + 188] == 0x47 {
            return offset;
        }
    }
    0
}

/// Secciones PSI completas (PAT/PMT), reensambladas aunque ocupen varios paquetes.
pub fn sections(data: &[u8], pid_wanted: Option<u16>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pending: HashMap<u16, Vec<u8>> = HashMap::new();
    let start = align(data);
    let mut i = start;
    while i + 187 < data.len() {
        let packet = &data[i..i + 188];
        i += 188;
        if packet[0] != 0x47 {
            continue;
        }
        let pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
        if pid_wanted.is_some_and(|wanted| wanted != pid) {
            continue;
        }
        let afc = (packet[3] >> 4) & 0x03;
        if afc & 0x01 == 0 {
            continue;
        }
        let mut pos = 4usize;
        if afc & 0x02 != 0 {
            pos += 1 + packet[4] as usize;
        }
        if pos >= 188 {
            continue;
        }
        let body = &packet[pos..];
        if packet[1] & 0x40 != 0 {
            let pointer = body[0] as usize;
            if 1 + pointer <= body.len() {
                pending.insert(pid, body[1 + pointer..].to_vec());
            }
        } else if let Some(buf) = pending.get_mut(&pid) {
            buf.extend_from_slice(body);
        } else {
            continue;
        }
        loop {
            let Some(buf) = pending.get(&pid) else { break };
            if buf.len() < 3 {
                break;
            }
            let length = (((buf[1] & 0x0F) as usize) << 8) | buf[2] as usize;
            let total = 3 + length;
            if buf.len() < total {
                break;
            }
            out.push((pid, buf[..total].to_vec()));
            let rest = buf[total..].to_vec();
            pending.insert(pid, rest);
        }
    }
    out
}

pub fn parse_pat(section: &[u8]) -> Vec<(u16, u16)> {
    if section.len() < 12 || section[0] != 0x00 {
        return Vec::new();
    }
    let length = (((section[1] & 0x0F) as usize) << 8) | section[2] as usize;
    let end = (3 + length).saturating_sub(4).min(section.len());
    let body = &section[8..end];
    let mut out = Vec::new();
    for chunk in body.chunks_exact(4) {
        let program = ((chunk[0] as u16) << 8) | chunk[1] as u16;
        let pid = (((chunk[2] & 0x1F) as u16) << 8) | chunk[3] as u16;
        if program != 0 {
            out.push((program, pid));
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct Stream {
    pub pid: u16,
    pub kind: u8,
    pub lang: String,
    pub tags: Vec<u8>,
}

pub fn es_streams(section: &[u8]) -> Vec<Stream> {
    let length = (((section[1] & 0x0F) as usize) << 8) | section[2] as usize;
    if section.len() < 12 {
        return Vec::new();
    }
    let end = (3 + length).saturating_sub(4).min(section.len());
    let body = &section[8..end];
    if body.len() < 4 {
        return Vec::new();
    }
    let info_len = (((body[2] & 0x0F) as usize) << 8) | body[3] as usize;
    let mut i = 4 + info_len;
    let mut out = Vec::new();
    while i + 4 < body.len() {
        let kind = body[i];
        let pid = (((body[i + 1] & 0x1F) as u16) << 8) | body[i + 2] as u16;
        let es_len = (((body[i + 3] & 0x0F) as usize) << 8) | body[i + 4] as usize;
        let mut lang = String::new();
        let mut tags = Vec::new();
        let mut j = i + 5;
        let stop = (i + 5 + es_len).min(body.len());
        while j + 1 < stop {
            let tag = body[j];
            let size = body[j + 1] as usize;
            tags.push(tag);
            if tag == 0x0A && j + 4 <= stop {
                lang = String::from_utf8_lossy(&body[j + 2..j + 5]).trim().to_lowercase();
            }
            j += 2 + size;
        }
        out.push(Stream { pid, kind, lang, tags });
        i += 5 + es_len;
    }
    out
}

pub fn is_audio(stream: &Stream) -> bool {
    match stream.kind {
        0x03 | 0x04 | 0x0F | 0x11 | 0x81 | 0x87 => true,
        0x06 => {
            stream.tags.iter().any(|t| [0x6A, 0x7A, 0x81].contains(t))
                && !stream.tags.iter().any(|t| [0x59, 0x56].contains(t))
        }
        _ => false,
    }
}

pub fn codec_name(kind: u8) -> &'static str {
    match kind {
        0x01 => "mpeg1",
        0x02 => "mpeg2",
        0x1B => "h264",
        0x24 => "hevc",
        0x10 => "mpeg4",
        0x03 => "mp2",
        0x04 => "mp3",
        0x0F => "aac",
        0x06 => "privado",
        0x81 => "ac3",
        0x87 => "eac3",
        _ => "desconocido",
    }
}

fn language_name(lang: &str) -> String {
    match lang {
        "spa" | "es" | "esp" => "Español",
        "eng" | "en" => "Inglés",
        "fra" | "fre" | "fr" => "Francés",
        "deu" | "ger" | "de" => "Alemán",
        "ita" | "it" => "Italiano",
        "por" | "pt" => "Portugués",
        "cat" | "ca" => "Català",
        "eus" | "baq" => "Euskera",
        "glg" | "gl" => "Galego",
        "qaa" | "qab" => "Original",
        "und" => "Sin idioma",
        "" => "",
        other => return other.to_uppercase(),
    }
    .to_string()
}

pub fn default_audio(tracks: &[AudioTrack]) -> usize {
    for wanted in ["spa", "es", "esp"] {
        if let Some(track) = tracks.iter().find(|t| t.lang == wanted) {
            return track.index;
        }
    }
    0
}

fn video_payload(data: &[u8], pid: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let start = align(data);
    let mut i = start;
    while i + 187 < data.len() {
        let packet = &data[i..i + 188];
        i += 188;
        if packet[0] != 0x47 {
            continue;
        }
        let packet_pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
        if packet_pid != pid {
            continue;
        }
        let afc = (packet[3] >> 4) & 0x03;
        let mut pos = 4usize;
        if afc & 0x02 != 0 {
            pos += 1 + packet[4] as usize;
        }
        if pos < 188 && packet[3] & 0x10 != 0 {
            out.extend_from_slice(&packet[pos..]);
        }
    }
    out
}

/// ¿Trae SPS y un IDR? Sin ellos el navegador no puede empezar a decodificar una copia del TS.
pub fn clean_start(data: &[u8], pid: u16) -> bool {
    let payload = video_payload(data, pid);
    let mut sps = false;
    let mut i = 0usize;
    while let Some(found) = payload[i..].windows(3).position(|w| w == b"\x00\x00\x01") {
        let at = i + found;
        if at + 3 >= payload.len() {
            return false;
        }
        let kind = payload[at + 3] & 0x1F;
        if kind == 7 {
            sps = true;
        } else if kind == 5 && sps {
            return true;
        }
        i = at + 3;
    }
    false
}

/// ¿El final de la ventana ya va en claro? Si OSCam acaba de arrancar, los primeros paquetes llegan
/// cifrados y el resto no: eso no es un canal cifrado, es calentamiento.
pub fn tail_clear(data: &[u8], pids: &[u16]) -> bool {
    let mut packets: Vec<(bool, bool)> = Vec::new(); // (es_del_programa, cifrado)
    let start = align(data);
    let mut i = start;
    while i + 187 < data.len() {
        let packet = &data[i..i + 188];
        i += 188;
        if packet[0] != 0x47 {
            continue;
        }
        let pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
        if pids.contains(&pid) {
            packets.push((true, (packet[3] >> 6) & 0x03 != 0));
        }
    }
    if packets.len() < 20 {
        return false;
    }
    let tail = &packets[packets.len() * 3 / 4..];
    tail.iter().all(|(_, scrambled)| !scrambled)
}

/// Paquetes cifrados y totales de los PIDs del programa (el resto del múltiplex puede ir cifrado y no importa).
pub fn scrambled_stats(data: &[u8], pids: &[u16]) -> (usize, usize) {
    let mut scrambled_count = 0;
    let mut total = 0;
    let start = align(data);
    let mut i = start;
    while i + 187 < data.len() {
        let packet = &data[i..i + 188];
        i += 188;
        if packet[0] != 0x47 {
            continue;
        }
        let pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
        if !pids.contains(&pid) {
            continue;
        }
        total += 1;
        if (packet[3] >> 6) & 0x03 != 0 {
            scrambled_count += 1;
        }
    }
    (scrambled_count, total)
}

pub fn scrambled(data: &[u8]) -> bool {
    let start = align(data);
    let mut i = start;
    while i + 187 < data.len() {
        let packet = &data[i..i + 188];
        i += 188;
        if packet[0] != 0x47 {
            continue;
        }
        if (packet[3] >> 6) & 0x03 != 0 {
            return true;
        }
    }
    false
}

/// ¿Ya llegó el PMT del programa con su vídeo?
pub fn has_video(data: &[u8], sid: u16) -> bool {
    let mut pat = HashMap::new();
    for (pid, section) in sections(data, Some(0)) {
        if pid == 0 {
            for (program, pmt) in parse_pat(&section) {
                pat.insert(program, pmt);
            }
        }
    }
    let pmt = pat
        .get(&sid)
        .copied()
        .or_else(|| pat.values().next().copied())
        .unwrap_or(0);
    if pmt == 0 {
        return false;
    }
    sections(data, Some(pmt)).iter().any(|(_, s)| {
        es_streams(s)
            .iter()
            .any(|e| matches!(e.kind, 0x01 | 0x02 | 0x10 | 0x1B | 0x24))
    })
}

pub fn parse_probe(data: &[u8], reference: &str) -> Probe {
    let sid = service_id(reference);
    let mut pat: HashMap<u16, u16> = HashMap::new();
    for (_, section) in sections(data, Some(0)) {
        if section.first() == Some(&0x00) {
            for (program, pid) in parse_pat(&section) {
                pat.insert(program, pid);
            }
        }
    }
    let wanted = if pat.contains_key(&sid) {
        sid
    } else {
        pat.keys().next().copied().unwrap_or(0)
    };
    let pmt_pid = pat.get(&wanted).copied().unwrap_or(0);
    let mut probe = Probe {
        sid: wanted,
        pmt_pid,
        program_index: pat.keys().position(|&p| p == wanted).map(|i| i + 1).unwrap_or(1),
        vcodec: "desconocido".into(),
        acodecs: vec!["ninguno".into()],
        programs: pat.len(),
        ..Probe::default()
    };
    if pmt_pid == 0 {
        return probe;
    }
    for (_, section) in sections(data, Some(pmt_pid)) {
        if section.len() < 12 || section[0] != 0x02 {
            continue;
        }
        let length = (((section[1] & 0x0F) as usize) << 8) | section[2] as usize;
        let end = (3 + length).saturating_sub(4).min(section.len());
        let body = &section[8..end];
        if body.len() < 4 {
            continue;
        }
        probe.pcr_pid = (((body[0] & 0x1F) as u16) << 8) | body[1] as u16;
        let streams = es_streams(&section);
        let video: Vec<&Stream> = streams
            .iter()
            .filter(|s| matches!(s.kind, 0x01 | 0x02 | 0x10 | 0x1B | 0x24))
            .collect();
        if video.is_empty() {
            continue;
        }
        probe.vcodec = codec_name(video[0].kind).to_string();
        probe.video_pid = video[0].pid;
        probe.es_pids = streams.iter().map(|s| s.pid).collect();
        probe.es_pids.sort_unstable();
        probe.es_pids.dedup();
        let mut tracks = Vec::new();
        for stream in &streams {
            if !is_audio(stream) {
                continue;
            }
            let codec = if stream.kind == 0x06 {
                if stream.tags.contains(&0x6A) {
                    "ac3"
                } else if stream.tags.contains(&0x7A) {
                    "eac3"
                } else {
                    "privado"
                }
            } else {
                codec_name(stream.kind)
            };
            let label = if stream.lang.is_empty() {
                format!("Pista {}", tracks.len() + 1)
            } else {
                language_name(&stream.lang)
            };
            tracks.push(AudioTrack {
                index: tracks.len(),
                pid: stream.pid,
                codec: codec.to_string(),
                lang: stream.lang.clone(),
                label,
            });
        }
        let audio_types: Vec<u8> = streams.iter().filter(|s| is_audio(s)).map(|s| s.kind).collect();
        probe.acodecs = if audio_types.is_empty() {
            vec!["ninguno".into()]
        } else {
            audio_types.iter().map(|k| codec_name(*k).to_string()).collect()
        };
        probe.direct = video[0].kind == 0x1B && !audio_types.is_empty() && audio_types.iter().all(|k| *k == 0x0F);
        probe.copyable = video[0].kind == 0x1B && clean_start(data, video[0].pid);
        probe.audio_default = default_audio(&tracks);
        probe.audio_tracks = tracks;
        break;
    }
    probe
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sid_de_una_referencia() {
        assert_eq!(service_id("1:0:19:749A:41C:1:C00000:0:0:0:"), 0x749A);
        assert_eq!(service_id("vaya"), 0);
    }

    #[test]
    fn resuelve_el_pat() {
        // PAT de una sección con un programa 0x0001 -> PMT 0x1000
        let pat: [u8; 16] = [
            0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xF0, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ];
        let programs = parse_pat(&pat);
        assert_eq!(programs, vec![(1, 0x1000)]);
    }

    #[test]
    fn reconoce_audio_ac3_en_flujo_privado() {
        let ac3 = Stream { pid: 0x101, kind: 0x06, lang: "spa".into(), tags: vec![0x0A, 0x6A] };
        let subs = Stream { pid: 0x102, kind: 0x06, lang: "spa".into(), tags: vec![0x59] };
        assert!(is_audio(&ac3));
        assert!(!is_audio(&subs));
    }

    #[test]
    fn filtra_un_pmt_y_deja_solo_el_audio_elegido() {
        // PMT con vídeo (0x100) y dos audios (0x101, 0x102), sin descriptores.
        let mut section = vec![0x02, 0xB0, 0x00, 0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x00, 0xF0, 0x00];
        for (kind, pid) in [(0x1B, 0x100u16), (0x0F, 0x101), (0x0F, 0x102)] {
            section.extend_from_slice(&[kind, 0xE0 | (pid >> 8) as u8, pid as u8, 0xF0, 0x00]);
        }
        let length = section.len() + 4 - 3;
        section[1] = 0xB0 | ((length >> 8) as u8 & 0x0F);
        section[2] = length as u8;
        let crc = crc32_mpeg(&section);
        section.extend_from_slice(&crc.to_be_bytes());

        let filtered = filter_pmt(&section, &[0x100, 0x101]).expect("pmt filtrado");
        let streams = es_streams(&filtered);
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0].pid, 0x100);
        assert_eq!(streams[1].pid, 0x101);
        // El CRC nuevo tiene que ser válido: recomputarlo sobre todo menos los 4 últimos bytes.
        let body = &filtered[..filtered.len() - 4];
        assert_eq!(crc32_mpeg(body).to_be_bytes(), filtered[filtered.len() - 4..]);
    }

    #[test]
    fn nombre_de_idioma() {
        assert_eq!(language_name("spa"), "Español");
        assert_eq!(language_name("xyz"), "XYZ");
    }
}

pub fn crc32_mpeg(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in data {
        crc ^= (*byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04C1_1DB7 } else { crc << 1 };
        }
    }
    crc
}

/// Reconstruye un PMT dejando solo los flujos cuyo PID está en `keep` (vídeo + un audio).
/// Devuelve la sección completa con su CRC nuevo.
pub fn filter_pmt(section: &[u8], keep: &[u16]) -> Option<Vec<u8>> {
    if section.len() < 12 || section[0] != 0x02 {
        return None;
    }
    let length = (((section[1] & 0x0F) as usize) << 8) | section[2] as usize;
    let total = 3 + length;
    if total > section.len() || total < 12 {
        return None;
    }
    let body_end = total - 4;
    let info_len = (((section[10] & 0x0F) as usize) << 8) | section[11] as usize;
    let mut out = section[..12 + info_len].to_vec();
    let mut i = 12 + info_len;
    while i + 5 <= body_end {
        let pid = (((section[i + 1] & 0x1F) as u16) << 8) | section[i + 2] as u16;
        let es_len = (((section[i + 3] & 0x0F) as usize) << 8) | section[i + 4] as usize;
        if i + 5 + es_len > body_end {
            return None;
        }
        if keep.contains(&pid) {
            out.extend_from_slice(&section[i..i + 5 + es_len]);
        }
        i += 5 + es_len;
    }
    let new_length = out.len() + 1; // cuerpo + CRC, sin contar los 3 bytes de cabecera
    if new_length > 0x3FD {
        return None;
    }
    out[1] = 0xB0 | ((new_length >> 8) as u8 & 0x0F);
    out[2] = new_length as u8;
    let crc = crc32_mpeg(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    Some(out)
}

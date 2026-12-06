//! Cliente del deco Enigma2: OpenWebif (canales, estado, grabaciones, temporizadores)
//! y la URL del servidor de vídeo. Sin estado: cada método pide lo que necesita.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::xml::{self, Node};

const MAX_XML: usize = 20_000_000;
const SEPARATOR: &str = "1:64:";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub struct DecoError(pub String);

impl std::fmt::Display for DecoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for DecoError {}

impl From<xml::XmlError> for DecoError {
    fn from(e: xml::XmlError) -> Self {
        DecoError(e.to_string())
    }
}

impl From<reqwest::Error> for DecoError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            DecoError("el deco no responde (tiempo agotado)".into())
        } else if e.is_connect() {
            DecoError("no se puede conectar con el deco".into())
        } else {
            DecoError(format!("error de red con el deco: {e}"))
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub category: String,
    pub bouquet: String,
    pub logo: String,
    #[serde(default)]
    pub epg: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct About {
    pub model: String,
    pub image: String,
    pub image_version: String,
    pub webif: String,
    pub enigma: String,
    pub mac: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Bouquet {
    pub name: String,
    pub reference: String,
    pub channels: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Timer {
    pub reference: String,
    pub name: String,
    pub begin: i64,
    pub end: i64,
    pub state: String,
    pub disabled: bool,
    pub description: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Movie {
    pub title: String,
    pub description: String,
    pub service: String,
    pub time: String,
    pub length: String,
    pub size: String,
    pub file: String,
    pub reference: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MoviesPage {
    pub dir: String,
    pub dirs: Vec<String>,
    pub movies: Vec<Movie>,
}

pub fn picon_name(reference: &str) -> String {
    let cleaned: String = reference
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    cleaned.trim_matches('_').to_string()
}

pub fn service_ref_ok(reference: &str) -> bool {
    !reference.is_empty() && reference.contains(':') && !reference.starts_with(SEPARATOR)
}

fn parse_about_node(root: &Node) -> About {
    let node = root.child("e2about").unwrap_or(root);
    About {
        model: node.text_of("e2model"),
        image: node.text_of("e2distroversion"),
        image_version: node.text_of("e2imageversion"),
        webif: node.text_of("e2webifversion"),
        enigma: node.text_of("e2enigmaversion"),
        mac: node.text_of("e2lanmac"),
    }
}

fn parse_bouquets_node(root: &Node) -> Vec<Bouquet> {
    let mut out = Vec::new();
    for bouquet in root.children_named("e2bouquet") {
        let name = bouquet.text_of("e2servicename");
        let reference = bouquet.text_of("e2servicereference");
        let mut services = Vec::new();
        bouquet.descendants("e2service", &mut services);
        let channels = services
            .iter()
            .filter(|s| service_ref_ok(&s.text_of("e2servicereference")))
            .count();
        if !name.is_empty() && !reference.is_empty() {
            out.push(Bouquet { name, reference, channels });
        }
    }
    out
}

/// Canales del bouquet pedido (nombre exacto primero, luego por subcadena). Sin nombre, todos sin repetir.
fn parse_channels_node(root: &Node, bouquet_name: &str) -> Vec<Channel> {
    let wanted = bouquet_name.trim().to_lowercase();
    let all: Vec<&Node> = root.children_named("e2bouquet").collect();
    let mut groups: Vec<&Node> = if wanted.is_empty() {
        all
    } else {
        let exact: Vec<&Node> = all
            .iter()
            .copied()
            .filter(|b| b.text_of("e2servicename").to_lowercase() == wanted)
            .collect();
        if !exact.is_empty() {
            exact
        } else {
            all.iter()
                .copied()
                .filter(|b| b.text_of("e2servicename").to_lowercase().contains(&wanted))
                .collect()
        }
    };
    if groups.is_empty() && !wanted.is_empty() {
        return Vec::new();
    }
    groups.sort_by_key(|b| b.text_of("e2servicename"));

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for bouquet in groups {
        let bouquet_label = bouquet.text_of("e2servicename");
        let mut section = String::new();
        let mut services = Vec::new();
        bouquet.descendants("e2service", &mut services);
        for service in services {
            let reference = service.text_of("e2servicereference");
            let name = service.text_of("e2servicename");
            if reference.starts_with(SEPARATOR) {
                let clean = name.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_string();
                if !clean.is_empty() {
                    section = clean;
                }
                continue;
            }
            if !service_ref_ok(&reference) || name.is_empty() || !seen.insert(reference.clone()) {
                continue;
            }
            out.push(Channel {
                id: reference.clone(),
                name,
                category: if section.is_empty() { bouquet_label.clone() } else { section.clone() },
                bouquet: bouquet_label.clone(),
                logo: format!("/picon?ref={}", urlencoding::encode(&reference)),
                epg: String::new(),
            });
        }
    }
    out
}

fn parse_timers_node(root: &Node) -> Vec<Timer> {
    let mut nodes = Vec::new();
    root.descendants("e2timer", &mut nodes);
    nodes
        .into_iter()
        .map(|t| Timer {
            reference: t.text_of("e2servicereference"),
            name: t.text_of("e2name"),
            begin: t.text_of("e2timebegin").parse().unwrap_or(0),
            end: t.text_of("e2timeend").parse().unwrap_or(0),
            state: t.text_of("e2state"),
            disabled: matches!(t.text_of("e2disabled").as_str(), "1" | "true" | "True"),
            description: t.text_of("e2description"),
        })
        .collect()
}

fn parse_movies_node(root: &Node, directory: &str) -> MoviesPage {
    let dirs = root
        .child("e2locations")
        .map(|loc| {
            loc.children_named("e2location")
                .filter_map(|n| {
                    let value = n.trimmed().to_string();
                    let lower = value.to_lowercase();
                    (!value.is_empty() && !lower.contains("trash") && !lower.contains("lost+found"))
                        .then_some(value)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut movies = Vec::new();
    for m in root.children_named("e2movie") {
        let extended = m.text_of("e2descriptionextended");
        movies.push(Movie {
            title: m.text_of("e2title"),
            description: if extended.is_empty() { m.text_of("e2description") } else { extended },
            service: m.text_of("e2servicename"),
            time: m.text_of("e2time"),
            length: m.text_of("e2length"),
            size: m.text_of("e2filesize"),
            file: m.text_of("e2filename"),
            reference: m.text_of("e2servicereference"),
        });
    }
    MoviesPage {
        dir: directory.to_string(),
        dirs,
        movies,
    }
}

#[derive(Clone)]
pub struct Deco {
    pub host: String,
    pub webif_port: u16,
    pub stream_port: u16,
    pub user: String,
    pub password: String,
    client: reqwest::Client,
}

impl Deco {
    pub fn new(host: &str, webif_port: u16, stream_port: u16, user: &str, password: &str) -> Self {
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .no_proxy()
            .build()
            .expect("cliente HTTP");
        Self {
            host: host.to_string(),
            webif_port,
            stream_port,
            user: user.to_string(),
            password: password.to_string(),
            client,
        }
    }

    pub fn webif_base(&self) -> String {
        format!("http://{}:{}", self.host, self.webif_port)
    }

    pub fn stream_base(&self) -> String {
        format!("http://{}:{}", self.host, self.stream_port)
    }

    pub fn stream_url(&self, reference: &str) -> String {
        format!("{}/{}", self.stream_base(), reference)
    }

    pub fn picon_url(&self, reference: &str) -> String {
        format!("{}/picon/{}.png", self.webif_base(), picon_name(reference))
    }

    pub async fn fetch(&self, path: &str, params: &[(&str, String)]) -> Result<Vec<u8>, DecoError> {
        let mut request = self
            .client
            .get(format!("{}{}", self.webif_base(), path))
            .header("Accept", "*/*")
            .header("User-Agent", "KuaEnigma2RS");
        if !params.is_empty() {
            request = request.query(params);
        }
        if !self.user.is_empty() {
            request = request.basic_auth(&self.user, Some(&self.password));
        }
        let response = request.send().await?;
        let status = response.status();
        if !status.is_success() {
            return Err(DecoError(format!("el deco respondió HTTP {status} en {path}")));
        }
        let body = response.bytes().await?;
        if body.len() > MAX_XML {
            return Err(DecoError("la respuesta del deco es demasiado grande".into()));
        }
        Ok(body.to_vec())
    }

    async fn fetch_tree(&self, path: &str, params: &[(&str, String)]) -> Result<Node, DecoError> {
        let body = self.fetch(path, params).await?;
        xml::parse(&body).map_err(DecoError::from)
    }

    pub async fn about(&self) -> Result<About, DecoError> {
        Ok(parse_about_node(&self.fetch_tree("/web/about", &[]).await?))
    }

    pub async fn bouquets(&self) -> Result<Vec<Bouquet>, DecoError> {
        Ok(parse_bouquets_node(&self.fetch_tree("/web/getallservices", &[]).await?))
    }

    pub async fn channels(&self, bouquet: &str) -> Result<Vec<Channel>, DecoError> {
        let tree = self.fetch_tree("/web/getallservices", &[]).await?;
        let list = parse_channels_node(&tree, bouquet);
        if list.is_empty() && !bouquet.trim().is_empty() {
            return Err(DecoError(format!(
                "el deco no tiene ningún bouquet llamado «{bouquet}»"
            )));
        }
        Ok(list)
    }

    pub async fn current(&self) -> Result<(String, String), DecoError> {
        let tree = self.fetch_tree("/web/getcurrent", &[]).await?;
        match tree.child("e2service") {
            Some(service) => Ok((
                service.text_of("e2servicereference"),
                service.text_of("e2servicename"),
            )),
            None => Ok((String::new(), String::new())),
        }
    }

    pub async fn timers(&self) -> Result<Vec<Timer>, DecoError> {
        Ok(parse_timers_node(&self.fetch_tree("/web/timerlist", &[]).await?))
    }

    pub async fn add_timer(
        &self,
        reference: &str,
        begin: i64,
        end: i64,
        name: &str,
        description: &str,
    ) -> Result<(), DecoError> {
        let body = self
            .fetch(
                "/web/timeradd",
                &[
                    ("sRef", reference.to_string()),
                    ("begin", begin.to_string()),
                    ("end", end.to_string()),
                    ("name", name.chars().take(100).collect()),
                    ("description", description.chars().take(200).collect()),
                    ("eventId", "0".into()),
                    ("justplay", "0".into()),
                    ("disabled", "0".into()),
                    ("repeated", "0".into()),
                ],
            )
            .await?;
        let tree = xml::parse(&body).map_err(DecoError::from)?;
        if tree.text_of("e2state").to_lowercase() != "true" {
            let why = tree.text_of("e2statetext");
            return Err(DecoError(if why.is_empty() {
                "el deco no aceptó el temporizador".into()
            } else {
                why
            }));
        }
        Ok(())
    }

    pub async fn delete_timer(&self, reference: &str, begin: i64, end: i64) -> Result<(), DecoError> {
        let body = self
            .fetch(
                "/web/timerdelete",
                &[
                    ("sRef", reference.to_string()),
                    ("begin", begin.to_string()),
                    ("end", end.to_string()),
                ],
            )
            .await?;
        let tree = xml::parse(&body).map_err(DecoError::from)?;
        if tree.text_of("e2state").to_lowercase() != "true" {
            let why = tree.text_of("e2statetext");
            return Err(DecoError(if why.is_empty() {
                "el deco no borró el temporizador".into()
            } else {
                why
            }));
        }
        Ok(())
    }

    pub async fn movies(&self, directory: &str) -> Result<MoviesPage, DecoError> {
        let params: Vec<(&str, String)> = if directory.is_empty() {
            Vec::new()
        } else {
            vec![("dirname", directory.to_string())]
        };
        let tree = self.fetch_tree("/web/movielist", &params).await?;
        Ok(parse_movies_node(&tree, directory))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICES: &[u8] = br#"
    <e2servicelist>
      <e2bouquet>
        <e2servicename>Bouquet de ejemplo</e2servicename>
        <e2servicereference>1:7:1:0:0:0:0:0:0:0:FROM BOUQUET</e2servicereference>
        <e2servicelist>
          <e2service><e2servicereference>1:64:1:0:0:0:0:0:0</e2servicereference><e2servicename>---- CINE ----</e2servicename></e2service>
          <e2service><e2servicereference>1:0:19:749A:41C:1:C00000:0:0:0:</e2servicereference><e2servicename>Canal Uno HD</e2servicename></e2service>
          <e2service><e2servicereference>1:0:1:7792:3E8:1:C00000:0:0:0:</e2servicereference><e2servicename>Canal Dos</e2servicename></e2service>
          <e2service><e2servicereference>1:0:19:749A:41C:1:C00000:0:0:0:</e2servicereference><e2servicename>Canal Uno HD</e2servicename></e2service>
        </e2servicelist>
      </e2bouquet>
    </e2servicelist>"#;

    #[test]
    fn lista_canales_y_secciones() {
        let tree = xml::parse(SERVICES).unwrap();
        let list = parse_channels_node(&tree, "");
        assert_eq!(list.len(), 2, "la cabecera 1:64 no es un canal y no se repiten");
        assert_eq!(list[0].name, "Canal Uno HD");
        assert_eq!(list[0].category, "CINE");
        assert_eq!(list[0].bouquet, "Bouquet de ejemplo");
        assert!(list[0].logo.starts_with("/picon?ref="));
    }

    #[test]
    fn filtra_por_bouquet() {
        let tree = xml::parse(SERVICES).unwrap();
        assert_eq!(parse_channels_node(&tree, "ejemplo").len(), 2);
        assert!(parse_channels_node(&tree, "inexistente").is_empty());
    }

    #[test]
    fn lee_temporizadores() {
        let tree = xml::parse(
            br#"<e2timerlist><e2timer><e2servicereference>1:0:19:AABB::</e2servicereference>
            <e2name>Una pelicula</e2name><e2timebegin>1790000000</e2timebegin>
            <e2timeend>1790003600</e2timeend><e2state>Waiting</e2state>
            <e2disabled>0</e2disabled><e2description>Sinopsis</e2description></e2timer></e2timerlist>"#,
        )
        .unwrap();
        let timers = parse_timers_node(&tree);
        assert_eq!(timers.len(), 1);
        assert_eq!(timers[0].name, "Una pelicula");
        assert_eq!(timers[0].begin, 1790000000);
        assert!(!timers[0].disabled);
    }

    #[test]
    fn lee_grabaciones_y_limpia_carpetas() {
        let tree = xml::parse(
            br#"<e2movielist>
              <e2locations><e2location>/media/hdd/movie/</e2location><e2location>/media/hdd/movie/trashcan</e2location></e2locations>
              <e2movie><e2title>Grabacion</e2title><e2filename>/media/hdd/movie/g.ts</e2filename>
                <e2servicereference>1:0:0:0:0:0:0:0:0:0:/media/hdd/movie/g.ts</e2servicereference>
                <e2descriptionextended>Larga</e2descriptionextended><e2time>1790000000</e2time></e2movie>
            </e2movielist>"#,
        )
        .unwrap();
        let page = parse_movies_node(&tree, "/media/hdd/movie/");
        assert_eq!(page.dirs, vec!["/media/hdd/movie/"]);
        assert_eq!(page.movies.len(), 1);
        assert_eq!(page.movies[0].description, "Larga");
    }

    #[test]
    fn nombre_de_picon() {
        assert_eq!(picon_name("1:0:19:749A:41C:1:C00000:0:0:0:"), "1_0_19_749A_41C_1_C00000_0_0_0");
    }
}

//! Árbol XML mínimo: lo justo para leer las respuestas de OpenWebif con la misma
//! comodidad que ElementTree en Python, sin arrastrar un DOM completo.

use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub text: String,
    pub children: Vec<Node>,
}

#[derive(Debug)]
pub struct XmlError(pub String);

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "XML no válido: {}", self.0)
    }
}

impl std::error::Error for XmlError {}

fn local(name: &[u8]) -> String {
    let raw = String::from_utf8_lossy(name);
    raw.rsplit(':').next().unwrap_or(&raw).to_string()
}

/// Convierte un documento XML en un árbol de nodos.
pub fn parse(data: &[u8]) -> Result<Node, XmlError> {
    let body = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let text = std::str::from_utf8(body).map_err(|e| XmlError(e.to_string()))?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Node> = Vec::with_capacity(16);
    let mut root = Node::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => stack.push(Node {
                name: local(e.name().as_ref()),
                ..Node::default()
            }),
            Ok(Event::Empty(e)) => {
                let node = Node {
                    name: local(e.name().as_ref()),
                    ..Node::default()
                };
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => root.children.push(node),
                }
            }
            Ok(Event::Text(e)) => {
                if let Some(top) = stack.last_mut() {
                    if let Ok(value) = e.unescape() {
                        top.text.push_str(&value);
                    }
                }
            }
            Ok(Event::CData(e)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&String::from_utf8_lossy(&e));
                }
            }
            Ok(Event::End(_)) => {
                if let Some(node) = stack.pop() {
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(node),
                        None => root = node,
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError(format!("{e} en posición {}", reader.buffer_position()))),
            _ => {}
        }
    }
    Ok(root)
}

impl Node {
    /// Primer hijo con ese nombre, o el propio nodo si ya se llama así.
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Todos los descendientes con ese nombre (equivale a `.//tag`).
    pub fn descendants<'a>(&'a self, name: &'a str, out: &mut Vec<&'a Node>) {
        for child in &self.children {
            if child.name == name {
                out.push(child);
            }
            child.descendants(name, out);
        }
    }

    pub fn text_of(&self, name: &str) -> String {
        self.child(name).map(|n| n.text.trim().to_string()).unwrap_or_default()
    }

    pub fn trimmed(&self) -> &str {
        self.text.trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_anidado_y_escapa() {
        let tree = parse(
            br#"<?xml version="1.0"?><e2about><e2model>Vu+ &amp; Uno</e2model><lista><item>a</item><item>b</item></lista></e2about>"#,
        )
        .unwrap();
        assert_eq!(tree.name, "e2about");
        assert_eq!(tree.text_of("e2model"), "Vu+ & Uno");
        let mut items = Vec::new();
        tree.descendants("item", &mut items);
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].trimmed(), "b");
    }

    #[test]
    fn rechaza_basura() {
        assert!(parse(b"<a><b></a>").is_err());
    }
}

//! Proveedor web: sugerencia de búsqueda en Google con puntuación baja para quedar al final.

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

use crate::text::t_or;

/// Codifica una consulta para el parámetro `q` (espacios como `+`, resto en `%XX`).
pub fn encode_query(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Devuelve siempre una sugerencia "Buscar en la web: <texto>" con `launch` a Google.
#[derive(Clone, Copy, Debug, Default)]
pub struct WebProvider;

impl WebProvider {
    pub fn new() -> Self {
        Self
    }
}

impl SearchProvider for WebProvider {
    fn kind(&self) -> SearchKind {
        SearchKind::Web
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        let trimmed = text.trim();
        if limit == 0 || trimmed.is_empty() {
            return Vec::new();
        }
        let label = t_or("search.web.title", "Buscar en la web");
        let subtitle = t_or("search.web.subtitle", "Google");
        vec![SearchResult {
            id: format!("web:{}", trimmed.to_lowercase()),
            title: format!("{label}: {trimmed}"),
            subtitle,
            kind: SearchKind::Web,
            score: 0.1,
            launch: format!("https://www.google.com/search?q={}", encode_query(trimmed)),
        }]
    }
}

#[cfg(test)]
#[path = "../tests/unit/web_tests.rs"]
mod tests;

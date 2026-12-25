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
mod tests {
    use super::*;

    #[test]
    fn codifica_la_consulta() {
        assert_eq!(encode_query("hola mundo"), "hola+mundo");
        assert_eq!(encode_query("a+b&c=d"), "a%2Bb%26c%3Dd");
        assert_eq!(encode_query("canción ñ"), "canci%C3%B3n+%C3%B1");
    }

    #[test]
    fn devuelve_sugerencia_web_siempre_con_score_bajo() {
        let results = WebProvider::new().query("  rust windows  ", 5);
        assert_eq!(results.len(), 1);
        let result = &results[0];
        assert_eq!(result.kind, SearchKind::Web);
        assert!(result.title.ends_with(": rust windows"));
        assert!(result.title.to_lowercase().contains("rust windows"));
        assert!(result.score < 0.5);
        assert_eq!(
            result.launch,
            "https://www.google.com/search?q=rust+windows"
        );
        assert_eq!(result.id, "web:rust windows");
    }

    #[test]
    fn ignora_consultas_vacias_y_limite_cero() {
        let provider = WebProvider::new();
        assert!(provider.query("   ", 5).is_empty());
        assert!(provider.query("", 5).is_empty());
        assert!(provider.query("algo", 0).is_empty());
    }
}

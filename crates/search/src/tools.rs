//! Proveedor de herramientas: busca por nombre y descripción traducidos y por id.

use std::borrow::Cow;

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

use crate::text::score_match;

/// Herramienta buscable: `name_key` y `description_key` son claves i18n.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolEntry {
    pub id: String,
    pub name_key: String,
    pub description_key: String,
}

impl ToolEntry {
    pub fn new(
        id: impl Into<String>,
        name_key: impl Into<String>,
        description_key: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name_key: name_key.into(),
            description_key: description_key.into(),
        }
    }
}

/// Busca herramientas y devuelve resultados con `launch = "tool:<id>"`.
#[derive(Clone, Debug, Default)]
pub struct ToolNameProvider {
    entries: Vec<ToolEntry>,
}

impl ToolNameProvider {
    pub fn new(entries: Vec<ToolEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[ToolEntry] {
        &self.entries
    }
}

/// Convierte un id como `image.convert` en texto comparable (`image convert`).
fn id_as_text(id: &str) -> Cow<'_, str> {
    if id.contains(['.', '_', '-']) {
        Cow::Owned(
            id.split(['.', '_', '-'])
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        )
    } else {
        Cow::Borrowed(id)
    }
}

impl SearchProvider for ToolNameProvider {
    fn kind(&self) -> SearchKind {
        SearchKind::Tool
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        if limit == 0 || text.trim().is_empty() {
            return Vec::new();
        }
        let mut results: Vec<SearchResult> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let name = dux_core::i18n::t(&entry.name_key);
                let description = dux_core::i18n::t(&entry.description_key);
                let by_name = score_match(text, &name);
                let by_description = score_match(text, &description).map(|score| score * 0.6);
                let id_text = id_as_text(&entry.id);
                let by_id = score_match(text, &id_text).map(|score| score * 0.7);
                let score = [by_name, by_description, by_id]
                    .into_iter()
                    .flatten()
                    .fold(0.0f32, f32::max);
                if score <= 0.0 {
                    return None;
                }
                let launch = format!("tool:{}", entry.id);
                Some(SearchResult {
                    id: launch.clone(),
                    title: name,
                    subtitle: description,
                    kind: SearchKind::Tool,
                    score,
                    launch,
                })
            })
            .collect();
        results.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
        results.truncate(limit);
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let guard = LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = dux_core::i18n::set_language("es");
        guard
    }

    #[test]
    fn busca_por_nombre_traducido_y_prioriza_sobre_descripcion() {
        let _guard = lock();
        // Claves reales del catálogo: "Isla" como nombre y un texto que menciona "isla".
        let provider = ToolNameProvider::new(vec![
            ToolEntry::new("demo.isla", "settings.island", "settings.general.hint"),
            ToolEntry::new("demo.otra", "settings.title", "settings.island.hint"),
        ]);
        let results = provider.query("isla", 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].launch, "tool:demo.isla");
        assert_eq!(results[1].launch, "tool:demo.otra");
        assert!(results[0].score > results[1].score);
        assert_eq!(results[0].kind, SearchKind::Tool);
        assert_eq!(results[0].title, "Isla");
        assert!(results[1].subtitle.contains("isla"));
    }

    #[test]
    fn busca_por_id_y_respeta_el_limite() {
        let _guard = lock();
        let provider = ToolNameProvider::new(vec![
            ToolEntry::new(
                "image.convert",
                "clave.inexistente.a",
                "clave.inexistente.b",
            ),
            ToolEntry::new("image.resize", "clave.inexistente.c", "clave.inexistente.d"),
        ]);
        let results = provider.query("convert", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].launch, "tool:image.convert");
        assert_eq!(results[0].id, "tool:image.convert");

        let results = provider.query("image", 10);
        assert_eq!(results.len(), 2);
        assert_eq!(provider.query("image", 1).len(), 1);
        assert!(provider.query("palabras", 5).is_empty());
        assert!(provider.query("image", 0).is_empty());
        assert!(provider.query("   ", 5).is_empty());
    }

    #[test]
    fn id_con_separadores_se_compara_como_palabras() {
        assert_eq!(id_as_text("image.convert"), "image convert");
        assert_eq!(id_as_text("simple"), "simple");
    }
}

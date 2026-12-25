//! Proveedor de ajustes: busca en los títulos traducidos de los ajustes registrados.

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

use crate::text::{score_match, t_or};

/// Ajuste buscable. `key` es la clave i18n del título visible y `action` la acción que
/// interpreta la aplicación (por ejemplo, abrir una sección).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingEntry {
    pub id: String,
    pub key: String,
    pub action: String,
}

impl SettingEntry {
    pub fn new(id: impl Into<String>, key: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            key: key.into(),
            action: action.into(),
        }
    }
}

/// Busca ajustes por su texto traducido y devuelve resultados con `launch = "setting:<id>"`.
#[derive(Clone, Debug, Default)]
pub struct SettingsProvider {
    entries: Vec<SettingEntry>,
}

impl SettingsProvider {
    pub fn new(entries: Vec<SettingEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[SettingEntry] {
        &self.entries
    }
}

impl SearchProvider for SettingsProvider {
    fn kind(&self) -> SearchKind {
        SearchKind::Setting
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        if limit == 0 || text.trim().is_empty() {
            return Vec::new();
        }
        let subtitle = t_or("search.setting.subtitle", "Ajuste");
        let mut results: Vec<SearchResult> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let title = dux_core::i18n::t(&entry.key);
                let score = score_match(text, &title)?;
                Some(SearchResult {
                    id: format!("setting:{}", entry.id),
                    title,
                    subtitle: subtitle.clone(),
                    kind: SearchKind::Setting,
                    score,
                    launch: format!("setting:{}", entry.id),
                })
            })
            .collect();
        results.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
        results.truncate(limit);
        results
    }
}

#[cfg(test)]
#[path = "../tests/unit/settings_tests.rs"]
mod tests;

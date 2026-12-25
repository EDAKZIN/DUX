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

    fn provider() -> SettingsProvider {
        SettingsProvider::new(vec![
            SettingEntry::new("idioma", "general.language", "open:general"),
            SettingEntry::new("hora", "general.clock_format", "open:general"),
            SettingEntry::new("tema", "general.theme", "open:appearance"),
            SettingEntry::new("ocultar", "island.hide_in_fullscreen", "open:island"),
        ])
    }

    #[test]
    fn busca_por_texto_traducido_sin_tildes() {
        let _guard = lock();
        // Claves reales de los catálogos actuales.
        let provider = SettingsProvider::new(vec![
            SettingEntry::new("hora", "menu.clock_12h", "toggle:clock"),
            SettingEntry::new("reducir", "menu.shrink_on_maximized", "toggle:shrink"),
            SettingEntry::new("ocultar", "menu.hide_in_fullscreen", "toggle:hide"),
        ]);
        let results = provider.query("formato", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].kind, SearchKind::Setting);
        assert_eq!(results[0].launch, "setting:hora");
        assert_eq!(results[0].id, "setting:hora");
        assert!(!results[0].title.is_empty());

        let results = provider.query("PANTALLA COMPLETA", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].launch, "setting:ocultar");
    }

    #[test]
    fn datos_falsos_puntuan_empieza_por_y_limitan() {
        let _guard = lock();
        let provider = provider();
        // Claves inexistentes: `t` devuelve la propia clave, sirven para probar el ranking.
        let results = provider.query("general", 10);
        assert_eq!(results.len(), 3);
        // `limit` trunca y el orden es por puntuación descendente.
        let top = provider.query("general", 2);
        assert_eq!(top.len(), 2);
        assert!(top[0].score >= top[1].score);
        assert!(provider.query("inexistente", 5).is_empty());
        assert!(provider.query("   ", 5).is_empty());
        assert!(provider.query("general", 0).is_empty());
    }
}

//! Servicio de búsqueda unificada y re-exportación de los proveedores.

use std::collections::HashMap;

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

pub use crate::apps::{AppEntry, AppsProvider, build_index};
pub use crate::files::FilesProvider;
pub use crate::settings::{SettingEntry, SettingsProvider};
pub use crate::text::{fold, score_match};
pub use crate::tools::{ToolEntry, ToolNameProvider};
pub use crate::web::WebProvider;

/// Prioridad de desempate entre tipos cuando dos resultados tienen la misma puntuación.
fn kind_rank(kind: SearchKind) -> u8 {
    match kind {
        SearchKind::Setting => 0,
        SearchKind::Tool => 1,
        SearchKind::App => 2,
        SearchKind::File => 3,
        SearchKind::Other => 4,
        SearchKind::Web => 5,
    }
}

/// Agrega los resultados de todos los proveedores registrados.
#[derive(Default)]
pub struct SearchService {
    providers: Vec<Box<dyn SearchProvider>>,
}

impl SearchService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra un proveedor; se consultan en el orden de registro.
    pub fn register(&mut self, provider: Box<dyn SearchProvider>) {
        self.providers.push(provider);
    }

    /// Proveedores registrados en orden.
    pub fn providers(&self) -> &[Box<dyn SearchProvider>] {
        &self.providers
    }

    /// Tipos de los proveedores registrados, en orden.
    pub fn kinds(&self) -> Vec<SearchKind> {
        self.providers
            .iter()
            .map(|provider| provider.kind())
            .collect()
    }

    /// Consulta todos los proveedores, deduplica por `id` (gana la puntuación mayor),
    /// ordena por `score` descendente y trunca a `limit`. Ignora consultas vacías.
    pub fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        if limit == 0 || text.trim().is_empty() {
            return Vec::new();
        }
        let mut unique: HashMap<String, SearchResult> = HashMap::new();
        for provider in &self.providers {
            for result in provider.query(text, limit) {
                let replace = match unique.get(&result.id) {
                    Some(existing) => result.score > existing.score,
                    None => true,
                };
                if replace {
                    unique.insert(result.id.clone(), result);
                }
            }
        }
        let mut results: Vec<SearchResult> = unique.into_values().collect();
        results.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| kind_rank(a.kind).cmp(&kind_rank(b.kind)))
                .then_with(|| a.id.cmp(&b.id))
        });
        results.truncate(limit);
        results
    }
}

#[cfg(test)]
#[path = "../tests/unit/search_tests.rs"]
mod tests;

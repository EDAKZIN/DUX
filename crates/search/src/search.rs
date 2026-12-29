//! Servicio de búsqueda unificada y re-exportación de los proveedores.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

pub use crate::apps::{AppEntry, AppsProvider, build_index};
pub use crate::files::FilesProvider;
use crate::index::IndexState;
pub use crate::index::IndexedProvider;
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

/// Envuelve un proveedor indexado en `Arc` para poder pedirle refrescos desde el servicio.
struct SharedIndexed<P>(Arc<P>);

impl<P: SearchProvider> SearchProvider for SharedIndexed<P> {
    fn kind(&self) -> SearchKind {
        self.0.kind()
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        self.0.query(text, limit)
    }
}

/// Agrega los resultados de todos los proveedores registrados.
#[derive(Default)]
pub struct SearchService {
    providers: Vec<Box<dyn SearchProvider>>,
    indexes: Vec<Arc<IndexState>>,
    index_refreshers: Vec<Arc<dyn Fn() -> bool + Send + Sync>>,
    index_waker: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl SearchService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra un proveedor; se consultan en el orden de registro.
    pub fn register(&mut self, provider: Box<dyn SearchProvider>) {
        self.providers.push(provider);
    }

    /// Registra un proveedor con índice en segundo plano; el servicio sigue su versión
    /// para saber si hay que repetir la consulta cuando termine de construirse.
    pub fn register_indexed<P>(&mut self, provider: P)
    where
        P: SearchProvider + IndexedProvider + 'static,
    {
        let provider = Arc::new(provider);
        let state = provider.index_state();
        let current = self
            .index_waker
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if let Some(waker) = current {
            state.set_waker(waker);
        }
        let refresher = Arc::clone(&provider);
        self.index_refreshers
            .push(Arc::new(move || refresher.refresh_index()));
        self.indexes.push(state);
        self.providers.push(Box::new(SharedIndexed(provider)));
    }

    /// Pide reconstruir en segundo plano todos los índices registrados; devuelve cuántos
    /// arrancaron una construcción nueva (los que ya estaban construyéndose no cuentan).
    pub fn refresh_indexes(&self) -> usize {
        self.index_refreshers
            .iter()
            .filter(|refresh| refresh())
            .count()
    }

    /// Instala el callback que despierta a la UI al publicarse un índice en segundo plano.
    pub fn set_index_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(waker);
        for index in &self.indexes {
            index.set_waker(Arc::clone(&waker));
        }
        *self
            .index_waker
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(waker);
    }

    /// Verdadero mientras algún proveedor esté construyendo su índice en segundo plano.
    pub fn is_indexing(&self) -> bool {
        self.indexes.iter().any(|index| index.is_indexing())
    }

    /// Suma de versiones de los índices en segundo plano; cambia cuando se publica uno.
    pub fn index_version(&self) -> u64 {
        self.indexes.iter().map(|index| index.version()).sum()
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

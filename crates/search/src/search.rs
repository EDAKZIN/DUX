//! Servicio de búsqueda unificada y re-exportación de los proveedores.

use std::collections::HashMap;

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

pub use crate::apps::{AppEntry, AppsProvider, build_index};
pub use crate::calculator::{CalculatorProvider, evaluate, format_result};
pub use crate::files::FilesProvider;
pub use crate::settings::{SettingEntry, SettingsProvider};
pub use crate::text::{fold, score_match};
pub use crate::tools::{ToolEntry, ToolNameProvider};
pub use crate::web::WebProvider;

/// Prioridad de desempate entre tipos cuando dos resultados tienen la misma puntuación.
fn kind_rank(kind: SearchKind) -> u8 {
    match kind {
        SearchKind::Calculator => 0,
        SearchKind::Setting => 1,
        SearchKind::Tool => 2,
        SearchKind::App => 3,
        SearchKind::File => 4,
        SearchKind::Other => 5,
        SearchKind::Web => 6,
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
mod tests {
    use super::*;

    struct Fake {
        kind: SearchKind,
        results: Vec<SearchResult>,
    }

    impl Fake {
        fn new(kind: SearchKind, results: Vec<SearchResult>) -> Box<Self> {
            Box::new(Self { kind, results })
        }
    }

    impl SearchProvider for Fake {
        fn kind(&self) -> SearchKind {
            self.kind
        }

        fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
            self.results
                .iter()
                .filter(|result| result.title.contains(text) || text == "*")
                .take(limit)
                .cloned()
                .collect()
        }
    }

    fn result(id: &str, title: &str, kind: SearchKind, score: f32) -> SearchResult {
        SearchResult {
            id: id.into(),
            title: title.into(),
            subtitle: String::new(),
            kind,
            score,
            launch: format!("launch:{id}"),
        }
    }

    #[test]
    fn agrega_ordena_deduplica_y_trunca() {
        let mut service = SearchService::new();
        service.register(Fake::new(
            SearchKind::App,
            vec![
                result("dup", "app dup", SearchKind::App, 0.4),
                result("a1", "app uno", SearchKind::App, 0.9),
                result("a2", "app dos", SearchKind::App, 0.5),
            ],
        ));
        service.register(Fake::new(
            SearchKind::File,
            vec![
                result("dup", "file dup", SearchKind::File, 0.8),
                result("f1", "file uno", SearchKind::File, 0.7),
                result("f2", "file tres", SearchKind::File, 0.2),
            ],
        ));
        assert_eq!(service.providers().len(), 2);
        assert_eq!(service.kinds(), vec![SearchKind::App, SearchKind::File]);

        let results = service.query("uno", 10);
        // "uno" no aparece en los títulos salvo en a1/f1; los demás no pasan el filtro del falso.
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, "a1");
        assert_eq!(results[1].id, "f1");

        let all = service.query("*", 10);
        assert_eq!(all.len(), 5);
        let ids: Vec<&str> = all.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["a1", "dup", "f1", "a2", "f2"]);
        // El duplicado conserva la puntuación mayor y el resultado del segundo proveedor.
        let dup = all.iter().find(|r| r.id == "dup").unwrap();
        assert_eq!(dup.kind, SearchKind::File);
        assert_eq!(dup.score, 0.8);
        assert_eq!(dup.title, "file dup");

        let limited = service.query("*", 3);
        assert_eq!(limited.len(), 3);
        assert_eq!(limited[2].id, "f1");
    }

    #[test]
    fn ignora_consultas_vacias_y_limite_cero() {
        let mut service = SearchService::new();
        service.register(Fake::new(
            SearchKind::Web,
            vec![result("w", "web", SearchKind::Web, 0.1)],
        ));
        assert!(service.query("", 5).is_empty());
        assert!(service.query("   \t", 5).is_empty());
        assert!(service.query("web", 0).is_empty());
        assert_eq!(service.query("web", 5).len(), 1);
    }

    #[test]
    fn empate_de_puntuacion_desempata_por_tipo() {
        let mut service = SearchService::new();
        service.register(Fake::new(
            SearchKind::Web,
            vec![result("web", "x", SearchKind::Web, 0.5)],
        ));
        service.register(Fake::new(
            SearchKind::Calculator,
            vec![result("calc", "x", SearchKind::Calculator, 0.5)],
        ));
        let results = service.query("x", 5);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].kind, SearchKind::Calculator);
        assert_eq!(results[1].kind, SearchKind::Web);
    }

    #[test]
    fn servicio_vacio_devuelve_vacio() {
        let service = SearchService::new();
        assert!(service.providers().is_empty());
        assert!(service.query("algo", 5).is_empty());
    }

    #[test]
    fn integra_proveedores_reales_de_ajustes_y_web() {
        use crate::settings::SettingEntry;
        let mut service = SearchService::new();
        service.register(Box::new(SettingsProvider::new(vec![SettingEntry::new(
            "hora",
            "menu.clock_12h",
            "toggle:clock",
        )])));
        service.register(Box::new(WebProvider::new()));
        let results = service.query("zzzsinresultados", 5);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].kind, SearchKind::Web);

        let results = service.query("formato", 5);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].kind, SearchKind::Setting);
        assert_eq!(results[0].launch, "setting:hora");
        assert_eq!(results[1].kind, SearchKind::Web);
    }
}

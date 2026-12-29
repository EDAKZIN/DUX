use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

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
        SearchKind::Setting,
        vec![result("setting", "x", SearchKind::Setting, 0.5)],
    ));
    let results = service.query("x", 5);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].kind, SearchKind::Setting);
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

/// Proveedor indexado falso que cuenta los refrescos pedidos al servicio.
struct FakeIndexed {
    refreshes: Arc<AtomicUsize>,
    index: Arc<IndexState>,
}

impl SearchProvider for FakeIndexed {
    fn kind(&self) -> SearchKind {
        SearchKind::File
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        (text == "nuevo")
            .then(|| result("f", "nuevo.txt", SearchKind::File, 0.9))
            .into_iter()
            .take(limit)
            .collect()
    }
}

impl IndexedProvider for FakeIndexed {
    fn index_state(&self) -> Arc<IndexState> {
        Arc::clone(&self.index)
    }

    fn refresh_index(&self) -> bool {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        true
    }
}

#[test]
fn refrescar_indices_avisa_a_los_proveedores_indexados() {
    let refreshes = Arc::new(AtomicUsize::new(0));
    let mut service = SearchService::new();
    service.register(Fake::new(SearchKind::App, Vec::new()));
    service.register_indexed(FakeIndexed {
        refreshes: Arc::clone(&refreshes),
        index: Arc::new(IndexState::new()),
    });
    assert_eq!(service.refresh_indexes(), 1);
    assert_eq!(service.refresh_indexes(), 1);
    assert_eq!(refreshes.load(Ordering::SeqCst), 2);
    assert_eq!(service.query("nuevo", 5).len(), 1);
}

use super::*;

struct Fijo;

impl SearchProvider for Fijo {
    fn kind(&self) -> SearchKind {
        SearchKind::Tool
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        vec![SearchResult {
            id: "tool.contar".into(),
            title: format!("Contar {text}"),
            subtitle: "Texto".into(),
            kind: self.kind(),
            score: 0.9,
            launch: "tool:contar".into(),
        }]
        .into_iter()
        .take(limit)
        .collect()
    }
}

#[test]
fn proveedor_devuelve_resultados_con_limite() {
    let provider: Box<dyn SearchProvider> = Box::new(Fijo);
    assert_eq!(provider.kind(), SearchKind::Tool);
    let results = provider.query("palabras", 5);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Contar palabras");
    assert_eq!(results[0].kind, SearchKind::Tool);
    assert_eq!(results[0].launch, "tool:contar");
    assert!(provider.query("palabras", 0).is_empty());
}

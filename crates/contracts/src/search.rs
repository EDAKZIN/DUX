//! Contrato de búsqueda unificada: la interfaz consulta proveedores y muestra resultados.

/// Origen de un resultado de búsqueda.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchKind {
    App,
    File,
    Setting,
    Tool,
    Calculator,
    Web,
    Other,
}

/// Resultado de búsqueda listo para mostrar.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchResult {
    /// Identificador único del resultado dentro de su proveedor.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: SearchKind,
    /// Puntuación de relevancia; mayor es mejor.
    pub score: f32,
    /// Acción de lanzamiento: ejecutable, ruta, URL o identificador de acción.
    pub launch: String,
}

/// Proveedor de resultados de búsqueda de un tipo. `query` no debe bloquear demasiado.
pub trait SearchProvider: Send + Sync {
    fn kind(&self) -> SearchKind;
    /// Devuelve como máximo `limit` resultados para `text`, ordenados de mayor a menor `score`.
    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult>;
}

#[cfg(test)]
mod tests {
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
}

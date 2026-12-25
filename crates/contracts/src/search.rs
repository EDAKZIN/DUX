//! Contrato de búsqueda unificada: la interfaz consulta proveedores y muestra resultados.

/// Origen de un resultado de búsqueda.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchKind {
    App,
    File,
    Setting,
    Tool,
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
#[path = "../tests/unit/search_tests.rs"]
mod tests;

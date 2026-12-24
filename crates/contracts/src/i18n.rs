//! Contrato de traducción para desacoplar la interfaz del almacén de textos.

pub trait Translator: Send + Sync {
    /// Devuelve el texto de una clave; si no existe, devuelve la propia clave.
    fn tr(&self, key: &str) -> String;
    /// Código del idioma activo, por ejemplo `es` o `en`.
    fn language(&self) -> String;
}

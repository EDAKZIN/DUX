//! Registro y motor de herramientas, con las herramientas por categoría.

pub mod calc;
pub mod context;
pub mod dev;
pub mod documents;
pub mod files;
pub mod image;
pub mod media;
pub mod misc;
pub mod network;
pub mod registry;
pub mod system;
pub mod text;

mod rng;

pub use context::{LocalContext, ProgressEvent, SimpleContext};
pub use registry::ToolRegistry;

/// Carpeta temporal aislada para pruebas, limpiada por `tempfile` al soltarla.
#[cfg(test)]
pub(crate) fn temp_dir(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("dux-{name}-"))
        .tempdir()
        .unwrap()
}

/// Nomenclatura aceptada para las claves de pista (`hint`) y placeholder de un campo: la
/// clásica `tools.<id>.field.<campo>.<sufijo>` o la de UX `tools.<id>.<sufijo>.<campo>`.
#[cfg(test)]
pub(crate) fn field_aux_key_matches(key: &str, id: &str, field: &str, suffix: &str) -> bool {
    key == format!("tools.{id}.field.{field}.{suffix}")
        || key == format!("tools.{id}.{suffix}.{field}")
}

/// Claves definidas en los catálogos de idioma (y comprobación de que es/en coinciden).
#[cfg(test)]
pub(crate) fn locale_keys() -> std::collections::BTreeSet<String> {
    fn parse(source: &str) -> std::collections::BTreeSet<String> {
        source
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, _)| key.trim().to_string())
            .filter(|key| !key.is_empty() && !key.starts_with('#'))
            .collect()
    }
    let es = parse(include_str!("../../core/locales/es.txt"));
    let en = parse(include_str!("../../core/locales/en.txt"));
    assert_eq!(
        es, en,
        "los catálogos es y en deben tener las mismas claves"
    );
    let keys = en;
    keys
}

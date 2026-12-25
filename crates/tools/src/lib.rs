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

/// Nomenclatura aceptada para las claves de pista (`hint`) y placeholder de un campo: la
/// clásica `tools.<id>.field.<campo>.<sufijo>` o la nueva de UX `tools.<id>.<sufijo>.<campo>`
/// (documentada en `I18N_NEW_UX.md`).
#[cfg(test)]
pub(crate) fn field_aux_key_matches(key: &str, id: &str, field: &str, suffix: &str) -> bool {
    key == format!("tools.{id}.field.{field}.{suffix}")
        || key == format!("tools.{id}.{suffix}.{field}")
}

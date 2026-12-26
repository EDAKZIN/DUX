//! Contratos para las herramientas declarativas del módulo Tools.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

pub use crate::result::ResultView;
use crate::task::Progress;

/// Categorías del catálogo de herramientas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Text,
    Dev,
    Calc,
    Files,
    Image,
    Audio,
    Video,
    Pdf,
    Network,
    Misc,
}

impl Category {
    /// Todas las categorías en el orden del catálogo.
    pub const ALL: &'static [Category] = &[
        Category::Text,
        Category::Dev,
        Category::Calc,
        Category::Files,
        Category::Image,
        Category::Audio,
        Category::Video,
        Category::Pdf,
        Category::Network,
        Category::Misc,
    ];

    /// Clave i18n de la etiqueta visible de la categoría.
    pub fn key(self) -> &'static str {
        match self {
            Category::Text => "tools.category.text",
            Category::Dev => "tools.category.dev",
            Category::Calc => "tools.category.calc",
            Category::Files => "tools.category.files",
            Category::Image => "tools.category.image",
            Category::Audio => "tools.category.audio",
            Category::Video => "tools.category.video",
            Category::Pdf => "tools.category.pdf",
            Category::Network => "tools.category.network",
            Category::Misc => "tools.category.misc",
        }
    }
}

/// Opción de un campo `Choice`: valor interno y clave i18n de su etiqueta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: &'static str,
    pub label_key: &'static str,
}

/// Filtro de archivos. Las extensiones no llevan punto; una lista vacía acepta todos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFilter {
    pub name_key: &'static str,
    pub extensions: &'static [&'static str],
}

/// Tipo de campo del formulario declarativo de una herramienta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Multiline,
    Number,
    Integer,
    Bool,
    Choice(&'static [Choice]),
    File(&'static [FileFilter]),
    Files(&'static [FileFilter]),
    Folder,
    SaveFile(&'static [FileFilter]),
}

/// Campo de un formulario de herramienta. Todos los textos visibles son claves i18n.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolField {
    pub key: &'static str,
    pub kind: FieldKind,
    pub label_key: &'static str,
    pub hint_key: Option<&'static str>,
    /// Valor inicial como texto (para `Bool`: `"true"`/`"false"`; para `Choice`: el `value`).
    pub default: Option<&'static str>,
    pub required: bool,
    pub placeholder_key: Option<&'static str>,
}

impl ToolField {
    pub fn new(key: &'static str, kind: FieldKind, label_key: &'static str) -> Self {
        Self {
            key,
            kind,
            label_key,
            hint_key: None,
            default: None,
            required: false,
            placeholder_key: None,
        }
    }

    pub fn hint(mut self, hint_key: &'static str) -> Self {
        self.hint_key = Some(hint_key);
        self
    }

    pub fn default_value(mut self, value: &'static str) -> Self {
        self.default = Some(value);
        self
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn placeholder(mut self, placeholder_key: &'static str) -> Self {
        self.placeholder_key = Some(placeholder_key);
        self
    }
}

/// Cómo se ejecuta una herramienta desde el panel.
///
/// - `Manual`: solo al pulsar «Ejecutar» (tareas lentas o con efectos secundarios).
/// - `Instant`: se ejecuta sola al cambiar un campo o elegir archivo, con espera corta.
/// - `Live`: resultado local inmediato que se recalcula al teclear o cambiar un campo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RunMode {
    #[default]
    Manual,
    Instant,
    Live,
}

impl RunMode {
    /// Verdadero si la herramienta se ejecuta sola (sin botón «Ejecutar»).
    pub fn is_auto(self) -> bool {
        !matches!(self, RunMode::Manual)
    }
}

/// Descripción completa de una herramienta para el catálogo y el motor de formularios.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub id: &'static str,
    pub name_key: &'static str,
    pub description_key: &'static str,
    pub categories: &'static [Category],
    pub fields: &'static [ToolField],
    /// Si es `true`, la herramienta necesita una vista propia en lugar del formulario genérico.
    pub custom_view: bool,
    /// Modo de ejecución en el panel; por defecto `Manual`.
    pub run_mode: RunMode,
}

/// Entrada de una herramienta: valores de texto indexados por la clave del campo.
/// Las claves son estáticas porque proceden de `ToolField::key`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolInput {
    values: BTreeMap<&'static str, String>,
}

impl ToolInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserta o sustituye un valor.
    pub fn set(&mut self, key: &'static str, value: impl Into<String>) {
        self.values.insert(key, value.into());
    }

    /// Igual que `set`, pero encadenable sobre un `ToolInput` nuevo.
    pub fn with(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.set(key, value);
        self
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Texto del campo, o `""` si no existe.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).unwrap_or("")
    }

    /// Verdadero si el campo vale `true`, `1`, `on`, `si`, `sí` o `yes` (sin distinguir mayúsculas).
    pub fn bool(&self, key: &str) -> bool {
        matches!(
            self.text(key).trim().to_lowercase().as_str(),
            "true" | "1" | "on" | "si" | "sí" | "yes"
        )
    }

    pub fn number(&self, key: &str) -> Result<f64, ToolError> {
        let raw = self.text(key).trim();
        if raw.is_empty() {
            return Err(ToolError::invalid(format!("el campo '{key}' está vacío")));
        }
        raw.parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| ToolError::invalid(format!("el campo '{key}' no es un número válido")))
    }

    pub fn integer(&self, key: &str) -> Result<i64, ToolError> {
        let raw = self.text(key).trim();
        if raw.is_empty() {
            return Err(ToolError::invalid(format!("el campo '{key}' está vacío")));
        }
        raw.parse::<i64>()
            .map_err(|_| ToolError::invalid(format!("el campo '{key}' no es un entero válido")))
    }

    /// Valor de un campo `Choice`, o `None` si está vacío.
    pub fn choice(&self, key: &str) -> Option<&str> {
        let value = self.text(key).trim();
        (!value.is_empty()).then_some(value)
    }

    /// Texto obligatorio: falla si está vacío o solo contiene espacios.
    pub fn required_text(&self, key: &str) -> Result<&str, ToolError> {
        let value = self.text(key).trim();
        if value.is_empty() {
            return Err(ToolError::invalid(format!(
                "el campo '{key}' es obligatorio"
            )));
        }
        Ok(value)
    }
}

/// Resultado de una herramienta: texto (respaldo), archivos generados, carpeta de
/// salida, una mezcla o una vista tipada opcional para pintar el resultado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolOutput {
    pub text: Option<String>,
    pub files: Vec<PathBuf>,
    pub folder: Option<PathBuf>,
    /// Vista propia del resultado; `None` mantiene la caja de texto de siempre.
    pub view: Option<ResultView>,
}

impl ToolOutput {
    pub fn text(text: &str) -> Self {
        Self {
            text: Some(text.to_string()),
            files: Vec::new(),
            folder: None,
            view: None,
        }
    }

    pub fn files(files: Vec<PathBuf>) -> Self {
        Self {
            text: None,
            files,
            folder: None,
            view: None,
        }
    }

    pub fn folder(folder: PathBuf) -> Self {
        Self {
            text: None,
            files: Vec::new(),
            folder: Some(folder),
            view: None,
        }
    }

    pub fn mixed(text: Option<String>, files: Vec<PathBuf>, folder: Option<PathBuf>) -> Self {
        Self {
            text,
            files,
            folder,
            view: None,
        }
    }

    /// Añade una vista tipada sin tocar el texto ni los archivos existentes.
    pub fn with_view(mut self, view: ResultView) -> Self {
        self.view = Some(view);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(str::is_empty)
            && self.files.is_empty()
            && self.folder.is_none()
            && self.view.is_none()
    }
}

/// Error de ejecución de una herramienta. La cancelación es un resultado normal, no un fallo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    Invalid(String),
    Failed(String),
    Cancelled,
}

impl ToolError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed(message.into())
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ToolError::Invalid(message) => write!(f, "entrada no válida: {message}"),
            ToolError::Failed(message) => write!(f, "{message}"),
            ToolError::Cancelled => write!(f, "operación cancelada"),
        }
    }
}

impl std::error::Error for ToolError {}

/// Contexto de ejecución de una herramienta: progreso, cancelación y carpeta de trabajo.
pub trait ToolRunContext: Progress + Send + Sync {
    fn work_dir(&self) -> &Path;

    fn progress(&self, fraction: f32, message: &str) {
        self.report(Some(fraction.clamp(0.0, 1.0)), message);
    }

    fn progress_indeterminate(&self, message: &str) {
        self.report(None, message);
    }
}

/// Herramienta ejecutable. `run` puede bloquear; el motor la mueve a un hilo de tareas si es larga.
pub trait Tool: Send + Sync {
    fn descriptor(&self) -> ToolDescriptor;
    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError>;
}

/// Almacén clave-valor por módulo (el módulo Tools puede implementarlo sobre `core::storage`).
pub trait KeyValueStore {
    fn load(&self, key: &str) -> Result<Option<String>, String>;
    fn save(&self, key: &str, value: &str) -> Result<(), String>;
    fn remove(&self, key: &str) -> Result<(), String>;
}

#[cfg(test)]
#[path = "../tests/unit/tool_tests.rs"]
mod tests;

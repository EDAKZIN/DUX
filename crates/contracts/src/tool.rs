//! Contratos para las herramientas declarativas del módulo Tools.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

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

/// Descripción completa de una herramienta para el catálogo y el motor de formularios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub id: &'static str,
    pub name_key: &'static str,
    pub description_key: &'static str,
    pub categories: &'static [Category],
    pub fields: &'static [ToolField],
    /// Si es `true`, la herramienta necesita una vista propia en lugar del formulario genérico.
    pub custom_view: bool,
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

/// Resultado de una herramienta: texto, archivos generados, carpeta de salida o una mezcla.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: Option<String>,
    pub files: Vec<PathBuf>,
    pub folder: Option<PathBuf>,
}

impl ToolOutput {
    pub fn text(text: &str) -> Self {
        Self {
            text: Some(text.to_string()),
            files: Vec::new(),
            folder: None,
        }
    }

    pub fn files(files: Vec<PathBuf>) -> Self {
        Self {
            text: None,
            files,
            folder: None,
        }
    }

    pub fn folder(folder: PathBuf) -> Self {
        Self {
            text: None,
            files: Vec::new(),
            folder: Some(folder),
        }
    }

    pub fn mixed(text: Option<String>, files: Vec<PathBuf>, folder: Option<PathBuf>) -> Self {
        Self {
            text,
            files,
            folder,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(str::is_empty)
            && self.files.is_empty()
            && self.folder.is_none()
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
mod tests {
    use super::*;

    #[test]
    fn categorias_tienen_clave_y_estan_todas_en_all() {
        assert_eq!(Category::ALL.len(), 10);
        for category in Category::ALL {
            assert!(category.key().starts_with("tools.category."));
        }
        assert_eq!(Category::Text.key(), "tools.category.text");
        assert_eq!(Category::ALL[0], Category::Text);
    }

    #[test]
    fn constructor_de_campo_y_encadenadores() {
        let field = ToolField::new("lenguaje", FieldKind::Text, "tools.foo.language");
        assert!(!field.required);
        assert!(field.default.is_none());
        assert!(field.hint_key.is_none());
        assert!(field.placeholder_key.is_none());
        let field = field
            .hint("tools.foo.language.hint")
            .default_value("es")
            .required()
            .placeholder("tools.foo.language.placeholder");
        assert!(field.required);
        assert_eq!(field.default, Some("es"));
        assert_eq!(field.hint_key, Some("tools.foo.language.hint"));
        assert_eq!(
            field.placeholder_key,
            Some("tools.foo.language.placeholder")
        );
    }

    #[test]
    fn entrada_lee_texto_y_valores_por_defecto() {
        let mut input = ToolInput::new();
        input.set("nombre", "  DUX  ");
        input.set("vacio", "   ");
        assert_eq!(input.text("nombre"), "  DUX  ");
        assert_eq!(input.text("inexistente"), "");
        assert_eq!(input.get("nombre"), Some("  DUX  "));
        assert_eq!(input.get("inexistente"), None);
        assert_eq!(input.required_text("nombre").unwrap(), "DUX");
        assert!(matches!(
            input.required_text("vacio"),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            input.required_text("inexistente"),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn entrada_interpreta_booleanos() {
        let mut input = ToolInput::new();
        input.set("si", "true");
        input.set("uno", "1");
        input.set("on", "ON");
        input.set("es_si", "Sí");
        input.set("sin_tilde", "si");
        input.set("yes", "yes");
        input.set("no", "false");
        input.set("cero", "0");
        input.set("vacio", "");
        assert!(input.bool("si"));
        assert!(input.bool("uno"));
        assert!(input.bool("on"));
        assert!(input.bool("es_si"));
        assert!(input.bool("sin_tilde"));
        assert!(input.bool("yes"));
        assert!(!input.bool("no"));
        assert!(!input.bool("cero"));
        assert!(!input.bool("vacio"));
        assert!(!input.bool("inexistente"));
    }

    #[test]
    fn entrada_valida_numeros_y_enteros() {
        let input = ToolInput::new()
            .with("numero", " 3.5 ")
            .with("entero", "-42")
            .with("negativo", "-1.25")
            .with("texto", "abc")
            .with("infinito", "inf")
            .with("decimal_entero", "3.5")
            .with("vacio", "  ");
        assert_eq!(input.number("numero").unwrap(), 3.5);
        assert_eq!(input.number("negativo").unwrap(), -1.25);
        assert_eq!(input.integer("entero").unwrap(), -42);
        assert!(matches!(input.number("texto"), Err(ToolError::Invalid(_))));
        assert!(matches!(
            input.number("infinito"),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(input.number("vacio"), Err(ToolError::Invalid(_))));
        assert!(matches!(
            input.integer("decimal_entero"),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(input.integer("texto"), Err(ToolError::Invalid(_))));
        assert!(matches!(input.integer("vacio"), Err(ToolError::Invalid(_))));
    }

    #[test]
    fn entrada_lee_choice() {
        let mut input = ToolInput::new();
        input.set("modo", "rapido");
        input.set("vacio", "  ");
        assert_eq!(input.choice("modo"), Some("rapido"));
        assert_eq!(input.choice("vacio"), None);
        assert_eq!(input.choice("inexistente"), None);
    }

    #[test]
    fn error_muestra_mensaje_legible() {
        assert_eq!(
            ToolError::invalid("falta el texto").to_string(),
            "entrada no válida: falta el texto"
        );
        assert_eq!(
            ToolError::failed("no se pudo abrir").to_string(),
            "no se pudo abrir"
        );
        assert_eq!(ToolError::Cancelled.to_string(), "operación cancelada");
        let boxed: Box<dyn std::error::Error> = Box::new(ToolError::Cancelled);
        assert_eq!(boxed.to_string(), "operación cancelada");
    }

    #[test]
    fn salida_constructores_y_vacio() {
        assert!(ToolOutput::default().is_empty());
        assert!(ToolOutput::text("").is_empty());
        let text = ToolOutput::text("hola");
        assert_eq!(text.text.as_deref(), Some("hola"));
        assert!(text.files.is_empty());
        assert!(text.folder.is_none());
        assert!(!text.is_empty());

        let files = ToolOutput::files(vec![PathBuf::from("a.png")]);
        assert_eq!(files.files, vec![PathBuf::from("a.png")]);
        assert!(!files.is_empty());

        let folder = ToolOutput::folder(PathBuf::from(r"C:\salida"));
        assert_eq!(folder.folder, Some(PathBuf::from(r"C:\salida")));
        assert!(!folder.is_empty());

        let mixed = ToolOutput::mixed(
            Some("listo".into()),
            vec![PathBuf::from("b.txt")],
            Some(PathBuf::from(r"C:\salida")),
        );
        assert_eq!(mixed.text.as_deref(), Some("listo"));
        assert_eq!(mixed.files.len(), 1);
        assert_eq!(mixed.folder, Some(PathBuf::from(r"C:\salida")));
        assert!(ToolOutput::files(Vec::new()).is_empty());
    }
}

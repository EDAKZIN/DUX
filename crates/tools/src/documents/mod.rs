//! Herramientas de PDF y documentos.

mod compare;
mod convert;
mod crop;
mod docxutil;
mod excel;
mod layout;
mod marks;
mod ooxml;
mod pages;
mod pdf_tools;
mod pdfium;
pub(crate) mod pdfutil;
mod powerpoint;
mod repair;
mod sign;

#[cfg(test)]
#[path = "../../tests/unit/documents_tests.rs"]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::{FileItemView, FilesView, ResultView, StatItem, StatsView};
use dux_contracts::tool::{Category, FileFilter, Tool, ToolError, ToolInput};
use dux_core::format::human_bytes;
use lopdf::Document;

const CATEGORIES: &[Category] = &[Category::Pdf];

/// Filtro común para archivos PDF.
pub(crate) const FILTER_PDF: &[FileFilter] = &[FileFilter {
    name_key: "tools.pdf.filter.pdf",
    extensions: &["pdf"],
}];

/// Filtro para documentos Word modernos.
pub(crate) const FILTER_DOCX: &[FileFilter] = &[FileFilter {
    name_key: "tools.pdf.filter.docx",
    extensions: &["docx"],
}];

/// Filtro para archivos de texto plano.
pub(crate) const FILTER_TXT: &[FileFilter] = &[FileFilter {
    name_key: "tools.pdf.filter.txt",
    extensions: &["txt"],
}];

/// Filtro para documentos Markdown.
pub(crate) const FILTER_MD: &[FileFilter] = &[FileFilter {
    name_key: "tools.pdf.filter.md",
    extensions: &["md", "markdown"],
}];

/// Filtro para libros de Excel.
pub(crate) const FILTER_XLSX: &[FileFilter] = &[FileFilter {
    name_key: "tools.pdf.filter.xlsx",
    extensions: &["xlsx"],
}];

/// Filtro para presentaciones de PowerPoint.
pub(crate) const FILTER_PPTX: &[FileFilter] = &[FileFilter {
    name_key: "tools.pdf.filter.pptx",
    extensions: &["pptx"],
}];

/// Descriptor común de PDF y documentos. Por defecto `Manual`; las herramientas de solo
/// lectura indican su modo como tercer argumento.
macro_rules! descriptor {
    ($id:literal, $fields:expr) => {{
        static FIELDS: std::sync::OnceLock<Vec<dux_contracts::tool::ToolField>> =
            std::sync::OnceLock::new();
        dux_contracts::tool::ToolDescriptor {
            id: $id,
            name_key: concat!("tools.", $id, ".title"),
            description_key: concat!("tools.", $id, ".description"),
            categories: crate::documents::CATEGORIES,
            fields: FIELDS.get_or_init($fields),
            custom_view: false,
            run_mode: dux_contracts::tool::RunMode::Manual,
        }
    }};
    ($id:literal, $fields:expr, $mode:expr) => {{
        static FIELDS: std::sync::OnceLock<Vec<dux_contracts::tool::ToolField>> =
            std::sync::OnceLock::new();
        dux_contracts::tool::ToolDescriptor {
            id: $id,
            name_key: concat!("tools.", $id, ".title"),
            description_key: concat!("tools.", $id, ".description"),
            categories: crate::documents::CATEGORIES,
            fields: FIELDS.get_or_init($fields),
            custom_view: false,
            run_mode: $mode,
        }
    }};
}

pub(crate) use descriptor;

/// Herramientas de la tanda 4 (PDF y documentos).
pub fn tools() -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = Vec::new();
    tools.extend(pages::tools());
    tools.extend(marks::tools());
    tools.extend(pdf_tools::tools());
    tools.extend(convert::tools());
    tools.extend(sign::tools());
    tools.extend(crop::tools());
    tools.extend(repair::tools());
    tools.extend(compare::tools());
    tools.extend(excel::tools());
    tools.extend(powerpoint::tools());
    tools
}

/// Ruta de un campo obligatorio con mensaje propio si está vacío.
pub(crate) fn required_path(
    input: &ToolInput,
    key: &str,
    empty_message: &str,
) -> Result<PathBuf, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Err(ToolError::invalid(empty_message));
    }
    Ok(PathBuf::from(raw))
}

/// Lee los bytes de un archivo de entrada validando que exista y sea un archivo.
pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, ToolError> {
    let metadata = fs::metadata(path).map_err(|error| {
        ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
    })?;
    if !metadata.is_file() {
        return Err(ToolError::invalid(format!(
            "'{}' no es un archivo",
            path.display()
        )));
    }
    fs::read(path).map_err(|error| {
        ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
    })
}

/// Escribe bytes en la ruta indicada creando las carpetas necesarias.
pub(crate) fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), ToolError> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| {
            ToolError::failed(format!(
                "no se pudo crear la carpeta '{}': {error}",
                parent.display()
            ))
        })?;
    }
    fs::write(path, bytes).map_err(|error| {
        ToolError::failed(format!("no se pudo escribir '{}': {error}", path.display()))
    })
}

/// Comprueba si dos rutas existentes apuntan al mismo archivo.
pub(crate) fn same_existing_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Resuelve la ruta de salida de una herramienta de un solo archivo.
///
/// - Si se indica `raw_output`, se usa tal cual (se añade la extensión si falta).
/// - Si está vacío, se escribe junto a la entrada como `<nombre>.<ext>`; si eso
///   coincide con la entrada, se usa `<nombre><suffix>.<ext>`.
pub(crate) fn resolve_output(
    input: &Path,
    raw_output: &str,
    ext: &str,
    suffix: &str,
) -> Result<PathBuf, ToolError> {
    let raw = raw_output.trim();
    if !raw.is_empty() {
        let mut path = PathBuf::from(raw);
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        if same_existing_file(input, &path) {
            return Err(ToolError::invalid(
                "la salida no puede ser el archivo de entrada",
            ));
        }
        return Ok(path);
    }
    let parent = input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| ToolError::invalid("el nombre del archivo de entrada no es válido"))?;
    let direct = parent.join(format!("{stem}.{ext}"));
    if same_existing_file(input, &direct) {
        Ok(parent.join(format!("{stem}{suffix}.{ext}")))
    } else {
        Ok(direct)
    }
}

/// Resuelve una carpeta de salida: la indicada o `<carpeta entrada>/<nombre><suffix>`.
pub(crate) fn resolve_output_folder(input: &Path, raw_folder: &str, suffix: &str) -> PathBuf {
    let raw = raw_folder.trim();
    if !raw.is_empty() {
        return PathBuf::from(raw);
    }
    let parent = input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "documento".to_string());
    parent.join(format!("{stem}{suffix}"))
}

/// Crea la carpeta de salida si no existe.
pub(crate) fn create_output_folder(folder: &Path) -> Result<(), ToolError> {
    fs::create_dir_all(folder).map_err(|error| {
        ToolError::failed(format!(
            "no se pudo crear la carpeta '{}': {error}",
            folder.display()
        ))
    })
}

/// Lista de archivos de un campo `Files` (uno por línea, sin líneas vacías).
pub(crate) fn file_list(input: &ToolInput, key: &str) -> Vec<PathBuf> {
    input
        .text(key)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Carga un PDF de disco con un error legible si no es válido.
pub(crate) fn load_pdf(path: &Path) -> Result<Document, ToolError> {
    read_bytes(path)?;
    Document::load(path).map_err(|error| {
        ToolError::invalid(format!("'{}' no es un PDF válido: {error}", path.display()))
    })
}

/// Rechaza PDF cifrados en herramientas que no manejan contraseña.
pub(crate) fn ensure_unencrypted(doc: &Document, path: &Path) -> Result<(), ToolError> {
    if doc.is_encrypted() {
        return Err(ToolError::failed(format!(
            "'{}' está protegido con contraseña; esta herramienta no admite PDF cifrados",
            path.display()
        )));
    }
    Ok(())
}

/// Guarda un documento en disco y devuelve el tamaño escrito.
pub(crate) fn save_document(doc: &mut Document, path: &Path) -> Result<usize, ToolError> {
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)
        .map_err(|error| ToolError::failed(format!("no se pudo preparar el PDF: {error}")))?;
    write_bytes(path, &bytes)?;
    Ok(bytes.len())
}

/// Comprueba que una página (1-based) existe en el documento.
pub(crate) fn require_total(doc: &Document, path: &Path) -> Result<u32, ToolError> {
    let total = doc.get_pages().len() as u32;
    if total == 0 {
        return Err(ToolError::invalid(format!(
            "'{}' no tiene páginas",
            path.display()
        )));
    }
    Ok(total)
}

/// Tipo legible de un archivo según su extensión.
pub(crate) fn file_kind(path: &Path) -> String {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("pdf") => "PDF".to_string(),
        Some("docx") => "DOCX".to_string(),
        Some("txt") => "TXT".to_string(),
        Some("png") => "PNG".to_string(),
        Some("jpg" | "jpeg") => "JPG".to_string(),
        Some(other) => other.to_ascii_uppercase(),
        None => String::new(),
    }
}

/// Elemento de la lista de archivos: nombre y detalle «tamaño · tipo».
pub(crate) fn file_item(path: &Path) -> FileItemView {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let kind = file_kind(path);
    let detail = if kind.is_empty() {
        human_bytes(size)
    } else {
        format!("{} · {kind}", human_bytes(size))
    };
    FileItemView {
        name,
        detail,
        glyph: None,
    }
}

/// Vista de archivos generados; la carpeta se omite porque el panel usa `output.folder`.
pub(crate) fn files_view(files: &[PathBuf]) -> ResultView {
    ResultView::Files(FilesView {
        items: files.iter().map(|path| file_item(path)).collect(),
        folder: None,
    })
}

/// Vista de estadísticas con un héroe y sus items secundarios.
pub(crate) fn stats_view(hero: StatItem, items: Vec<StatItem>) -> ResultView {
    let mut all = Vec::with_capacity(items.len() + 1);
    all.push(hero);
    all.extend(items);
    ResultView::Stats(StatsView { items: all })
}

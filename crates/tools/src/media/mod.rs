//! Herramientas de audio y vídeo (tanda 3) con los sidecars propios ffmpeg y ffprobe.
//!
//! Prefijo de ids: `video.*` (categoría `Category::Video`) y `audio.*`
//! (categoría `Category::Audio`). Las claves i18n cuelgan de `tools.<id>.*`.
//!
//! Decisiones de herramientas solapadas:
//! - `video.resize` cambia a un ancho/alto exactos (proporción opcional);
//!   `video.scale` escala por porcentaje sobre el tamaño original.
//! - `audio.channels` cambia el número de canales (mono/estéreo);
//!   `audio.convert_channels` enruta o extrae canales (izquierdo, derecho o intercambio).

pub mod audio;
pub mod codec;
pub mod ffmpeg;
pub mod video;

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::tool::{Category, FileFilter, Tool, ToolError, ToolInput};

use codec::Container;
use ffmpeg::parse_time;

/// Categoría de las herramientas de vídeo.
pub(crate) const VIDEO_CATEGORIES: &[Category] = &[Category::Video];
/// Categoría de las herramientas de audio.
pub(crate) const AUDIO_CATEGORIES: &[Category] = &[Category::Audio];

/// Filtro de archivos de vídeo de entrada/salida.
pub(crate) const FILTER_VIDEO: &[FileFilter] = &[FileFilter {
    name_key: "tools.media.filter.video",
    extensions: &["mp4", "mkv", "webm", "mov", "avi", "m4v"],
}];

/// Filtro de archivos GIF.
pub(crate) const FILTER_GIF: &[FileFilter] = &[FileFilter {
    name_key: "tools.media.filter.gif",
    extensions: &["gif"],
}];

/// Filtro de archivos de audio de entrada.
pub(crate) const FILTER_AUDIO: &[FileFilter] = &[FileFilter {
    name_key: "tools.media.filter.audio",
    extensions: &[
        "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aif", "aiff",
    ],
}];

/// Filtro de archivos de audio de salida.
pub(crate) const FILTER_AUDIO_OUT: &[FileFilter] = &[FileFilter {
    name_key: "tools.media.filter.audio_out",
    extensions: &["mp3", "wav", "flac", "aac", "m4a", "ogg"],
}];

/// Herramientas de la tanda 3: 16 de vídeo y 9 de audio.
pub fn tools() -> Vec<Box<dyn Tool>> {
    let mut tools = video::tools();
    tools.extend(audio::tools());
    tools
}

/// Descriptor común con categoría fija y campos inicializados una sola vez.
macro_rules! descriptor {
    ($id:literal, $categories:expr, $fields:expr) => {{
        static FIELDS: std::sync::OnceLock<Vec<dux_contracts::tool::ToolField>> =
            std::sync::OnceLock::new();
        dux_contracts::tool::ToolDescriptor {
            id: $id,
            name_key: concat!("tools.", $id, ".title"),
            description_key: concat!("tools.", $id, ".description"),
            categories: $categories,
            fields: FIELDS.get_or_init($fields),
            custom_view: false,
        }
    }};
}

pub(crate) use descriptor;

/// Ruta de un campo de texto obligatorio con mensaje propio si está vacío.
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

/// Texto de una ruta para pasarla a ffmpeg.
pub(crate) fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Comprueba que la ruta existe y es un archivo.
pub(crate) fn validate_input_file(path: &Path) -> Result<(), ToolError> {
    let metadata = fs::metadata(path).map_err(|error| {
        ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
    })?;
    if !metadata.is_file() {
        return Err(ToolError::invalid(format!(
            "'{}' no es un archivo",
            path.display()
        )));
    }
    Ok(())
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
/// - Con `raw_output` se usa tal cual (se añade `ext` si no tiene extensión).
/// - Vacío: `<carpeta>/<nombre>.<ext>`; si coincide con la entrada se añade `suffix`.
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
    let stem = stem_of(input)?;
    let direct = parent.join(format!("{stem}.{ext}"));
    if same_existing_file(input, &direct) {
        Ok(parent.join(format!("{stem}{suffix}.{ext}")))
    } else {
        Ok(direct)
    }
}

/// Nombre del archivo sin extensión.
pub(crate) fn stem_of(path: &Path) -> Result<String, ToolError> {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| ToolError::invalid("el nombre del archivo no es válido"))
}

/// Contenedor de vídeo de salida a partir de la ruta (o el de la entrada).
pub(crate) fn resolve_video_container(
    input: &Path,
    raw_output: &str,
) -> Result<Container, ToolError> {
    let raw = raw_output.trim();
    if !raw.is_empty()
        && let Some(ext) = Path::new(raw).extension().and_then(|ext| ext.to_str())
    {
        return Container::parse(ext).ok_or_else(|| {
            ToolError::invalid(format!(
                "formato de salida no admitido: .{ext} (usa mp4, mkv, webm, mov o avi)"
            ))
        });
    }
    Ok(Container::from_path(input).unwrap_or(Container::Mp4))
}

/// Carpeta de salida indicada o, si está vacía, `<carpeta>/<nombre><suffix>`.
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
        .unwrap_or_else(|| "salida".to_string());
    parent.join(format!("{stem}{suffix}"))
}

/// Booleano con valor por defecto cuando el campo está vacío.
pub(crate) fn bool_default(input: &ToolInput, key: &str, default: bool) -> bool {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        default
    } else {
        input.bool(key)
    }
}

/// Número opcional con valor por defecto y rango validado.
pub(crate) fn optional_number(
    input: &ToolInput,
    key: &str,
    default: f64,
    min: f64,
    max: f64,
    message: &str,
) -> Result<f64, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(default);
    }
    let value = input.number(key)?;
    if !(min..=max).contains(&value) {
        return Err(ToolError::invalid(message));
    }
    Ok(value)
}

/// Entero opcional con valor por defecto y rango validado.
pub(crate) fn optional_integer(
    input: &ToolInput,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
    message: &str,
) -> Result<i64, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(default);
    }
    let value = input.integer(key)?;
    if !(min..=max).contains(&value) {
        return Err(ToolError::invalid(message));
    }
    Ok(value)
}

/// Lee las líneas no vacías de un campo multilínea como rutas existentes.
pub(crate) fn collect_input_files(
    input: &ToolInput,
    key: &str,
    empty_message: &str,
) -> Result<Vec<PathBuf>, ToolError> {
    let files: Vec<PathBuf> = input
        .text(key)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();
    if files.is_empty() {
        return Err(ToolError::invalid(empty_message));
    }
    for path in &files {
        validate_input_file(path)?;
    }
    Ok(files)
}

/// Resuelve el rango `[inicio, fin)` de un recorte validándolo contra la duración.
pub(crate) fn parse_range(
    input: &ToolInput,
    duration: f64,
    require_any: bool,
) -> Result<(f64, f64), ToolError> {
    let start_raw = input.text("start");
    let end_raw = input.text("end");
    if require_any && start_raw.trim().is_empty() && end_raw.trim().is_empty() {
        return Err(ToolError::invalid("indica el inicio o el fin del recorte"));
    }
    let start = if start_raw.trim().is_empty() {
        0.0
    } else {
        parse_time(start_raw)?
    };
    let raw_end = if end_raw.trim().is_empty() {
        duration
    } else {
        parse_time(end_raw)?
    };
    let end = if raw_end > duration {
        if raw_end - duration <= 0.05 {
            duration
        } else {
            return Err(ToolError::invalid(format!(
                "el fin ({raw_end:.3} s) supera la duración del archivo ({duration:.3} s)"
            )));
        }
    } else {
        raw_end
    };
    if start >= duration - 0.0005 {
        return Err(ToolError::invalid(format!(
            "el inicio ({start:.3} s) debe ser menor que la duración del archivo ({duration:.3} s)"
        )));
    }
    if start >= end {
        return Err(ToolError::invalid("el inicio debe ser menor que el fin"));
    }
    Ok((start, end))
}

#[cfg(test)]
#[path = "../../tests/unit/media_tests.rs"]
mod tests;

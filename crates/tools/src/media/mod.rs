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

use dux_contracts::result::{FileItemView, FilesView, ResultView};
use dux_contracts::tool::{Category, FileFilter, Tool, ToolError, ToolInput};
use dux_core::format::human_bytes;
use dux_core::i18n::t;

use codec::Container;
use ffmpeg::{compact_number, format_time, parse_time};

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

/// Descriptor común con categoría fija y campos inicializados una sola vez. Por defecto
/// es `Manual`; las herramientas de solo lectura indican su modo como cuarto argumento.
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
            run_mode: dux_contracts::tool::RunMode::Manual,
        }
    }};
    ($id:literal, $categories:expr, $fields:expr, $mode:expr) => {{
        static FIELDS: std::sync::OnceLock<Vec<dux_contracts::tool::ToolField>> =
            std::sync::OnceLock::new();
        dux_contracts::tool::ToolDescriptor {
            id: $id,
            name_key: concat!("tools.", $id, ".title"),
            description_key: concat!("tools.", $id, ".description"),
            categories: $categories,
            fields: FIELDS.get_or_init($fields),
            custom_view: false,
            run_mode: $mode,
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

/// Nombre visible de un archivo (sin la carpeta que lo contiene).
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Etiqueta del formato a partir de la extensión, en mayúsculas ("MP4", "MP3").
pub(crate) fn format_label(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_uppercase)
        .unwrap_or_default()
}

/// Duración breve para el detalle de un archivo: segundos con un decimal si dura
/// menos de un minuto ("12.3 s"); a partir de ahí, `HH:MM:SS.mmm`.
pub(crate) fn short_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return format_time(0.0);
    }
    if seconds >= 60.0 {
        format_time(seconds)
    } else {
        format!("{} s", compact_number((seconds * 10.0).round() / 10.0))
    }
}

/// Detalle de un archivo generado: extra opcional, duración, tamaño legible y formato.
/// Ejemplo: `"Parte 1 · 0.8 s · 4.2 kB · MP4"`.
pub(crate) fn file_detail(path: &Path, duration: Option<f64>, extra: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(extra) = extra.filter(|text| !text.is_empty()) {
        parts.push(extra.to_string());
    }
    if let Some(duration) = duration {
        parts.push(short_duration(duration));
    }
    if let Ok(metadata) = fs::metadata(path)
        && metadata.is_file()
    {
        parts.push(human_bytes(metadata.len()));
    }
    let format = format_label(path);
    if !format.is_empty() {
        parts.push(format);
    }
    parts.join(" · ")
}

/// Etiqueta de una parte generada: "Parte 1" / "Part 1".
pub(crate) fn part_label(number: usize) -> String {
    let template = t("tools.media.view.part");
    if template.contains("{n}") {
        template.replace("{n}", &number.to_string())
    } else {
        // Clave aún sin traducir: se conserva al menos el número de la parte.
        format!("{template} {number}")
    }
}

/// Etiqueta de resolución: "80x60".
pub(crate) fn resolution_label(width: u32, height: u32) -> String {
    format!("{width}x{height}")
}

/// Etiqueta de canales reutilizando el rótulo del sondeo: "Canales: 2".
pub(crate) fn channels_label(channels: u32) -> String {
    format!("{}: {channels}", t("tools.video.probe.out.channels"))
}

/// Etiqueta del volumen aplicado: "50 %" o "-6 dB".
pub(crate) fn volume_label(amount: f64, unit: &str) -> String {
    if unit == "db" {
        format!("{} dB", compact_number(amount))
    } else {
        format!("{} %", compact_number(amount))
    }
}

/// Etiqueta del factor de velocidad: "2x".
pub(crate) fn speed_label(speed: f64) -> String {
    format!("{}x", compact_number(speed))
}

/// Vista de lista de archivos generados; los enlaces salen de `ToolOutput::files`.
pub(crate) fn files_view(files: &[PathBuf], details: Vec<String>) -> ResultView {
    let items = files
        .iter()
        .enumerate()
        .map(|(index, path)| FileItemView {
            name: file_name(path),
            detail: details.get(index).cloned().unwrap_or_default(),
            glyph: None,
        })
        .collect();
    ResultView::Files(FilesView {
        items,
        folder: None,
    })
}

/// Vista de un único archivo generado con su línea de detalle.
pub(crate) fn single_file_view(path: &Path, detail: String) -> ResultView {
    ResultView::Files(FilesView {
        items: vec![FileItemView {
            name: file_name(path),
            detail,
            glyph: None,
        }],
        folder: None,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/media_tests.rs"]
mod tests;

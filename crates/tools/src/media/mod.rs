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
mod tests {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use dux_contracts::task::CancelToken;
    use dux_contracts::tool::{Category, FieldKind, Tool, ToolError, ToolInput, ToolOutput};
    use dux_core::process::{self, CommandSpec};
    use dux_core::sidecars;

    use super::ffmpeg::probe;
    use super::*;
    use crate::SimpleContext;

    // -----------------------------------------------------------------------
    // Catálogo e i18n
    // -----------------------------------------------------------------------

    const RUNTIME_KEYS: &[&str] = &[
        "tools.video.convert.progress",
        "tools.video.trim.progress",
        "tools.video.split.progress",
        "tools.video.split.out.parts",
        "tools.video.concat.progress",
        "tools.video.extract_audio.progress",
        "tools.video.resize.progress",
        "tools.video.rotate.progress",
        "tools.video.flip.progress",
        "tools.video.gif_to_video.progress",
        "tools.video.to_gif.progress",
        "tools.video.to_gif.progress.palette",
        "tools.video.make_gif.progress",
        "tools.video.scale.progress",
        "tools.video.remove_audio.progress",
        "tools.video.add_audio.progress",
        "tools.video.speed.progress",
        "tools.video.probe.out.file",
        "tools.video.probe.out.container",
        "tools.video.probe.out.unknown",
        "tools.video.probe.out.duration",
        "tools.video.probe.out.resolution",
        "tools.video.probe.out.fps",
        "tools.video.probe.out.video_codec",
        "tools.video.probe.out.audio_codec",
        "tools.video.probe.out.no_video",
        "tools.video.probe.out.no_audio",
        "tools.video.probe.out.channels",
        "tools.video.probe.out.sample_rate",
        "tools.video.probe.out.bitrate",
        "tools.audio.convert.progress",
        "tools.audio.trim.progress",
        "tools.audio.concat.progress",
        "tools.audio.split.progress",
        "tools.audio.split.out.parts",
        "tools.audio.channels.progress",
        "tools.audio.volume.progress",
        "tools.audio.normalize.progress",
        "tools.audio.normalize.progress.analyze",
        "tools.audio.speed.progress",
        "tools.audio.convert_channels.progress",
    ];

    fn md_keys() -> BTreeSet<String> {
        include_str!("../../I18N_NEW_MEDIA.md")
            .lines()
            .chain(include_str!("../../I18N_NEW_UX.md").lines())
            .filter_map(|line| line.split_once('='))
            .map(|(key, _)| key.trim().to_string())
            .filter(|key| !key.is_empty() && !key.starts_with('#'))
            .collect()
    }

    #[test]
    fn catalogo_de_media_respeta_la_nomenclatura() {
        let tools = tools();
        assert_eq!(tools.len(), 25, "herramientas de audio y vídeo registradas");
        let mut ids = BTreeSet::new();
        let mut video_count = 0;
        let mut audio_count = 0;
        for tool in &tools {
            let descriptor = tool.descriptor();
            assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
            assert!(!descriptor.custom_view);
            assert!(
                !descriptor.fields.is_empty(),
                "{} sin campos",
                descriptor.id
            );
            assert_eq!(
                descriptor.name_key,
                format!("tools.{}.title", descriptor.id)
            );
            assert_eq!(
                descriptor.description_key,
                format!("tools.{}.description", descriptor.id)
            );
            if descriptor.id.starts_with("video.") {
                video_count += 1;
                assert_eq!(descriptor.categories, &[Category::Video]);
            } else {
                assert!(
                    descriptor.id.starts_with("audio."),
                    "prefijo inesperado: {}",
                    descriptor.id
                );
                audio_count += 1;
                assert_eq!(descriptor.categories, &[Category::Audio]);
            }
            let mut field_keys = BTreeSet::new();
            for field in descriptor.fields {
                assert!(
                    field_keys.insert(field.key),
                    "campo repetido en {}",
                    descriptor.id
                );
                assert_eq!(
                    field.label_key,
                    format!("tools.{}.field.{}", descriptor.id, field.key)
                );
                if let Some(hint) = field.hint_key {
                    assert!(
                        crate::field_aux_key_matches(hint, descriptor.id, field.key, "hint"),
                        "hint fuera de nomenclatura en {}: {hint}",
                        descriptor.id
                    );
                }
                if let Some(placeholder) = field.placeholder_key {
                    assert!(
                        crate::field_aux_key_matches(
                            placeholder,
                            descriptor.id,
                            field.key,
                            "placeholder"
                        ),
                        "placeholder fuera de nomenclatura en {}: {placeholder}",
                        descriptor.id
                    );
                }
                if let FieldKind::Choice(choices) = field.kind {
                    assert!(!choices.is_empty(), "choice vacío en {}", descriptor.id);
                    for choice in choices {
                        assert_eq!(
                            choice.label_key,
                            format!("tools.{}.opt.{}", descriptor.id, choice.value),
                            "opción de {}",
                            descriptor.id
                        );
                    }
                    if let Some(default) = field.default {
                        assert!(
                            choices.iter().any(|choice| choice.value == default),
                            "valor por defecto inválido en {}.{}",
                            descriptor.id,
                            field.key
                        );
                    }
                }
                if let FieldKind::Bool = field.kind
                    && let Some(default) = field.default
                {
                    assert!(matches!(default, "true" | "false"));
                }
            }
        }
        assert_eq!(video_count, 16);
        assert_eq!(audio_count, 9);
        for id in [
            "video.convert",
            "video.trim",
            "video.split",
            "video.concat",
            "video.extract_audio",
            "video.resize",
            "video.rotate",
            "video.flip",
            "video.gif_to_video",
            "video.to_gif",
            "video.make_gif",
            "video.scale",
            "video.remove_audio",
            "video.add_audio",
            "video.speed",
            "video.probe",
            "audio.convert",
            "audio.trim",
            "audio.concat",
            "audio.split",
            "audio.channels",
            "audio.volume",
            "audio.normalize",
            "audio.speed",
            "audio.convert_channels",
        ] {
            assert!(ids.contains(id), "falta la herramienta {id}");
        }
    }

    #[test]
    fn claves_i18n_de_media_estan_documentadas() {
        let documented = md_keys();
        let mut required = BTreeSet::new();
        for filter in [FILTER_VIDEO, FILTER_GIF, FILTER_AUDIO, FILTER_AUDIO_OUT] {
            for item in filter {
                required.insert(item.name_key.to_string());
            }
        }
        for tool in tools() {
            let descriptor = tool.descriptor();
            required.insert(descriptor.name_key.to_string());
            required.insert(descriptor.description_key.to_string());
            for field in descriptor.fields {
                required.insert(field.label_key.to_string());
                if let Some(hint) = field.hint_key {
                    required.insert(hint.to_string());
                }
                if let Some(placeholder) = field.placeholder_key {
                    required.insert(placeholder.to_string());
                }
                if let FieldKind::Choice(choices) = field.kind {
                    for choice in choices {
                        required.insert(choice.label_key.to_string());
                    }
                }
            }
        }
        required.extend(RUNTIME_KEYS.iter().map(|key| (*key).to_string()));
        let missing: Vec<&String> = required.difference(&documented).collect();
        assert!(missing.is_empty(), "claves sin documentar: {missing:?}");
        for line in include_str!("../../I18N_NEW_MEDIA.md")
            .lines()
            .chain(include_str!("../../I18N_NEW_UX.md").lines())
        {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim().starts_with('#') || key.trim().is_empty() {
                continue;
            }
            let (spanish, english) = value
                .split_once(" | ")
                .unwrap_or_else(|| panic!("clave sin traducción en inglés: {}", key.trim()));
            assert!(
                !spanish.trim().is_empty() && !english.trim().is_empty(),
                "traducción vacía en {}",
                key.trim()
            );
        }
    }

    // -----------------------------------------------------------------------
    // Utilidades de pruebas funcionales (ffmpeg/ffprobe de vendor/bin)
    // -----------------------------------------------------------------------

    fn media_available() -> bool {
        sidecars::resolve("ffmpeg").is_some() && sidecars::resolve("ffprobe").is_some()
    }

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(1);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("dux-media-test-{}-{id}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn join(&self, name: impl AsRef<Path>) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn fixture(args: &[&str], output: &Path) {
        let ffmpeg = sidecars::resolve("ffmpeg").expect("ffmpeg de vendor/bin");
        let spec = CommandSpec::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args.iter().map(|arg| (*arg).to_string()))
            .arg(output.to_string_lossy().into_owned());
        let out = process::run(&spec, &CancelToken::new(), &mut |_, _| {}).unwrap();
        assert!(out.success, "fixture {}: {}", output.display(), out.stderr);
    }

    struct Fixtures {
        clip: PathBuf,
        clip_short: PathBuf,
        clip_silent: PathBuf,
        clip_big: PathBuf,
        tone_mp3: PathBuf,
        tone_wav: PathBuf,
        tone_stereo_wav: PathBuf,
        img_a: PathBuf,
        img_b: PathBuf,
    }

    fn fixtures() -> &'static Fixtures {
        static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
        FIXTURES.get_or_init(|| {
            let dir =
                std::env::temp_dir().join(format!("dux-media-fixtures-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let clip = dir.join("clip.mp4");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=160x120:rate=10:duration=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=44100:duration=2",
                    "-c:v",
                    "libopenh264",
                    "-b:v",
                    "200k",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "96k",
                    "-shortest",
                ],
                &clip,
            );
            let clip_short = dir.join("corto.mp4");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=160x120:rate=10:duration=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=660:sample_rate=44100:duration=1",
                    "-c:v",
                    "libopenh264",
                    "-b:v",
                    "200k",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "96k",
                    "-shortest",
                ],
                &clip_short,
            );
            let clip_silent = dir.join("mudo.mp4");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=160x120:rate=10:duration=2",
                    "-c:v",
                    "libopenh264",
                    "-b:v",
                    "200k",
                    "-pix_fmt",
                    "yuv420p",
                ],
                &clip_silent,
            );
            let clip_big = dir.join("grande.mp4");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=320x240:rate=10:duration=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=550:sample_rate=44100:duration=1",
                    "-c:v",
                    "libopenh264",
                    "-b:v",
                    "300k",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "96k",
                    "-shortest",
                ],
                &clip_big,
            );
            let tone_mp3 = dir.join("tono.mp3");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=44100:duration=2",
                    "-c:a",
                    "libmp3lame",
                    "-b:a",
                    "128k",
                ],
                &tone_mp3,
            );
            let tone_wav = dir.join("tono.wav");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=44100:duration=2",
                    "-ac",
                    "1",
                    "-c:a",
                    "pcm_s16le",
                ],
                &tone_wav,
            );
            let tone_stereo_wav = dir.join("tono_estereo.wav");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=44100:duration=2",
                    "-ac",
                    "2",
                    "-c:a",
                    "pcm_s16le",
                ],
                &tone_stereo_wav,
            );
            let img_a = dir.join("rojo.png");
            fixture(
                &["-f", "lavfi", "-i", "color=c=red:s=64x48", "-frames:v", "1"],
                &img_a,
            );
            let img_b = dir.join("azul.png");
            fixture(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=64x48",
                    "-frames:v",
                    "1",
                ],
                &img_b,
            );
            Fixtures {
                clip,
                clip_short,
                clip_silent,
                clip_big,
                tone_mp3,
                tone_wav,
                tone_stereo_wav,
                img_a,
                img_b,
            }
        })
    }

    fn find_tool(id: &str) -> Box<dyn Tool> {
        tools()
            .into_iter()
            .find(|tool| tool.descriptor().id == id)
            .unwrap_or_else(|| panic!("herramienta no encontrada: {id}"))
    }

    fn run(id: &str, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        find_tool(id).run(&input, &ctx)
    }

    fn path_arg(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn duration_of(path: &Path) -> f64 {
        probe(path).unwrap().duration.expect("duración")
    }

    fn assert_duration(path: &Path, expected: f64, tolerance: f64) {
        let actual = duration_of(path);
        assert!(
            (actual - expected).abs() <= tolerance,
            "{}: duración {actual:.3} s, esperada {expected:.3} ± {tolerance:.3} s",
            path.display()
        );
    }

    // -----------------------------------------------------------------------
    // Vídeo
    // -----------------------------------------------------------------------

    #[test]
    fn video_convert_genera_contenedores_y_codecs() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vconvert");
        let local = dir.join("clip.mp4");
        fs::copy(&fx.clip, &local).unwrap();

        // Copia sin recodificar a MKV con nombre por defecto junto al original.
        let out = run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&local))
                .with("format", "mkv")
                .with("video_codec", "copy")
                .with("audio_codec", "copy"),
        )
        .unwrap();
        let mkv = dir.join("clip.mkv");
        assert_eq!(out.files, vec![mkv.clone()]);
        let info = probe(&mkv).unwrap();
        assert_eq!(info.video.unwrap().codec, "h264");
        assert_eq!(info.audio.unwrap().codec, "aac");
        assert_duration(&mkv, 2.0, 0.2);

        // WebM con códecs automáticos: VP9 + Opus.
        let webm = dir.join("salida.webm");
        let out = run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "webm")
                .with("output", path_arg(&webm)),
        )
        .unwrap();
        assert_eq!(out.files, vec![webm.clone()]);
        let info = probe(&webm).unwrap();
        assert_eq!(info.video.unwrap().codec, "vp9");
        assert_eq!(info.audio.unwrap().codec, "opus");

        // AVI con códecs automáticos: MPEG-4 + MP3.
        let avi = dir.join("salida.avi");
        run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "avi")
                .with("output", path_arg(&avi)),
        )
        .unwrap();
        let info = probe(&avi).unwrap();
        assert_eq!(info.video.unwrap().codec, "mpeg4");
        assert_eq!(info.audio.unwrap().codec, "mp3");

        // Silent: sin pista de audio.
        let silent = dir.join("mudo.mp4");
        run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_silent))
                .with("format", "mp4")
                .with("output", path_arg(&silent)),
        )
        .unwrap();
        assert!(!probe(&silent).unwrap().has_audio());

        // Combinaciones no admitidas.
        assert!(matches!(
            run(
                "video.convert",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("format", "webm")
                    .with("video_codec", "h264")
                    .with("output", path_arg(&dir.join("mal.webm"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                "video.convert",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("format", "mp4")
                    .with("output", path_arg(&dir.join("mal.webm"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                "video.convert",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("format", "mp4")
                    .with("output", path_arg(&dir.join("audio.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn video_trim_recorta_y_valida_rango() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vtrim");
        let out = dir.join("recorte.mp4");
        let result = run(
            "video.trim",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("start", "0.5")
                .with("end", "1.5")
                .with("output", path_arg(&out)),
        )
        .unwrap();
        assert_eq!(result.files, vec![out.clone()]);
        assert_duration(&out, 1.0, 0.15);
        let info = probe(&out).unwrap();
        assert_eq!(info.video.unwrap().codec, "h264");
        assert_eq!(info.audio.unwrap().codec, "aac");

        // Copia sin recodificar.
        let copy_out = dir.join("copia.mp4");
        run(
            "video.trim",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("start", "0")
                .with("end", "1")
                .with("copy", "true")
                .with("output", path_arg(&copy_out)),
        )
        .unwrap();
        assert_duration(&copy_out, 1.0, 0.25);

        // Nombre por defecto junto al original.
        let local = dir.join("clip.mp4");
        fs::copy(&fx.clip, &local).unwrap();
        let out = run(
            "video.trim",
            ToolInput::new()
                .with("file", path_arg(&local))
                .with("start", "00:00:00.200")
                .with("end", "00:00:00.800"),
        )
        .unwrap();
        assert_eq!(out.files, vec![dir.join("clip-recortado.mp4")]);
        assert_duration(&dir.join("clip-recortado.mp4"), 0.6, 0.15);

        // Rangos inválidos.
        for (start, end) in [("1.5", "0.5"), ("0", "10"), ("2.5", ""), ("abc", "1")] {
            let result = run(
                "video.trim",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("start", start)
                    .with("end", end)
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            );
            assert!(
                matches!(result, Err(ToolError::Invalid(_))),
                "{start}..{end}"
            );
        }
        assert!(matches!(
            run(
                "video.trim",
                ToolInput::new()
                    .with("file", path_arg(&dir.join("no-existe.mp4")))
                    .with("end", "1"),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn video_split_por_duracion_y_cortes() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vsplit");
        let folder = dir.join("partes");
        let result = run(
            "video.split",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("mode", "duration")
                .with("part_duration", "0.8")
                .with("output_folder", path_arg(&folder)),
        )
        .unwrap();
        assert_eq!(result.files.len(), 3);
        assert_eq!(result.folder, Some(folder.clone()));
        assert!(result.text.as_deref().unwrap_or("").contains("3"));
        for part in &result.files {
            assert!(part.exists(), "{}", part.display());
            assert_eq!(probe(part).unwrap().video.unwrap().codec, "h264");
        }
        assert_eq!(result.files[0], folder.join("clip-parte01.mp4"));
        let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
        assert!((sum - 2.0).abs() <= 0.3, "suma {sum}");

        let cuts_folder = dir.join("cortes");
        let result = run(
            "video.split",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("mode", "cuts")
                .with("cuts", "0.7\n1.3")
                .with("output_folder", path_arg(&cuts_folder)),
        )
        .unwrap();
        assert_eq!(result.files.len(), 3);
        let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
        assert!((sum - 2.0).abs() <= 0.3, "suma {sum}");

        // Cortes inválidos.
        for cuts in ["", "1.5\n0.5", "2.5", "0"] {
            let result = run(
                "video.split",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("mode", "cuts")
                    .with("cuts", cuts)
                    .with("output_folder", path_arg(&dir.join("mal"))),
            );
            assert!(matches!(result, Err(ToolError::Invalid(_))), "{cuts:?}");
        }

        // Cancelación previa: la herramienta no lanza ffmpeg y devuelve Cancelled.
        let ctx = SimpleContext::new(dir.path.clone());
        ctx.cancel_token().cancel();
        let input = ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("mode", "duration")
            .with("part_duration", "0.5")
            .with("output_folder", path_arg(&dir.join("cancel")));
        let result = find_tool("video.split").run(&input, &ctx);
        assert!(matches!(result, Err(ToolError::Cancelled)));
    }

    #[test]
    fn video_concat_une_por_copia_y_recodificando() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vconcat");

        // Copia: dos clips iguales.
        let union = dir.join("union.mp4");
        let files = format!("{}\n{}", path_arg(&fx.clip_short), path_arg(&fx.clip_short));
        run(
            "video.concat",
            ToolInput::new()
                .with("files", files)
                .with("output", path_arg(&union)),
        )
        .unwrap();
        assert_duration(&union, 2.0, 0.25);
        let info = probe(&union).unwrap();
        assert_eq!(info.video.unwrap().codec, "h264");
        assert_eq!(info.audio.unwrap().codec, "aac");

        // Resolución distinta: recodifica con escala y relleno.
        let mix = dir.join("mix.mp4");
        let files = format!("{}\n{}", path_arg(&fx.clip_short), path_arg(&fx.clip_big));
        run(
            "video.concat",
            ToolInput::new()
                .with("files", files)
                .with("copy", "true")
                .with("output", path_arg(&mix)),
        )
        .unwrap();
        let info = probe(&mix).unwrap();
        let video = info.video.clone().unwrap();
        assert_eq!((video.width, video.height), (160, 120));
        assert!(info.has_audio());
        assert_duration(&mix, 2.0, 0.3);

        // Uno con audio y otro mudo: añade silencio al mudo.
        let mixed_audio = dir.join("mixto.mp4");
        let files = format!(
            "{}\n{}",
            path_arg(&fx.clip_short),
            path_arg(&fx.clip_silent)
        );
        run(
            "video.concat",
            ToolInput::new()
                .with("files", files)
                .with("output", path_arg(&mixed_audio)),
        )
        .unwrap();
        let info = probe(&mixed_audio).unwrap();
        assert!(info.has_audio());
        assert_eq!(info.video.unwrap().width, 160);
        assert_duration(&mixed_audio, 3.0, 0.4);

        assert!(matches!(
            run(
                "video.concat",
                ToolInput::new()
                    .with("files", path_arg(&fx.clip_short))
                    .with("output", path_arg(&dir.join("uno.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run("video.concat", ToolInput::new().with("files", "  \n ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn video_extrae_audio_en_varios_formatos() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vextract");
        let local = dir.join("clip.mp4");
        fs::copy(&fx.clip, &local).unwrap();

        let out = run(
            "video.extract_audio",
            ToolInput::new()
                .with("file", path_arg(&local))
                .with("format", "mp3"),
        )
        .unwrap();
        let mp3 = dir.join("clip.mp3");
        assert_eq!(out.files, vec![mp3.clone()]);
        let info = probe(&mp3).unwrap();
        assert!(!info.has_video());
        assert_eq!(info.audio.unwrap().codec, "mp3");
        assert_duration(&mp3, 2.0, 0.2);

        let wav = dir.join("audio.wav");
        run(
            "video.extract_audio",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "wav")
                .with("quality", "high")
                .with("output", path_arg(&wav)),
        )
        .unwrap();
        let info = probe(&wav).unwrap();
        assert_eq!(info.audio.unwrap().codec, "pcm_s16le");
        assert_duration(&wav, 2.0, 0.2);

        let m4a = dir.join("audio.m4a");
        run(
            "video.extract_audio",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "m4a")
                .with("output", path_arg(&m4a)),
        )
        .unwrap();
        assert_eq!(probe(&m4a).unwrap().audio.unwrap().codec, "aac");

        // Vídeo sin audio.
        assert!(matches!(
            run(
                "video.extract_audio",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip_silent))
                    .with("format", "mp3")
                    .with("output", path_arg(&dir.join("nada.mp3"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        // Extensión que no coincide con el formato.
        assert!(matches!(
            run(
                "video.extract_audio",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("format", "mp3")
                    .with("output", path_arg(&dir.join("mal.wav"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn video_redimensiona_escala_rota_y_voltea() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vgeometry");

        // Mantener proporción dentro de 80x80 -> 80x60.
        let fit = dir.join("fit.mp4");
        run(
            "video.resize",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("width", "80")
                .with("height", "80")
                .with("output", path_arg(&fit)),
        )
        .unwrap();
        let video = probe(&fit).unwrap().video.unwrap();
        assert_eq!((video.width, video.height), (80, 60));

        // Forzar 80x80.
        let stretch = dir.join("stretch.mp4");
        run(
            "video.resize",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("width", "80")
                .with("height", "80")
                .with("keep_aspect", "false")
                .with("output", path_arg(&stretch)),
        )
        .unwrap();
        let video = probe(&stretch).unwrap().video.unwrap();
        assert_eq!((video.width, video.height), (80, 80));

        // Solo ancho: calcula alto manteniendo proporción y par.
        let wide = dir.join("wide.mp4");
        run(
            "video.resize",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("width", "100")
                .with("output", path_arg(&wide)),
        )
        .unwrap();
        let video = probe(&wide).unwrap().video.unwrap();
        assert_eq!(video.width, 100);
        assert!(video.height.is_multiple_of(2) && (74..=76).contains(&video.height));

        // Sin dimensiones.
        assert!(matches!(
            run(
                "video.resize",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("output", path_arg(&dir.join("nada.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Escala por porcentaje: 50% de 160x120 -> 80x60.
        let half = dir.join("half.mp4");
        run(
            "video.scale",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("percent", "50")
                .with("output", path_arg(&half)),
        )
        .unwrap();
        let video = probe(&half).unwrap().video.unwrap();
        assert_eq!((video.width, video.height), (80, 60));
        assert!(matches!(
            run(
                "video.scale",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("percent", "0")
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Rotar 90: intercambia dimensiones.
        let rotated = dir.join("rotado.mp4");
        run(
            "video.rotate",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_short))
                .with("angle", "90")
                .with("output", path_arg(&rotated)),
        )
        .unwrap();
        let video = probe(&rotated).unwrap().video.unwrap();
        assert_eq!((video.width, video.height), (120, 160));
        assert!(matches!(
            run(
                "video.rotate",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip_short))
                    .with("angle", "45")
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Voltear vertical mantiene dimensiones.
        let flipped = dir.join("volteado.mp4");
        run(
            "video.flip",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_short))
                .with("direction", "vertical")
                .with("output", path_arg(&flipped)),
        )
        .unwrap();
        let video = probe(&flipped).unwrap().video.unwrap();
        assert_eq!((video.width, video.height), (160, 120));
    }

    #[test]
    fn video_gif_ida_y_vuelta_y_generador() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vgif");

        // Vídeo a GIF (1 s, 5 fps, 80 px).
        let gif = dir.join("clip.gif");
        run(
            "video.to_gif",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("fps", "5")
                .with("width", "80")
                .with("start", "0")
                .with("end", "1")
                .with("output", path_arg(&gif)),
        )
        .unwrap();
        let info = probe(&gif).unwrap();
        let video = info.video.clone().unwrap();
        assert_eq!(video.codec, "gif");
        assert_eq!(video.width, 80);
        assert!(!info.has_audio());
        assert_duration(&gif, 1.0, 0.35);

        // GIF a MP4 y a WebM.
        let mp4 = dir.join("vuelta.mp4");
        run(
            "video.gif_to_video",
            ToolInput::new()
                .with("file", path_arg(&gif))
                .with("format", "mp4")
                .with("output", path_arg(&mp4)),
        )
        .unwrap();
        let video = probe(&mp4).unwrap().video.unwrap();
        assert_eq!(video.codec, "h264");
        assert_eq!(video.width, 80);
        assert_duration(&mp4, 1.0, 0.4);

        let webm = dir.join("vuelta.webm");
        run(
            "video.gif_to_video",
            ToolInput::new()
                .with("file", path_arg(&gif))
                .with("format", "webm")
                .with("output", path_arg(&webm)),
        )
        .unwrap();
        assert_eq!(probe(&webm).unwrap().video.unwrap().codec, "vp9");

        // GIF desde dos imágenes a 200 ms cada una -> 0.4 s.
        let images_gif = dir.join("imagenes.gif");
        let files = format!("{}\n{}", path_arg(&fx.img_a), path_arg(&fx.img_b));
        run(
            "video.make_gif",
            ToolInput::new()
                .with("files", files)
                .with("frame_ms", "200")
                .with("width", "64")
                .with("output", path_arg(&images_gif)),
        )
        .unwrap();
        let info = probe(&images_gif).unwrap();
        assert_eq!(info.video.unwrap().codec, "gif");
        assert_duration(&images_gif, 0.4, 0.25);

        // GIF desde un vídeo de 1 s a 10 fps (100 ms por fotograma).
        let video_gif = dir.join("video.gif");
        run(
            "video.make_gif",
            ToolInput::new()
                .with("files", path_arg(&fx.clip_short))
                .with("frame_ms", "100")
                .with("width", "80")
                .with("output", path_arg(&video_gif)),
        )
        .unwrap();
        let info = probe(&video_gif).unwrap();
        assert_eq!(info.video.unwrap().codec, "gif");
        assert_duration(&video_gif, 1.0, 0.35);

        // Errores de entrada.
        assert!(matches!(
            run("video.make_gif", ToolInput::new().with("files", " ")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                "video.to_gif",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("output", path_arg(&dir.join("mal.png"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn video_quita_anade_audio_y_cambia_velocidad() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("vaudio");

        // Quitar audio.
        let removed = dir.join("sin_audio.mp4");
        run(
            "video.remove_audio",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("output", path_arg(&removed)),
        )
        .unwrap();
        let info = probe(&removed).unwrap();
        assert!(!info.has_audio());
        assert_duration(&removed, 2.0, 0.2);

        // Añadir audio reemplazando (recodificado).
        let added = dir.join("con_audio.mp4");
        run(
            "video.add_audio",
            ToolInput::new()
                .with("video", path_arg(&fx.clip_silent))
                .with("audio", path_arg(&fx.tone_mp3))
                .with("mode", "replace")
                .with("output", path_arg(&added)),
        )
        .unwrap();
        let info = probe(&added).unwrap();
        assert_eq!(info.video.unwrap().codec, "h264");
        assert_eq!(info.audio.unwrap().codec, "aac");

        // Añadir audio copiando la pista (MP3 en MP4).
        let copied = dir.join("copiado.mp4");
        run(
            "video.add_audio",
            ToolInput::new()
                .with("video", path_arg(&fx.clip_silent))
                .with("audio", path_arg(&fx.tone_mp3))
                .with("mode", "replace")
                .with("audio_codec", "copy")
                .with("output", path_arg(&copied)),
        )
        .unwrap();
        assert_eq!(probe(&copied).unwrap().audio.unwrap().codec, "mp3");

        // Mezclar con el audio original.
        let mixed = dir.join("mezcla.mp4");
        run(
            "video.add_audio",
            ToolInput::new()
                .with("video", path_arg(&fx.clip))
                .with("audio", path_arg(&fx.tone_mp3))
                .with("mode", "mix")
                .with("output", path_arg(&mixed)),
        )
        .unwrap();
        let info = probe(&mixed).unwrap();
        assert!(info.has_audio());
        assert_eq!(info.audio.unwrap().codec, "aac");

        assert!(matches!(
            run(
                "video.add_audio",
                ToolInput::new()
                    .with("video", path_arg(&fx.clip_silent))
                    .with("audio", path_arg(&fx.tone_mp3))
                    .with("mode", "mix")
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Velocidad x2: 2 s -> 1 s.
        let fast = dir.join("rapido.mp4");
        run(
            "video.speed",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("speed", "2")
                .with("output", path_arg(&fast)),
        )
        .unwrap();
        assert_duration(&fast, 1.0, 0.2);
        let info = probe(&fast).unwrap();
        assert_eq!(info.video.unwrap().codec, "h264");
        assert_eq!(info.audio.unwrap().codec, "aac");

        assert!(matches!(
            run(
                "video.speed",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip))
                    .with("speed", "5")
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn video_probe_presenta_ficha_legible() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let out = run(
            "video.probe",
            ToolInput::new().with("file", path_arg(&fx.clip)),
        )
        .unwrap();
        let text = out.text.unwrap();
        assert!(out.files.is_empty());
        for expected in ["h264", "aac", "160x120", "00:00:02", "10", "mp4"] {
            assert!(text.contains(expected), "falta '{expected}' en:\n{text}");
        }
        let audio = run(
            "video.probe",
            ToolInput::new().with("file", path_arg(&fx.tone_mp3)),
        )
        .unwrap();
        let text = audio.text.unwrap();
        assert!(text.contains("mp3"));
        assert!(text.contains("00:00:02"));
        assert!(matches!(
            run(
                "video.probe",
                ToolInput::new().with(
                    "file",
                    path_arg(&std::env::temp_dir().join("dux-no-existe.mp4"))
                ),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    // -----------------------------------------------------------------------
    // Audio
    // -----------------------------------------------------------------------

    #[test]
    fn audio_convierte_formatos_y_bitrate() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("aconvert");
        let cases = [
            ("wav", "pcm_s16le"),
            ("flac", "flac"),
            ("m4a", "aac"),
            ("ogg", "vorbis"),
            ("aac", "aac"),
        ];
        for (format, codec) in cases {
            let out = dir.join(format!("salida.{format}"));
            let result = run(
                "audio.convert",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("format", format)
                    .with("bitrate", "128")
                    .with("output", path_arg(&out)),
            )
            .unwrap_or_else(|error| panic!("{format}: {error}"));
            assert_eq!(result.files, vec![out.clone()]);
            let info = probe(&out).unwrap();
            assert!(!info.has_video());
            assert_eq!(info.audio.as_ref().unwrap().codec, codec, "{format}");
            assert_duration(&out, 2.0, 0.25);
        }

        // Nombre por defecto junto al original y bitrate por defecto.
        let local = dir.join("tono.wav");
        fs::copy(&fx.tone_wav, &local).unwrap();
        let result = run(
            "audio.convert",
            ToolInput::new()
                .with("file", path_arg(&local))
                .with("format", "mp3"),
        )
        .unwrap();
        assert_eq!(result.files, vec![dir.join("tono.mp3")]);
        assert_eq!(
            probe(&dir.join("tono.mp3")).unwrap().audio.unwrap().codec,
            "mp3"
        );

        // Extensión incoherente o desconocida.
        for output in ["mal.wav", "mal.xyz"] {
            assert!(
                matches!(
                    run(
                        "audio.convert",
                        ToolInput::new()
                            .with("file", path_arg(&fx.tone_mp3))
                            .with("format", "mp3")
                            .with("output", path_arg(&dir.join(output))),
                    ),
                    Err(ToolError::Invalid(_))
                ),
                "{output}"
            );
        }
        // Archivo sin audio.
        assert!(matches!(
            run(
                "audio.convert",
                ToolInput::new()
                    .with("file", path_arg(&fx.clip_silent))
                    .with("format", "mp3")
                    .with("output", path_arg(&dir.join("mudo.mp3"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        // Vídeo con audio: extrae solo el audio.
        let from_video = dir.join("desde_video.mp3");
        run(
            "audio.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_short))
                .with("format", "mp3")
                .with("output", path_arg(&from_video)),
        )
        .unwrap();
        let info = probe(&from_video).unwrap();
        assert!(!info.has_video());
        assert_eq!(info.audio.unwrap().codec, "mp3");
    }

    #[test]
    fn audio_recorta_y_divide() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("atrim");

        let trimmed = dir.join("recorte.mp3");
        run(
            "audio.trim",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("start", "0.5")
                .with("end", "1.5")
                .with("output", path_arg(&trimmed)),
        )
        .unwrap();
        let info = probe(&trimmed).unwrap();
        assert_eq!(info.audio.unwrap().codec, "mp3");
        assert_duration(&trimmed, 1.0, 0.2);

        let trimmed_wav = dir.join("recorte.wav");
        run(
            "audio.trim",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("start", "0.5")
                .with("output", path_arg(&trimmed_wav)),
        )
        .unwrap();
        assert_eq!(
            probe(&trimmed_wav).unwrap().audio.unwrap().codec,
            "pcm_s16le"
        );
        assert_duration(&trimmed_wav, 1.5, 0.15);

        // Errores de rango y campos vacíos.
        for input in [
            ToolInput::new().with("file", path_arg(&fx.tone_mp3)),
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("start", "1.8")
                .with("end", "0.5"),
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("start", "0")
                .with("end", "10"),
        ] {
            assert!(matches!(
                run(
                    "audio.trim",
                    input.with("output", path_arg(&dir.join("mal.mp3")))
                ),
                Err(ToolError::Invalid(_))
            ));
        }

        let folder = dir.join("partes");
        let result = run(
            "audio.split",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("mode", "duration")
                .with("part_duration", "0.8")
                .with("output_folder", path_arg(&folder)),
        )
        .unwrap();
        assert_eq!(result.files.len(), 3);
        assert_eq!(result.files[0], folder.join("tono-parte01.mp3"));
        assert_eq!(result.folder, Some(folder.clone()));
        for part in &result.files {
            assert_eq!(probe(part).unwrap().audio.unwrap().codec, "mp3");
        }
        let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
        assert!((sum - 2.0).abs() <= 0.3, "suma {sum}");

        let cuts_folder = dir.join("cortes");
        let result = run(
            "audio.split",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("mode", "cuts")
                .with("cuts", "0.6\n1.2")
                .with("output_folder", path_arg(&cuts_folder)),
        )
        .unwrap();
        assert_eq!(result.files.len(), 3);
        assert!(result.files.iter().all(|part| part.exists()));
        let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
        assert!((sum - 2.0).abs() <= 0.25, "suma {sum}");

        assert!(matches!(
            run(
                "audio.split",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("mode", "cuts")
                    .with("cuts", " ")
                    .with("output_folder", path_arg(&dir.join("mal"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn audio_une_por_copia_y_filtro() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("aconcat");

        // Copia: mismo formato y códec.
        let union = dir.join("union.mp3");
        let files = format!("{}\n{}", path_arg(&fx.tone_mp3), path_arg(&fx.tone_mp3));
        run(
            "audio.concat",
            ToolInput::new()
                .with("files", files)
                .with("output", path_arg(&union)),
        )
        .unwrap();
        assert_eq!(probe(&union).unwrap().audio.unwrap().codec, "mp3");
        assert_duration(&union, 4.0, 0.4);

        // Filtro: formatos distintos (MP3 + WAV) hacia MP3.
        let mixed = dir.join("mezcla.mp3");
        let files = format!("{}\n{}", path_arg(&fx.tone_mp3), path_arg(&fx.tone_wav));
        run(
            "audio.concat",
            ToolInput::new()
                .with("files", files)
                .with("output", path_arg(&mixed)),
        )
        .unwrap();
        assert_eq!(probe(&mixed).unwrap().audio.unwrap().codec, "mp3");
        assert_duration(&mixed, 4.0, 0.4);

        // Filtro: WAV + WAV hacia WAV.
        let wav_union = dir.join("wavs.wav");
        let files = format!("{}\n{}", path_arg(&fx.tone_wav), path_arg(&fx.tone_wav));
        run(
            "audio.concat",
            ToolInput::new()
                .with("files", files)
                .with("output", path_arg(&wav_union)),
        )
        .unwrap();
        assert_eq!(probe(&wav_union).unwrap().audio.unwrap().codec, "pcm_s16le");
        assert_duration(&wav_union, 4.0, 0.3);

        // Nombre por defecto.
        let local = dir.join("tono.mp3");
        fs::copy(&fx.tone_mp3, &local).unwrap();
        let files = format!("{}\n{}", path_arg(&local), path_arg(&fx.tone_mp3));
        let result = run("audio.concat", ToolInput::new().with("files", files)).unwrap();
        assert_eq!(result.files, vec![dir.join("tono-unido.mp3")]);

        assert!(matches!(
            run(
                "audio.concat",
                ToolInput::new().with("files", path_arg(&fx.tone_mp3)),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run("audio.concat", ToolInput::new().with("files", "")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn audio_canales_y_enrutado() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("achannels");

        let mono = dir.join("mono.wav");
        run(
            "audio.channels",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_stereo_wav))
                .with("channels", "mono")
                .with("output", path_arg(&mono)),
        )
        .unwrap();
        let info = probe(&mono).unwrap();
        assert_eq!(info.audio.unwrap().channels, 1);
        assert_duration(&mono, 2.0, 0.2);

        let stereo = dir.join("estereo.wav");
        run(
            "audio.channels",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("channels", "stereo")
                .with("output", path_arg(&stereo)),
        )
        .unwrap();
        assert_eq!(probe(&stereo).unwrap().audio.unwrap().channels, 2);
        assert!(matches!(
            run(
                "audio.channels",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_wav))
                    .with("channels", "5.1")
                    .with("output", path_arg(&dir.join("mal.wav"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Enrutado: izquierdo, derecho e intercambio sobre estéreo.
        for (mode, channels) in [("left", 1), ("right", 1), ("swap", 2)] {
            let out = dir.join(format!("{mode}.wav"));
            run(
                "audio.convert_channels",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_stereo_wav))
                    .with("mode", mode)
                    .with("output", path_arg(&out)),
            )
            .unwrap_or_else(|error| panic!("{mode}: {error}"));
            let info = probe(&out).unwrap();
            assert_eq!(info.audio.unwrap().channels, channels, "{mode}");
        }
        // Sobre mono: izquierdo funciona; derecho e intercambio fallan.
        let left_mono = dir.join("izq_mono.wav");
        run(
            "audio.convert_channels",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("mode", "left")
                .with("output", path_arg(&left_mono)),
        )
        .unwrap();
        assert_eq!(probe(&left_mono).unwrap().audio.unwrap().channels, 1);
        for mode in ["right", "swap"] {
            assert!(
                matches!(
                    run(
                        "audio.convert_channels",
                        ToolInput::new()
                            .with("file", path_arg(&fx.tone_wav))
                            .with("mode", mode)
                            .with("output", path_arg(&dir.join("mal.wav"))),
                    ),
                    Err(ToolError::Invalid(_))
                ),
                "{mode}"
            );
        }
        assert!(matches!(
            run(
                "audio.convert_channels",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_stereo_wav))
                    .with("mode", "inventado")
                    .with("output", path_arg(&dir.join("mal.wav"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn audio_volumen_normaliza_y_velocidad() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("afilters");

        // Volumen en porcentaje y en dB.
        let half = dir.join("mitad.wav");
        run(
            "audio.volume",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("amount", "50")
                .with("unit", "percent")
                .with("output", path_arg(&half)),
        )
        .unwrap();
        assert_eq!(probe(&half).unwrap().audio.unwrap().codec, "pcm_s16le");
        assert_duration(&half, 2.0, 0.2);

        let db = dir.join("menos6.mp3");
        run(
            "audio.volume",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("amount", "-6")
                .with("unit", "db")
                .with("output", path_arg(&db)),
        )
        .unwrap();
        assert_eq!(probe(&db).unwrap().audio.unwrap().codec, "mp3");

        assert!(matches!(
            run(
                "audio.volume",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("amount", "2000")
                    .with("unit", "percent")
                    .with("output", path_arg(&dir.join("mal.mp3"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                "audio.volume",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("amount", "abc")
                    .with("output", path_arg(&dir.join("mal.mp3"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Normalizar EBU R128 (loudnorm) y pico.
        let loud = dir.join("loud.mp3");
        run(
            "audio.normalize",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("mode", "loudnorm")
                .with("output", path_arg(&loud)),
        )
        .unwrap();
        assert_eq!(probe(&loud).unwrap().audio.unwrap().codec, "mp3");
        assert_duration(&loud, 2.0, 0.3);

        let peak = dir.join("pico.wav");
        run(
            "audio.normalize",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("mode", "peak")
                .with("output", path_arg(&peak)),
        )
        .unwrap();
        assert_eq!(probe(&peak).unwrap().audio.unwrap().codec, "pcm_s16le");
        assert_duration(&peak, 2.0, 0.2);

        assert!(matches!(
            run(
                "audio.normalize",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("mode", "rms")
                    .with("output", path_arg(&dir.join("mal.mp3"))),
            ),
            Err(ToolError::Invalid(_))
        ));

        // Velocidad x2 y x0.5.
        let fast = dir.join("rapido.mp3");
        run(
            "audio.speed",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("speed", "2")
                .with("output", path_arg(&fast)),
        )
        .unwrap();
        assert_duration(&fast, 1.0, 0.25);

        let slow = dir.join("lento.wav");
        run(
            "audio.speed",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("speed", "0.5")
                .with("output", path_arg(&slow)),
        )
        .unwrap();
        assert_duration(&slow, 4.0, 0.35);

        assert!(matches!(
            run(
                "audio.speed",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_wav))
                    .with("speed", "5")
                    .with("output", path_arg(&dir.join("mal.wav"))),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn errores_de_entrada_y_sidecars() {
        if !media_available() {
            return;
        }
        let fx = fixtures();
        let dir = TempDir::new("errores");
        let missing = dir.join("no-existe.mp3");
        for (id, key) in [
            ("video.probe", "file"),
            ("audio.convert", "file"),
            ("video.trim", "file"),
            ("audio.trim", "file"),
        ] {
            let input = ToolInput::new().with(key, path_arg(&missing));
            assert!(matches!(run(id, input), Err(ToolError::Invalid(_))), "{id}");
        }
        let directory_input = ToolInput::new().with("file", path_arg(&dir.path));
        assert!(matches!(
            run("audio.convert", directory_input),
            Err(ToolError::Invalid(_))
        ));
        // Un audio en herramientas de vídeo.
        assert!(matches!(
            run(
                "video.convert",
                ToolInput::new()
                    .with("file", path_arg(&fx.tone_mp3))
                    .with("format", "mp4")
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        // Añadir audio con archivo inexistente.
        assert!(matches!(
            run(
                "video.add_audio",
                ToolInput::new()
                    .with("video", path_arg(&fx.clip))
                    .with("audio", path_arg(&missing))
                    .with("output", path_arg(&dir.join("mal.mp4"))),
            ),
            Err(ToolError::Invalid(_))
        ));
        // Resolución de sidecars: ffmpeg/ffprobe propios disponibles y error claro si falta.
        assert!(super::ffmpeg::sidecar("ffmpeg").is_ok());
        assert!(super::ffmpeg::sidecar("ffprobe").is_ok());
        assert!(matches!(
            super::ffmpeg::sidecar("sidecar-inexistente-dux"),
            Err(ToolError::Failed(_))
        ));
    }
}

//! Herramientas de vídeo (`video.*`): conversión, corte, unión, GIF, resolución, etc.

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::{
    KeyValueGroup, KeyValueRow, KeyValuesView, ResultView, StatItem, StatsView,
};
use dux_contracts::tool::{
    Choice, FieldKind, FileFilter, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput,
    ToolOutput, ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;

use super::audio::resolve_audio_target;
use super::codec::{
    AudioCodec, AudioFormat, Container, DEFAULT_AUDIO_KBPS, DEFAULT_CRF, VideoCodec,
    push_audio_encode, push_passthrough_audio, push_reencode, push_video_encode, push_video_output,
    validate_copy,
};
use super::ffmpeg::{
    MediaInfo, atempo_filter, compact_number, escape_concat_path, format_time, probe, run_ffmpeg,
    setpts_filter, split_ranges, temp_path, write_temp_file,
};
use super::{
    FILTER_AUDIO, FILTER_AUDIO_OUT, FILTER_GIF, FILTER_VIDEO, VIDEO_CATEGORIES, bool_default,
    descriptor, file_detail, files_view, format_label, optional_integer, optional_number,
    parse_range, part_label, path_text, required_path, resolution_label, resolve_output,
    resolve_output_folder, resolve_video_container, short_duration, single_file_view, speed_label,
    stem_of, validate_input_file,
};

/// Filtro de entrada de `video.make_gif`: imágenes y vídeos, con las claves de filtro que
/// ya usan las herramientas de imagen y vídeo.
const FILTER_GIF_FILES: &[FileFilter] = &[
    FileFilter {
        name_key: "tools.image.filter.images",
        extensions: &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif"],
    },
    FileFilter {
        name_key: "tools.media.filter.video",
        extensions: &["mp4", "mkv", "webm", "mov", "avi", "m4v"],
    },
];

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Convert),
        Box::new(Trim),
        Box::new(Split),
        Box::new(Concat),
        Box::new(ExtractAudio),
        Box::new(Resize),
        Box::new(Rotate),
        Box::new(Flip),
        Box::new(GifToVideo),
        Box::new(ToGif),
        Box::new(MakeGif),
        Box::new(Scale),
        Box::new(RemoveAudio),
        Box::new(StripMetadata),
        Box::new(AddAudio),
        Box::new(Speed),
        Box::new(Probe),
    ]
}

// ---------------------------------------------------------------------------
// Opciones de los campos Choice
// ---------------------------------------------------------------------------

const CONVERT_FORMATS: &[Choice] = &[
    Choice {
        value: "mp4",
        label_key: "tools.video.convert.opt.mp4",
    },
    Choice {
        value: "mkv",
        label_key: "tools.video.convert.opt.mkv",
    },
    Choice {
        value: "webm",
        label_key: "tools.video.convert.opt.webm",
    },
    Choice {
        value: "mov",
        label_key: "tools.video.convert.opt.mov",
    },
    Choice {
        value: "avi",
        label_key: "tools.video.convert.opt.avi",
    },
];

const CONVERT_VIDEO_CODECS: &[Choice] = &[
    Choice {
        value: "auto",
        label_key: "tools.video.convert.opt.auto",
    },
    Choice {
        value: "h264",
        label_key: "tools.video.convert.opt.h264",
    },
    Choice {
        value: "hevc",
        label_key: "tools.video.convert.opt.hevc",
    },
    Choice {
        value: "vp9",
        label_key: "tools.video.convert.opt.vp9",
    },
    Choice {
        value: "vp8",
        label_key: "tools.video.convert.opt.vp8",
    },
    Choice {
        value: "av1",
        label_key: "tools.video.convert.opt.av1",
    },
    Choice {
        value: "mpeg4",
        label_key: "tools.video.convert.opt.mpeg4",
    },
    Choice {
        value: "copy",
        label_key: "tools.video.convert.opt.copy",
    },
];

const CONVERT_AUDIO_CODECS: &[Choice] = &[
    Choice {
        value: "auto",
        label_key: "tools.video.convert.opt.auto",
    },
    Choice {
        value: "aac",
        label_key: "tools.video.convert.opt.aac",
    },
    Choice {
        value: "mp3",
        label_key: "tools.video.convert.opt.mp3",
    },
    Choice {
        value: "opus",
        label_key: "tools.video.convert.opt.opus",
    },
    Choice {
        value: "vorbis",
        label_key: "tools.video.convert.opt.vorbis",
    },
    Choice {
        value: "copy",
        label_key: "tools.video.convert.opt.copy",
    },
    Choice {
        value: "none",
        label_key: "tools.video.convert.opt.none",
    },
];

const SPLIT_MODES: &[Choice] = &[
    Choice {
        value: "duration",
        label_key: "tools.video.split.opt.duration",
    },
    Choice {
        value: "cuts",
        label_key: "tools.video.split.opt.cuts",
    },
];

const EXTRACT_FORMATS: &[Choice] = &[
    Choice {
        value: "mp3",
        label_key: "tools.video.extract_audio.opt.mp3",
    },
    Choice {
        value: "m4a",
        label_key: "tools.video.extract_audio.opt.m4a",
    },
    Choice {
        value: "ogg",
        label_key: "tools.video.extract_audio.opt.ogg",
    },
    Choice {
        value: "wav",
        label_key: "tools.video.extract_audio.opt.wav",
    },
    Choice {
        value: "flac",
        label_key: "tools.video.extract_audio.opt.flac",
    },
];

const EXTRACT_QUALITIES: &[Choice] = &[
    Choice {
        value: "low",
        label_key: "tools.video.extract_audio.opt.low",
    },
    Choice {
        value: "normal",
        label_key: "tools.video.extract_audio.opt.normal",
    },
    Choice {
        value: "high",
        label_key: "tools.video.extract_audio.opt.high",
    },
];

const ROTATE_ANGLES: &[Choice] = &[
    Choice {
        value: "90",
        label_key: "tools.video.rotate.opt.90",
    },
    Choice {
        value: "180",
        label_key: "tools.video.rotate.opt.180",
    },
    Choice {
        value: "270",
        label_key: "tools.video.rotate.opt.270",
    },
];

const FLIP_DIRECTIONS: &[Choice] = &[
    Choice {
        value: "horizontal",
        label_key: "tools.video.flip.opt.horizontal",
    },
    Choice {
        value: "vertical",
        label_key: "tools.video.flip.opt.vertical",
    },
];

const GIF_VIDEO_FORMATS: &[Choice] = &[
    Choice {
        value: "mp4",
        label_key: "tools.video.gif_to_video.opt.mp4",
    },
    Choice {
        value: "webm",
        label_key: "tools.video.gif_to_video.opt.webm",
    },
];

const ADD_AUDIO_MODES: &[Choice] = &[
    Choice {
        value: "replace",
        label_key: "tools.video.add_audio.opt.replace",
    },
    Choice {
        value: "mix",
        label_key: "tools.video.add_audio.opt.mix",
    },
];

const ADD_AUDIO_CODECS: &[Choice] = &[
    Choice {
        value: "auto",
        label_key: "tools.video.add_audio.opt.auto",
    },
    Choice {
        value: "copy",
        label_key: "tools.video.add_audio.opt.copy",
    },
];

/// Filtros del sondeo: vídeos y audio, porque ffprobe lee ambos.
const PROBE_FILTERS: &[FileFilter] = &[FILTER_VIDEO[0], FILTER_AUDIO[0]];

/// Etiqueta reutilizada de Compress para el tamaño del archivo generado.
const SIZE_LABEL_KEY: &str = "tools.image.compress.out.after";
/// Etiqueta reutilizada de EXIF para el formato del archivo generado.
const FORMAT_LABEL_KEY: &str = "tools.image.exif_view.out.format";
/// Etiqueta reutilizada del unidor de archivos para el recuento de pistas.
const JOINED_FILES_LABEL_KEY: &str = "tools.files.join.out.files";
/// Etiqueta reutilizada del conversor de audio para el bitrate.
const BITRATE_LABEL_KEY: &str = "tools.audio.convert.field.bitrate";

// ---------------------------------------------------------------------------
// Helpers de vídeo
// ---------------------------------------------------------------------------

/// Carga un archivo con pista de vídeo.
fn load_video(path: &Path) -> Result<MediaInfo, ToolError> {
    validate_input_file(path)?;
    let info = probe(path)?;
    if !info.has_video() {
        return Err(ToolError::invalid(format!(
            "'{}' no tiene pista de vídeo",
            path.display()
        )));
    }
    Ok(info)
}

/// Carga un archivo con pista de audio (vídeo o audio).
fn load_audio_track(path: &Path) -> Result<MediaInfo, ToolError> {
    validate_input_file(path)?;
    let info = probe(path)?;
    if !info.has_audio() {
        return Err(ToolError::invalid(format!(
            "'{}' no tiene pista de audio",
            path.display()
        )));
    }
    Ok(info)
}

/// Resuelve contenedor y ruta de salida de vídeo; con `fixed` valida la extensión.
fn resolve_video_target(
    input: &Path,
    raw_output: &str,
    suffix: &str,
    fixed: Option<Container>,
) -> Result<(PathBuf, Container), ToolError> {
    let container = match fixed {
        Some(container) => container,
        None => resolve_video_container(input, raw_output)?,
    };
    let output = resolve_output(input, raw_output, container.extension(), suffix)?;
    if fixed.is_some()
        && !raw_output.trim().is_empty()
        && let Some(ext) = output.extension().and_then(|ext| ext.to_str())
        && Container::parse(ext) != Some(container)
    {
        return Err(ToolError::invalid(format!(
            "la extensión del archivo de salida no coincide con el formato elegido ({})",
            container.extension()
        )));
    }
    Ok((output, container))
}

/// Filtro que ajusta dimensiones a pares y formato yuv420p para los códecs de salida.
const EVEN_FILTER: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p";

/// Etiqueta legible de un códec informado por ffprobe.
fn codec_label(codec: &str) -> String {
    match codec.to_ascii_lowercase().as_str() {
        "h264" | "avc1" => "H.264".to_string(),
        "hevc" | "h265" => "H.265".to_string(),
        "vp9" => "VP9".to_string(),
        "vp8" => "VP8".to_string(),
        "av1" => "AV1".to_string(),
        "mpeg4" => "MPEG-4".to_string(),
        "aac" => "AAC".to_string(),
        "mp3" => "MP3".to_string(),
        "opus" => "Opus".to_string(),
        "vorbis" => "Vorbis".to_string(),
        "flac" => "FLAC".to_string(),
        "pcm_s16le" | "pcm_s16be" | "pcm_u8" => "PCM".to_string(),
        "gif" => "GIF".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

/// Tamaño en bytes de un archivo existente.
fn file_size(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
}

/// Detalle de la vista Files: tamaño, formato, duración y nota opcional.
fn video_detail(path: &Path, duration: Option<f64>, note: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(size) = file_size(path) {
        parts.push(human_bytes(size));
    }
    let format = format_label(path);
    if !format.is_empty() {
        parts.push(format);
    }
    if let Some(duration) = duration.filter(|value| value.is_finite() && *value >= 0.0) {
        parts.push(short_duration(duration));
    }
    if let Some(note) = note.filter(|text| !text.is_empty()) {
        parts.push(note.to_string());
    }
    parts.join(" · ")
}

/// Duración breve para tarjetas KPI; guion si no se conoce.
fn hero_duration_text(duration: Option<f64>) -> String {
    duration
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(short_duration)
        .unwrap_or_else(|| "—".to_string())
}

/// Bitrate medio aproximado (kb/s) a partir del tamaño y la duración.
fn average_bitrate_kbps(path: &Path, duration: Option<f64>) -> Option<u64> {
    let seconds = duration.filter(|value| value.is_finite() && *value > 0.0)?;
    let size = file_size(path)?;
    let kbps = (size as f64 * 8.0 / seconds / 1000.0).round();
    (kbps.is_finite() && kbps > 0.0).then_some(kbps as u64)
}

/// Ficha del archivo de salida; `None` si ffprobe no puede leerlo.
fn inspect_output(path: &Path) -> Option<MediaInfo> {
    probe(path).ok()
}

/// Resolución de la ficha sondeada: «160x120».
fn resolution_of(info: Option<&MediaInfo>) -> Option<String> {
    let video = info?.video.as_ref()?;
    Some(resolution_label(video.width, video.height))
}

/// Códec de vídeo legible de la ficha sondeada.
fn video_codec_of(info: Option<&MediaInfo>) -> Option<String> {
    let video = info?.video.as_ref()?;
    Some(codec_label(&video.codec))
}

/// Códec de audio legible de la ficha sondeada.
fn audio_codec_of(info: Option<&MediaInfo>) -> Option<String> {
    let audio = info?.audio.as_ref()?;
    Some(codec_label(&audio.codec))
}

/// Códecs de la ficha como «H.264/AAC» o «H.264» si no hay audio.
fn codecs_of(info: Option<&MediaInfo>) -> Option<String> {
    let mut codecs = video_codec_of(info)?;
    if let Some(audio) = audio_codec_of(info) {
        codecs.push('/');
        codecs.push_str(&audio);
    }
    Some(codecs)
}

/// Duración sondeada de la salida o, si falta, la duración conocida.
fn output_duration(info: Option<&MediaInfo>, fallback: Option<f64>) -> Option<f64> {
    info.and_then(|info| info.duration).or(fallback)
}

/// Tarjeta de duración con la clave del sondeo.
fn duration_stat(duration: Option<f64>) -> StatItem {
    StatItem::new(
        t("tools.video.probe.out.duration"),
        hero_duration_text(duration),
    )
}

/// Tarjeta de resolución con la clave del sondeo.
fn resolution_stat(resolution: Option<String>) -> Option<StatItem> {
    let value = resolution?;
    Some(StatItem::new(t("tools.video.probe.out.resolution"), value))
}

/// Tarjeta de tamaño legible del archivo.
fn size_stat(path: &Path) -> Option<StatItem> {
    file_size(path).map(|size| StatItem::new(t(SIZE_LABEL_KEY), human_bytes(size)))
}

/// Tarjeta de formato en mayúsculas, con detalle opcional (códecs).
fn format_stat(path: &Path, detail: Option<String>) -> Option<StatItem> {
    let format = format_label(path);
    if format.is_empty() {
        return None;
    }
    let mut item = StatItem::new(t(FORMAT_LABEL_KEY), format);
    if let Some(detail) = detail.filter(|text| !text.is_empty()) {
        item = item.detail(detail);
    }
    Some(item)
}

/// Tarjeta de bitrate en kb/s.
fn bitrate_stat(kbps: u64) -> StatItem {
    StatItem::new(t(BITRATE_LABEL_KEY), kbps.to_string()).unit("kb/s")
}

/// Vista Stats con un héroe y sus tarjetas secundarias.
fn stats_view(hero: StatItem, cards: Vec<StatItem>) -> ResultView {
    let mut items = Vec::with_capacity(cards.len() + 1);
    items.push(hero.hero());
    items.extend(cards);
    ResultView::Stats(StatsView { items })
}

/// Vista de un GIF generado: duración de héroe, resolución, tamaño y formato.
fn gif_stats_view(path: &Path, fallback_duration: Option<f64>) -> ResultView {
    let info = inspect_output(path);
    let duration = output_duration(info.as_ref(), fallback_duration);
    let mut cards = Vec::new();
    if let Some(item) = resolution_stat(resolution_of(info.as_ref())) {
        cards.push(item);
    }
    if let Some(item) = size_stat(path) {
        cards.push(item);
    }
    if let Some(item) = format_stat(path, None) {
        cards.push(item);
    }
    stats_view(duration_stat(duration), cards)
}

/// Rango de una parte: «0–0.8 s» o, a partir de un minuto, «00:00:00.000–00:01:05.000».
fn range_label(start: f64, end: f64) -> String {
    if end >= 60.0 {
        format!("{}–{}", format_time(start), format_time(end))
    } else {
        format!(
            "{}–{} s",
            compact_number((start * 1000.0).round() / 1000.0),
            compact_number((end * 1000.0).round() / 1000.0)
        )
    }
}

// ---------------------------------------------------------------------------
// Convertir
// ---------------------------------------------------------------------------

struct Convert;

impl Tool for Convert {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.convert", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.convert.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(CONVERT_FORMATS),
                    "tools.video.convert.field.format",
                )
                .default_value("mp4"),
                ToolField::new(
                    "video_codec",
                    FieldKind::Choice(CONVERT_VIDEO_CODECS),
                    "tools.video.convert.field.video_codec",
                )
                .default_value("auto")
                .hint("tools.video.convert.field.video_codec.hint"),
                ToolField::new(
                    "audio_codec",
                    FieldKind::Choice(CONVERT_AUDIO_CODECS),
                    "tools.video.convert.field.audio_codec",
                )
                .default_value("auto")
                .hint("tools.video.convert.field.audio_codec.hint"),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.video.convert.field.quality",
                )
                .default_value("23")
                .hint("tools.video.convert.field.quality.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.convert.field.output",
                )
                .hint("tools.video.convert.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let container = Container::parse_choice(input.choice("format").unwrap_or("mp4"))?;
        let video = VideoCodec::parse(input.choice("video_codec").unwrap_or("auto"))?;
        let audio = AudioCodec::parse(input.choice("audio_codec").unwrap_or("auto"))?;
        let crf = optional_integer(
            input,
            "quality",
            i64::from(DEFAULT_CRF),
            0,
            51,
            "la calidad (CRF) debe estar entre 0 y 51",
        )? as u8;
        let (output, _) = resolve_video_target(
            &source,
            input.text("output"),
            "-convertido",
            Some(container),
        )?;
        let mut args = vec!["-i".to_string(), path_text(&source)];
        if video != VideoCodec::Copy {
            args.extend(["-vf".to_string(), EVEN_FILTER.to_string()]);
        }
        push_video_output(
            &mut args,
            container,
            video,
            audio,
            crf,
            DEFAULT_AUDIO_KBPS,
            &info,
        )?;
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.video.convert.progress"),
            ctx,
        )?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let mut cards = Vec::new();
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(duration_stat(duration), cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Recortar
// ---------------------------------------------------------------------------

struct Trim;

impl Tool for Trim {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.trim", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.trim.field.file",
                )
                .required(),
                ToolField::new("start", FieldKind::Text, "tools.video.trim.field.start")
                    .placeholder("tools.video.trim.field.start.placeholder")
                    .hint("tools.video.trim.field.start.hint"),
                ToolField::new("end", FieldKind::Text, "tools.video.trim.field.end")
                    .placeholder("tools.video.trim.field.end.placeholder")
                    .hint("tools.video.trim.field.end.hint"),
                ToolField::new("copy", FieldKind::Bool, "tools.video.trim.field.copy")
                    .default_value("false"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.trim.field.output",
                )
                .hint("tools.video.trim.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let total = info
            .duration
            .ok_or_else(|| ToolError::invalid("no se pudo determinar la duración del vídeo"))?;
        let (start, end) = parse_range(input, total, false)?;
        let copy = bool_default(input, "copy", false);
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-recortado", None)?;
        let mut args = vec![
            "-ss".to_string(),
            format_time(start),
            "-t".to_string(),
            format_time(end - start),
            "-i".to_string(),
            path_text(&source),
        ];
        if copy {
            validate_copy(container, &info)?;
            args.extend(["-c".to_string(), "copy".to_string()]);
        } else {
            args.extend(["-vf".to_string(), EVEN_FILTER.to_string()]);
            push_reencode(&mut args, container, DEFAULT_CRF, DEFAULT_AUDIO_KBPS, &info)?;
        }
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            Some(end - start),
            &t("tools.video.trim.progress"),
            ctx,
        )?;
        let view = single_file_view(&output, file_detail(&output, Some(end - start), None));
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Dividir
// ---------------------------------------------------------------------------

struct Split;

impl Tool for Split {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.split", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.split.field.file",
                )
                .required(),
                ToolField::new(
                    "mode",
                    FieldKind::Choice(SPLIT_MODES),
                    "tools.video.split.field.mode",
                )
                .default_value("duration")
                .hint("tools.video.split.hint.mode"),
                ToolField::new(
                    "part_duration",
                    FieldKind::Text,
                    "tools.video.split.field.part_duration",
                )
                .default_value("00:00:10.000")
                .placeholder("tools.video.split.field.part_duration.placeholder")
                .hint("tools.video.split.field.part_duration.hint"),
                ToolField::new("cuts", FieldKind::Multiline, "tools.video.split.field.cuts")
                    .placeholder("tools.video.split.field.cuts.placeholder")
                    .hint("tools.video.split.field.cuts.hint"),
                ToolField::new("copy", FieldKind::Bool, "tools.video.split.field.copy")
                    .default_value("false"),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.video.split.field.output_folder",
                )
                .hint("tools.video.split.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let total = info
            .duration
            .ok_or_else(|| ToolError::invalid("no se pudo determinar la duración del vídeo"))?;
        let mode = input.choice("mode").unwrap_or("duration");
        let ranges = split_ranges(total, mode, input.text("part_duration"), input.text("cuts"))?;
        let copy = bool_default(input, "copy", false);
        let container = Container::from_path(&source).unwrap_or(Container::Mp4);
        if copy {
            validate_copy(container, &info)?;
        }
        let folder = resolve_output_folder(&source, input.text("output_folder"), "-partes");
        fs::create_dir_all(&folder).map_err(|error| {
            ToolError::failed(format!(
                "no se pudo crear la carpeta '{}': {error}",
                folder.display()
            ))
        })?;
        let stem = stem_of(&source)?;
        let digits = ranges.len().to_string().len().max(2);
        let mut files = Vec::new();
        for (index, (start, end)) in ranges.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let part = folder.join(format!(
                "{stem}-parte{:0digits$}.{}",
                index + 1,
                container.extension()
            ));
            let message = format!(
                "{} {}/{}",
                t("tools.video.split.progress"),
                index + 1,
                ranges.len()
            );
            let mut args = vec![
                "-ss".to_string(),
                format_time(*start),
                "-t".to_string(),
                format_time(end - start),
                "-i".to_string(),
                path_text(&source),
            ];
            if copy {
                args.extend(["-c".to_string(), "copy".to_string()]);
            } else {
                args.extend(["-vf".to_string(), EVEN_FILTER.to_string()]);
                push_reencode(&mut args, container, DEFAULT_CRF, DEFAULT_AUDIO_KBPS, &info)?;
            }
            args.push(path_text(&part));
            run_ffmpeg(&args, Some(end - start), &message, ctx)?;
            files.push(part);
        }
        let details = files
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let (start, end) = ranges[index];
                let note = format!("{} · {}", part_label(index + 1), range_label(start, end));
                video_detail(part, None, Some(&note))
            })
            .collect();
        let view = files_view(&files, details);
        let summary = format!("{}: {}", t("tools.video.split.out.parts"), files.len());
        Ok(ToolOutput::mixed(Some(summary), files, Some(folder)).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Unir
// ---------------------------------------------------------------------------

struct Concat;

impl Tool for Concat {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.concat", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "files",
                    FieldKind::Files(FILTER_VIDEO),
                    "tools.video.concat.field.files",
                )
                .required()
                .hint("tools.video.concat.field.files.hint"),
                ToolField::new("copy", FieldKind::Bool, "tools.video.concat.field.copy")
                    .default_value("true")
                    .hint("tools.video.concat.field.copy.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.concat.field.output",
                )
                .hint("tools.video.concat.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let files = super::collect_input_files(input, "files", "indica al menos dos vídeos")?;
        if files.len() < 2 {
            return Err(ToolError::invalid("indica al menos dos vídeos para unir"));
        }
        let mut infos = Vec::new();
        for file in &files {
            infos.push(load_video(file)?);
        }
        let total: f64 = infos.iter().filter_map(|info| info.duration).sum();
        let total_duration = infos
            .iter()
            .any(|info| info.duration.is_some())
            .then_some(total);
        let (output, container) =
            resolve_video_target(&files[0], input.text("output"), "-unido", None)?;
        let result_view = |output: &Path| {
            let out_info = inspect_output(output);
            let duration = output_duration(out_info.as_ref(), total_duration);
            let mut cards = vec![StatItem::new(
                t(JOINED_FILES_LABEL_KEY),
                files.len().to_string(),
            )];
            if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
                cards.push(item);
            }
            if let Some(item) = size_stat(output) {
                cards.push(item);
            }
            if let Some(item) = format_stat(output, codecs_of(out_info.as_ref())) {
                cards.push(item);
            }
            stats_view(duration_stat(duration), cards)
        };
        let copy = bool_default(input, "copy", true);
        let first = &infos[0];
        let same_streams = infos.iter().all(|info| streams_compatible(first, info));
        if copy && same_streams && validate_copy(container, first).is_ok() {
            let mut content = String::new();
            for file in &files {
                content.push_str(&format!("file '{}'\n", escape_concat_path(file)));
            }
            let list = write_temp_file("concat-video", "txt", &content)?;
            let args = vec![
                "-f".to_string(),
                "concat".to_string(),
                "-safe".to_string(),
                "0".to_string(),
                "-i".to_string(),
                path_text(&list),
                "-c".to_string(),
                "copy".to_string(),
                path_text(&output),
            ];
            let result = run_ffmpeg(&args, Some(total), &t("tools.video.concat.progress"), ctx);
            let _ = fs::remove_file(&list);
            result?;
            let view = result_view(&output);
            return Ok(ToolOutput::files(vec![output]).with_view(view));
        }
        let args = concat_filter_args(&files, &infos, container, &output)?;
        run_ffmpeg(&args, Some(total), &t("tools.video.concat.progress"), ctx)?;
        let view = result_view(&output);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

fn streams_compatible(first: &MediaInfo, other: &MediaInfo) -> bool {
    let (Some(a), Some(b)) = (&first.video, &other.video) else {
        return false;
    };
    if a.codec != b.codec || a.width != b.width || a.height != b.height {
        return false;
    }
    match (&first.audio, &other.audio) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.codec == b.codec && a.channels == b.channels && a.sample_rate == b.sample_rate
        }
        _ => false,
    }
}

/// Argumentos de unión con recodificación y `filter_complex` (escala, pad y audio común).
fn concat_filter_args(
    files: &[PathBuf],
    infos: &[MediaInfo],
    container: Container,
    output: &Path,
) -> Result<Vec<String>, ToolError> {
    let count = files.len();
    let first_video = infos[0]
        .video
        .as_ref()
        .ok_or_else(|| ToolError::invalid("el primer archivo no tiene vídeo"))?;
    let width = first_video.width.max(2) & !1;
    let height = first_video.height.max(2) & !1;
    let any_audio = infos.iter().any(|info| info.audio.is_some());
    let mut args: Vec<String> = Vec::new();
    for file in files {
        args.extend(["-i".to_string(), path_text(file)]);
    }
    let mut silent_indices = Vec::new();
    if any_audio {
        for info in infos {
            if info.audio.is_none() {
                let duration = info.duration.unwrap_or(1.0);
                args.extend([
                    "-f".to_string(),
                    "lavfi".to_string(),
                    "-t".to_string(),
                    format_time(duration),
                    "-i".to_string(),
                    "anullsrc=r=44100:cl=stereo".to_string(),
                ]);
                silent_indices.push(count + silent_indices.len());
            }
        }
    }
    let mut chains: Vec<String> = Vec::new();
    for index in 0..count {
        chains.push(format!(
            "[{index}:v:0]scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p[v{index}]"
        ));
    }
    if any_audio {
        let mut silent_iter = silent_indices.iter();
        for (index, info) in infos.iter().enumerate() {
            let source = if info.audio.is_some() {
                index
            } else {
                *silent_iter.next().unwrap_or(&index)
            };
            chains.push(format!(
                "[{source}:a:0]aresample=44100,aformat=sample_fmts=fltp:channel_layouts=stereo[a{index}]"
            ));
        }
    }
    let inputs: String = if any_audio {
        (0..count).map(|i| format!("[v{i}][a{i}]")).collect()
    } else {
        (0..count).map(|i| format!("[v{i}]")).collect()
    };
    let outputs = if any_audio { "[vout][aout]" } else { "[vout]" };
    let filter = format!(
        "{};{inputs}concat=n={count}:v=1:a={}:{outputs}",
        chains.join(";"),
        u8::from(any_audio)
    );
    args.extend([
        "-filter_complex".to_string(),
        filter,
        "-map".to_string(),
        "[vout]".to_string(),
    ]);
    if any_audio {
        args.extend(["-map".to_string(), "[aout]".to_string()]);
    }
    push_video_encode(
        &mut args,
        container,
        VideoCodec::Auto,
        DEFAULT_CRF,
        Some(&infos[0]),
    )?;
    if any_audio {
        push_audio_encode(&mut args, container, AudioCodec::Auto, DEFAULT_AUDIO_KBPS)?;
    } else {
        args.push("-an".to_string());
    }
    args.push(path_text(output));
    Ok(args)
}

// ---------------------------------------------------------------------------
// Extraer audio
// ---------------------------------------------------------------------------

struct ExtractAudio;

impl Tool for ExtractAudio {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.extract_audio", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.extract_audio.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(EXTRACT_FORMATS),
                    "tools.video.extract_audio.field.format",
                )
                .default_value("mp3"),
                ToolField::new(
                    "quality",
                    FieldKind::Choice(EXTRACT_QUALITIES),
                    "tools.video.extract_audio.field.quality",
                )
                .default_value("normal")
                .hint("tools.video.extract_audio.field.quality.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO_OUT),
                    "tools.video.extract_audio.field.output",
                )
                .hint("tools.video.extract_audio.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_audio_track(&source)?;
        let format = AudioFormat::parse(input.choice("format").unwrap_or("mp3"))?;
        let bitrate = match input.choice("quality").unwrap_or("normal") {
            "low" => 128,
            "normal" => 192,
            "high" => 256,
            other => {
                return Err(ToolError::invalid(format!(
                    "calidad no válida: {other} (usa low, normal o high)"
                )));
            }
        };
        let (output, _) =
            resolve_audio_target(&source, input.text("output"), "-audio", Some(format))?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vn".to_string(),
            "-map".to_string(),
            "0:a:0".to_string(),
        ];
        super::codec::push_audio_format(&mut args, format, bitrate);
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.video.extract_audio.progress"),
            ctx,
        )?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let mut cards = Vec::new();
        let kbps = if format.codec().is_lossy() {
            Some(u64::from(bitrate))
        } else {
            average_bitrate_kbps(&output, duration)
        };
        if let Some(kbps) = kbps {
            cards.push(bitrate_stat(kbps));
        }
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, None) {
            cards.push(item);
        }
        let view = stats_view(duration_stat(duration), cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Cambiar resolución (ancho/alto exactos)
// ---------------------------------------------------------------------------

struct Resize;

impl Tool for Resize {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.resize", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.resize.field.file",
                )
                .required(),
                ToolField::new(
                    "width",
                    FieldKind::Integer,
                    "tools.video.resize.field.width",
                )
                .placeholder("tools.video.resize.field.width.placeholder")
                .hint("tools.video.resize.hint.width"),
                ToolField::new(
                    "height",
                    FieldKind::Integer,
                    "tools.video.resize.field.height",
                )
                .placeholder("tools.video.resize.field.height.placeholder")
                .hint("tools.video.resize.hint.height"),
                ToolField::new(
                    "keep_aspect",
                    FieldKind::Bool,
                    "tools.video.resize.field.keep_aspect",
                )
                .default_value("true")
                .hint("tools.video.resize.field.keep_aspect.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.resize.field.output",
                )
                .hint("tools.video.resize.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let width = optional_dimension(input, "width")?;
        let height = optional_dimension(input, "height")?;
        if width.is_none() && height.is_none() {
            return Err(ToolError::invalid("indica el ancho, el alto o ambos"));
        }
        let keep_aspect = bool_default(input, "keep_aspect", true);
        let filter = match (width, height, keep_aspect) {
            (Some(w), Some(h), true) => format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,scale=trunc(iw/2)*2:trunc(ih/2)*2"
            ),
            (Some(w), Some(h), false) => {
                format!("scale=trunc({w}/2)*2:trunc({h}/2)*2:flags=lanczos")
            }
            (Some(w), None, _) => {
                format!("scale=trunc({w}/2)*2:-2:flags=lanczos")
            }
            (None, Some(h), _) => {
                format!("scale=-2:trunc({h}/2)*2:flags=lanczos")
            }
            (None, None, _) => unreachable!(),
        };
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-redimensionado", None)?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            filter,
        ];
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        push_passthrough_audio(&mut args, container, DEFAULT_AUDIO_KBPS, &info)?;
        args.push(path_text(&output));
        run_ffmpeg(&args, info.duration, &t("tools.video.resize.progress"), ctx)?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let resolution = resolution_of(out_info.as_ref()).unwrap_or_else(|| "—".to_string());
        let hero = StatItem::new(t("tools.video.probe.out.resolution"), resolution);
        let mut cards = vec![duration_stat(duration)];
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

fn optional_dimension(input: &ToolInput, key: &str) -> Result<Option<u32>, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let value = input.integer(key)?;
    if !(16..=16384).contains(&value) {
        return Err(ToolError::invalid(
            "las dimensiones deben estar entre 16 y 16384 píxeles",
        ));
    }
    Ok(Some(value as u32))
}

// ---------------------------------------------------------------------------
// Rotar
// ---------------------------------------------------------------------------

struct Rotate;

impl Tool for Rotate {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.rotate", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.rotate.field.file",
                )
                .required(),
                ToolField::new(
                    "angle",
                    FieldKind::Choice(ROTATE_ANGLES),
                    "tools.video.rotate.field.angle",
                )
                .default_value("90"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.rotate.field.output",
                )
                .hint("tools.video.rotate.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let angle = input.choice("angle").unwrap_or("90");
        let filter = match angle {
            "90" => "transpose=1,scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
            "180" => "hflip,vflip,scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
            "270" => "transpose=2,scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
            other => {
                return Err(ToolError::invalid(format!(
                    "ángulo no válido: {other} (usa 90, 180 o 270)"
                )));
            }
        };
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-rotado", None)?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            filter.to_string(),
        ];
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        push_passthrough_audio(&mut args, container, DEFAULT_AUDIO_KBPS, &info)?;
        args.push(path_text(&output));
        run_ffmpeg(&args, info.duration, &t("tools.video.rotate.progress"), ctx)?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let hero = StatItem::new(t("tools.video.rotate.field.angle"), format!("{angle}°"));
        let mut cards = Vec::new();
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        cards.push(duration_stat(duration));
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Voltear
// ---------------------------------------------------------------------------

struct Flip;

impl Tool for Flip {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.flip", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.flip.field.file",
                )
                .required(),
                ToolField::new(
                    "direction",
                    FieldKind::Choice(FLIP_DIRECTIONS),
                    "tools.video.flip.field.direction",
                )
                .default_value("horizontal"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.flip.field.output",
                )
                .hint("tools.video.flip.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let direction = input.choice("direction").unwrap_or("horizontal");
        let filter = match direction {
            "horizontal" => "hflip,scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
            "vertical" => "vflip,scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
            other => {
                return Err(ToolError::invalid(format!(
                    "dirección no válida: {other} (usa horizontal o vertical)"
                )));
            }
        };
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-volteado", None)?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            filter.to_string(),
        ];
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        push_passthrough_audio(&mut args, container, DEFAULT_AUDIO_KBPS, &info)?;
        args.push(path_text(&output));
        run_ffmpeg(&args, info.duration, &t("tools.video.flip.progress"), ctx)?;
        let direction_label = if direction == "vertical" {
            t("tools.video.flip.opt.vertical")
        } else {
            t("tools.video.flip.opt.horizontal")
        };
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let hero = StatItem::new(t("tools.video.flip.field.direction"), direction_label);
        let mut cards = Vec::new();
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        cards.push(duration_stat(duration));
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// GIF a vídeo
// ---------------------------------------------------------------------------

struct GifToVideo;

impl Tool for GifToVideo {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.gif_to_video", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_GIF),
                    "tools.video.gif_to_video.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(GIF_VIDEO_FORMATS),
                    "tools.video.gif_to_video.field.format",
                )
                .default_value("mp4"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.gif_to_video.field.output",
                )
                .hint("tools.video.gif_to_video.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un GIF")?;
        validate_input_file(&source)?;
        let info = probe(&source)?;
        if !info.has_video() {
            return Err(ToolError::invalid(format!(
                "'{}' no es un GIF con imagen",
                source.display()
            )));
        }
        let container = match input.choice("format").unwrap_or("mp4") {
            "mp4" => Container::Mp4,
            "webm" => Container::Webm,
            other => {
                return Err(ToolError::invalid(format!(
                    "formato de salida no válido: {other} (usa mp4 o webm)"
                )));
            }
        };
        let (output, _) =
            resolve_video_target(&source, input.text("output"), "-gif", Some(container))?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-an".to_string(),
            "-vf".to_string(),
            EVEN_FILTER.to_string(),
        ];
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.video.gif_to_video.progress"),
            ctx,
        )?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let mut cards = Vec::new();
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(duration_stat(duration), cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Vídeo a GIF
// ---------------------------------------------------------------------------

struct ToGif;

impl Tool for ToGif {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.to_gif", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.to_gif.field.file",
                )
                .required(),
                ToolField::new("fps", FieldKind::Number, "tools.video.to_gif.field.fps")
                    .default_value("12")
                    .hint("tools.video.to_gif.field.fps.hint"),
                ToolField::new(
                    "width",
                    FieldKind::Integer,
                    "tools.video.to_gif.field.width",
                )
                .default_value("480")
                .hint("tools.video.to_gif.field.width.hint"),
                ToolField::new("start", FieldKind::Text, "tools.video.to_gif.field.start")
                    .placeholder("tools.video.to_gif.field.start.placeholder")
                    .hint("tools.video.to_gif.field.start.hint"),
                ToolField::new("end", FieldKind::Text, "tools.video.to_gif.field.end")
                    .placeholder("tools.video.to_gif.field.end.placeholder")
                    .hint("tools.video.to_gif.field.end.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_GIF),
                    "tools.video.to_gif.field.output",
                )
                .hint("tools.video.to_gif.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let total = info
            .duration
            .ok_or_else(|| ToolError::invalid("no se pudo determinar la duración del vídeo"))?;
        let fps = optional_number(
            input,
            "fps",
            12.0,
            1.0,
            50.0,
            "los fotogramas por segundo deben estar entre 1 y 50",
        )?;
        let width = optional_integer(
            input,
            "width",
            480,
            16,
            1920,
            "el ancho debe estar entre 16 y 1920 píxeles",
        )?;
        let (start, end) = parse_range(input, total, false)?;
        let span = end - start;
        let output = resolve_output(&source, input.text("output"), "gif", "-gif")?;
        if let Some(ext) = output.extension().and_then(|ext| ext.to_str())
            && !ext.eq_ignore_ascii_case("gif")
        {
            return Err(ToolError::invalid(
                "la extensión del archivo de salida debe ser .gif",
            ));
        }
        let palette = temp_path("paleta", "png");
        let base_filter = format!("fps={},scale={width}:-1:flags=lanczos", compact_number(fps));
        let pass1 = vec![
            "-ss".to_string(),
            format_time(start),
            "-t".to_string(),
            format_time(span),
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            format!("{base_filter},palettegen=stats_mode=diff"),
            "-frames:v".to_string(),
            "1".to_string(),
            "-update".to_string(),
            "1".to_string(),
            path_text(&palette),
        ];
        if let Err(error) = run_ffmpeg(
            &pass1,
            Some(span),
            &t("tools.video.to_gif.progress.palette"),
            ctx,
        ) {
            let _ = fs::remove_file(&palette);
            return Err(error);
        }
        let pass2 = vec![
            "-ss".to_string(),
            format_time(start),
            "-t".to_string(),
            format_time(span),
            "-i".to_string(),
            path_text(&source),
            "-i".to_string(),
            path_text(&palette),
            "-lavfi".to_string(),
            format!("{base_filter}[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=4"),
            "-an".to_string(),
            path_text(&output),
        ];
        let result = run_ffmpeg(&pass2, Some(span), &t("tools.video.to_gif.progress"), ctx);
        let _ = fs::remove_file(&palette);
        result?;
        let view = single_file_view(&output, file_detail(&output, Some(span), None));
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Generador de GIF
// ---------------------------------------------------------------------------

struct MakeGif;

impl Tool for MakeGif {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.make_gif", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "files",
                    FieldKind::Files(FILTER_GIF_FILES),
                    "tools.video.make_gif.field.files",
                )
                .required()
                .hint("tools.video.make_gif.field.files.hint"),
                ToolField::new(
                    "frame_ms",
                    FieldKind::Integer,
                    "tools.video.make_gif.field.frame_ms",
                )
                .default_value("200")
                .hint("tools.video.make_gif.hint.frame_ms"),
                ToolField::new(
                    "width",
                    FieldKind::Integer,
                    "tools.video.make_gif.field.width",
                )
                .default_value("480")
                .hint("tools.video.make_gif.field.width.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_GIF),
                    "tools.video.make_gif.field.output",
                )
                .hint("tools.video.make_gif.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let files = super::collect_input_files(input, "files", "indica imágenes o un vídeo")?;
        let frame_ms = optional_integer(
            input,
            "frame_ms",
            200,
            20,
            10_000,
            "la duración por fotograma debe estar entre 20 y 10000 ms",
        )?;
        let width = optional_integer(
            input,
            "width",
            480,
            16,
            1920,
            "el ancho debe estar entre 16 y 1920 píxeles",
        )?;
        let output = resolve_output(&files[0], input.text("output"), "gif", "-animado")?;
        if let Some(ext) = output.extension().and_then(|ext| ext.to_str())
            && !ext.eq_ignore_ascii_case("gif")
        {
            return Err(ToolError::invalid(
                "la extensión del archivo de salida debe ser .gif",
            ));
        }
        let fps = 1000.0 / frame_ms as f64;
        let filter = format!(
            "fps={},scale={width}:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse",
            compact_number(fps)
        );
        let single_video = files.len() == 1 && is_video_extension(&files[0]);
        if single_video {
            let info = load_video(&files[0])?;
            let args = vec![
                "-i".to_string(),
                path_text(&files[0]),
                "-an".to_string(),
                "-vf".to_string(),
                filter,
                path_text(&output),
            ];
            run_ffmpeg(
                &args,
                info.duration,
                &t("tools.video.make_gif.progress"),
                ctx,
            )?;
            let view = gif_stats_view(&output, info.duration);
            return Ok(ToolOutput::files(vec![output]).with_view(view));
        }
        let mut content = String::new();
        let seconds = frame_ms as f64 / 1000.0;
        for file in &files {
            content.push_str(&format!(
                "file '{}'\nduration {}\n",
                escape_concat_path(file),
                compact_number(seconds)
            ));
        }
        let list = write_temp_file("gif-lista", "txt", &content)?;
        let args = vec![
            "-f".to_string(),
            "concat".to_string(),
            "-safe".to_string(),
            "0".to_string(),
            "-i".to_string(),
            path_text(&list),
            "-an".to_string(),
            "-vf".to_string(),
            filter,
            path_text(&output),
        ];
        let duration = Some(files.len() as f64 * seconds);
        let result = run_ffmpeg(&args, duration, &t("tools.video.make_gif.progress"), ctx);
        let _ = fs::remove_file(&list);
        result?;
        let view = gif_stats_view(&output, duration);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

fn is_video_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "gif"
            )
        })
}

// ---------------------------------------------------------------------------
// Escalar por porcentaje
// ---------------------------------------------------------------------------

struct Scale;

impl Tool for Scale {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.scale", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.scale.field.file",
                )
                .required(),
                ToolField::new(
                    "percent",
                    FieldKind::Number,
                    "tools.video.scale.field.percent",
                )
                .required()
                .placeholder("tools.video.scale.field.percent.placeholder")
                .hint("tools.video.scale.hint.percent"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.scale.field.output",
                )
                .hint("tools.video.scale.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let percent = input.number("percent")?;
        if !(1.0..=400.0).contains(&percent) {
            return Err(ToolError::invalid(
                "el porcentaje de escala debe estar entre 1 y 400",
            ));
        }
        let factor = percent / 100.0;
        let video = info
            .video
            .as_ref()
            .ok_or_else(|| ToolError::invalid("el archivo no tiene pista de vídeo"))?;
        let even = |value: u32| -> u32 {
            (((f64::from(value.max(2)) * factor) / 2.0).floor() as u32).max(1) * 2
        };
        let width = even(video.width);
        let height = even(video.height);
        let filter = format!("scale={width}:{height}:flags=lanczos,format=yuv420p");
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-escalado", None)?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            filter,
        ];
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        push_passthrough_audio(&mut args, container, DEFAULT_AUDIO_KBPS, &info)?;
        args.push(path_text(&output));
        run_ffmpeg(&args, info.duration, &t("tools.video.scale.progress"), ctx)?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let resolution =
            resolution_of(out_info.as_ref()).unwrap_or_else(|| resolution_label(width, height));
        let hero = StatItem::new(t("tools.video.probe.out.resolution"), resolution)
            .detail(format!("{} %", compact_number(percent)));
        let mut cards = vec![duration_stat(duration)];
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Quitar audio
// ---------------------------------------------------------------------------

struct RemoveAudio;

impl Tool for RemoveAudio {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.remove_audio", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.remove_audio.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.remove_audio.field.output",
                )
                .hint("tools.video.remove_audio.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-sin-audio", None)?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            EVEN_FILTER.to_string(),
            "-an".to_string(),
        ];
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.video.remove_audio.progress"),
            ctx,
        )?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let hero = duration_stat(duration).detail(t("tools.video.probe.out.no_audio"));
        let mut cards = Vec::new();
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, video_codec_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Quitar metadatos
// ---------------------------------------------------------------------------

struct StripMetadata;

impl Tool for StripMetadata {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.strip_metadata", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.strip_metadata.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.strip_metadata.field.output",
                )
                .hint("tools.video.strip_metadata.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let (output, _) =
            resolve_video_target(&source, input.text("output"), "-sin-metadatos", None)?;
        // Solo pistas de vídeo, audio y subtítulos: fuera carátulas, adjuntos y capítulos.
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-map".to_string(),
            "0:v?".to_string(),
            "-map".to_string(),
            "0:a?".to_string(),
            "-map".to_string(),
            "0:s?".to_string(),
            "-map_metadata".to_string(),
            "-1".to_string(),
            "-map_chapters".to_string(),
            "-1".to_string(),
            "-c".to_string(),
            "copy".to_string(),
        ];
        args.push(path_text(&output));
        let message = t("tools.video.strip_metadata.progress");
        if let Err(error) = run_ffmpeg(&args, info.duration, &message, ctx) {
            let _ = fs::remove_file(&output);
            return Err(error);
        }
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), info.duration);
        let view = single_file_view(&output, video_detail(&output, duration, None));
        let text = format!(
            "{}: {}",
            t("tools.video.strip_metadata.out.saved"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Añadir o reemplazar audio
// ---------------------------------------------------------------------------

struct AddAudio;

impl Tool for AddAudio {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.add_audio", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "video",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.add_audio.field.video",
                )
                .required(),
                ToolField::new(
                    "audio",
                    FieldKind::File(super::FILTER_AUDIO),
                    "tools.video.add_audio.field.audio",
                )
                .required(),
                ToolField::new(
                    "mode",
                    FieldKind::Choice(ADD_AUDIO_MODES),
                    "tools.video.add_audio.field.mode",
                )
                .default_value("replace")
                .hint("tools.video.add_audio.hint.mode"),
                ToolField::new(
                    "audio_codec",
                    FieldKind::Choice(ADD_AUDIO_CODECS),
                    "tools.video.add_audio.field.audio_codec",
                )
                .default_value("auto")
                .hint("tools.video.add_audio.field.audio_codec.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.add_audio.field.output",
                )
                .hint("tools.video.add_audio.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let video_path = required_path(input, "video", "selecciona un vídeo")?;
        let audio_path = required_path(input, "audio", "selecciona un archivo de audio")?;
        let video_info = load_video(&video_path)?;
        let audio_info = load_audio_track(&audio_path)?;
        let audio_stream = audio_info
            .audio
            .as_ref()
            .ok_or_else(|| ToolError::invalid("el archivo de audio no tiene pista utilizable"))?;
        let mode = input.choice("mode").unwrap_or("replace");
        if !matches!(mode, "replace" | "mix") {
            return Err(ToolError::invalid(format!(
                "modo no válido: {mode} (usa replace o mix)"
            )));
        }
        let codec = match input.choice("audio_codec").unwrap_or("auto") {
            "auto" => "auto",
            "copy" => "copy",
            other => {
                return Err(ToolError::invalid(format!(
                    "códec de audio no válido: {other} (usa auto o copy)"
                )));
            }
        };
        let (output, container) =
            resolve_video_target(&video_path, input.text("output"), "-con-audio", None)?;
        let video_stream = video_info
            .video
            .as_ref()
            .ok_or_else(|| ToolError::invalid("el vídeo no tiene pista de vídeo"))?;
        if !container.supports_video_copy(&video_stream.codec) {
            return Err(ToolError::invalid(format!(
                "el contenedor {} no admite copiar el vídeo {}; elige el mismo formato del vídeo",
                container.label(),
                video_stream.codec
            )));
        }
        let mut args = vec![
            "-i".to_string(),
            path_text(&video_path),
            "-i".to_string(),
            path_text(&audio_path),
            "-c:v".to_string(),
            "copy".to_string(),
        ];
        if mode == "replace" {
            args.extend([
                "-map".to_string(),
                "0:v:0".to_string(),
                "-map".to_string(),
                "1:a:0".to_string(),
            ]);
            if codec == "copy" {
                if !container.supports_audio_copy(&audio_stream.codec) {
                    return Err(ToolError::invalid(format!(
                        "el contenedor {} no admite copiar audio {}; elige recodificar (auto)",
                        container.label(),
                        audio_stream.codec
                    )));
                }
                args.extend(["-c:a".to_string(), "copy".to_string()]);
            } else {
                push_audio_encode(
                    &mut args,
                    container,
                    container.default_audio(),
                    DEFAULT_AUDIO_KBPS,
                )?;
            }
        } else {
            if !video_info.has_audio() {
                return Err(ToolError::invalid(
                    "el vídeo no tiene audio para mezclar; usa el modo replace",
                ));
            }
            if codec == "copy" {
                return Err(ToolError::invalid(
                    "para mezclar audio hay que recodificar; usa auto en el códec",
                ));
            }
            args.extend([
                "-filter_complex".to_string(),
                "[0:a:0][1:a:0]amix=inputs=2:duration=first:dropout_transition=2[aout]".to_string(),
                "-map".to_string(),
                "0:v:0".to_string(),
                "-map".to_string(),
                "[aout]".to_string(),
            ]);
            push_audio_encode(
                &mut args,
                container,
                container.default_audio(),
                DEFAULT_AUDIO_KBPS,
            )?;
        }
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            video_info.duration,
            &t("tools.video.add_audio.progress"),
            ctx,
        )?;
        let out_info = inspect_output(&output);
        let duration = output_duration(out_info.as_ref(), video_info.duration);
        let mut cards = Vec::new();
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        if let Some(codec) = audio_codec_of(out_info.as_ref()) {
            cards.push(StatItem::new(t("tools.video.probe.out.audio_codec"), codec));
        }
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, video_codec_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(duration_stat(duration), cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Velocidad
// ---------------------------------------------------------------------------

struct Speed;

impl Tool for Speed {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("video.speed", VIDEO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_VIDEO),
                    "tools.video.speed.field.file",
                )
                .required(),
                ToolField::new("speed", FieldKind::Number, "tools.video.speed.field.speed")
                    .required()
                    .placeholder("tools.video.speed.field.speed.placeholder")
                    .hint("tools.video.speed.field.speed.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_VIDEO),
                    "tools.video.speed.field.output",
                )
                .hint("tools.video.speed.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un vídeo")?;
        let info = load_video(&source)?;
        let speed = input.number("speed")?;
        if !(0.25..=4.0).contains(&speed) {
            return Err(ToolError::invalid("la velocidad debe estar entre 0.25 y 4"));
        }
        let (output, container) =
            resolve_video_target(&source, input.text("output"), "-velocidad", None)?;
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-vf".to_string(),
            setpts_filter(speed),
        ];
        if info.has_audio() {
            args.extend(["-af".to_string(), atempo_filter(speed)]);
        }
        push_video_encode(
            &mut args,
            container,
            container.default_video(),
            DEFAULT_CRF,
            Some(&info),
        )?;
        if info.has_audio() {
            push_audio_encode(
                &mut args,
                container,
                container.default_audio(),
                DEFAULT_AUDIO_KBPS,
            )?;
        } else {
            args.push("-an".to_string());
        }
        args.push(path_text(&output));
        let duration = info.duration.map(|value| value / speed);
        run_ffmpeg(&args, duration, &t("tools.video.speed.progress"), ctx)?;
        let out_info = inspect_output(&output);
        let hero = StatItem::new(t("tools.video.speed.field.speed"), speed_label(speed));
        let mut cards = vec![duration_stat(duration)];
        if let Some(item) = resolution_stat(resolution_of(out_info.as_ref())) {
            cards.push(item);
        }
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output, codecs_of(out_info.as_ref())) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Sondear (detector de duración, resolución y códec)
// ---------------------------------------------------------------------------

struct Probe;

impl Tool for Probe {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!(
            "video.probe",
            VIDEO_CATEGORIES,
            || {
                vec![
                    ToolField::new(
                        "file",
                        FieldKind::File(PROBE_FILTERS),
                        "tools.video.probe.field.file",
                    )
                    .required(),
                ]
            },
            RunMode::Instant
        )
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo multimedia")?;
        validate_input_file(&source)?;
        let info = probe(&source)?;
        let text = format_probe(&info, &source);
        Ok(ToolOutput::text(&text).with_view(probe_view(&info, &source)))
    }
}

fn format_bitrate(bits_per_second: u64) -> String {
    format!("{} kb/s", (bits_per_second + 500) / 1000)
}

fn format_fps(fps: f64) -> String {
    compact_number((fps * 1000.0).round() / 1000.0)
}

/// Contenedor legible con su nombre largo entre paréntesis si ffprobe lo dio.
fn container_text(info: &MediaInfo) -> String {
    match (&info.container_long, info.container.is_empty()) {
        (Some(long), false) if !long.is_empty() => format!("{} ({long})", info.container),
        (_, false) => info.container.clone(),
        _ => t("tools.video.probe.out.unknown"),
    }
}

/// Duración legible con segundos exactos entre paréntesis: "00:00:02.000 (2 s)".
fn duration_text(duration: f64) -> String {
    let seconds = compact_number((duration * 1000.0).round() / 1000.0);
    format!("{} ({seconds} s)", format_time(duration))
}

/// Códec de vídeo con su bitrate si ffprobe lo dio: "h264 (80 kb/s)".
fn video_codec_text(codec: &str, bit_rate: Option<u64>) -> String {
    match bit_rate {
        Some(rate) => format!("{codec} ({})", format_bitrate(rate)),
        None => codec.to_string(),
    }
}

/// Códec de audio con su bitrate si ffprobe lo dio: "aac (96 kb/s)".
fn audio_codec_text(codec: &str, bit_rate: Option<u64>) -> String {
    match bit_rate {
        Some(rate) => format!("{codec} ({})", format_bitrate(rate)),
        None => codec.to_string(),
    }
}

/// Texto legible con la ficha técnica del archivo.
pub(super) fn format_probe(info: &MediaInfo, path: &Path) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "{}: {}",
        t("tools.video.probe.out.file"),
        path_text(path)
    ));
    lines.push(format!(
        "{}: {}",
        t("tools.video.probe.out.container"),
        container_text(info)
    ));
    if let Some(duration) = info.duration {
        lines.push(format!(
            "{}: {}",
            t("tools.video.probe.out.duration"),
            duration_text(duration)
        ));
    }
    match &info.video {
        Some(video) => {
            lines.push(format!(
                "{}: {}x{}",
                t("tools.video.probe.out.resolution"),
                video.width,
                video.height
            ));
            if let Some(fps) = video.fps {
                lines.push(format!(
                    "{}: {}",
                    t("tools.video.probe.out.fps"),
                    format_fps(fps)
                ));
            }
            lines.push(format!(
                "{}: {}",
                t("tools.video.probe.out.video_codec"),
                video_codec_text(&video.codec, video.bit_rate)
            ));
        }
        None => lines.push(format!(
            "{}: {}",
            t("tools.video.probe.out.video_codec"),
            t("tools.video.probe.out.no_video")
        )),
    }
    match &info.audio {
        Some(audio) => {
            let mut details = Vec::new();
            if audio.channels > 0 {
                details.push(format!(
                    "{}: {}",
                    t("tools.video.probe.out.channels"),
                    audio.channels
                ));
            }
            if let Some(rate) = audio.sample_rate {
                details.push(format!(
                    "{}: {rate} Hz",
                    t("tools.video.probe.out.sample_rate")
                ));
            }
            if let Some(rate) = audio.bit_rate {
                details.push(format_bitrate(rate));
            }
            let detail = if details.is_empty() {
                String::new()
            } else {
                format!(" ({})", details.join(", "))
            };
            lines.push(format!(
                "{}: {}{detail}",
                t("tools.video.probe.out.audio_codec"),
                audio.codec
            ));
        }
        None => lines.push(format!(
            "{}: {}",
            t("tools.video.probe.out.audio_codec"),
            t("tools.video.probe.out.no_audio")
        )),
    }
    if let Some(rate) = info.bit_rate {
        lines.push(format!(
            "{}: {}",
            t("tools.video.probe.out.bitrate"),
            format_bitrate(rate)
        ));
    }
    lines.join("\n")
}

/// Vista agrupada (General, Vídeo y Audio) con los mismos datos que el texto del sondeo.
pub(crate) fn probe_view(info: &MediaInfo, path: &Path) -> ResultView {
    let mut general = vec![
        KeyValueRow::new(t("tools.video.probe.out.file"), path_text(path)).mono(),
        KeyValueRow::new(t("tools.video.probe.out.container"), container_text(info)),
    ];
    if let Some(duration) = info.duration {
        general.push(
            KeyValueRow::new(t("tools.video.probe.out.duration"), duration_text(duration)).mono(),
        );
    }
    if let Some(rate) = info.bit_rate {
        general.push(
            KeyValueRow::new(t("tools.video.probe.out.bitrate"), format_bitrate(rate)).mono(),
        );
    }
    let video = match &info.video {
        Some(video) => {
            let mut rows = vec![
                KeyValueRow::new(
                    t("tools.video.probe.out.resolution"),
                    format!("{}x{}", video.width, video.height),
                )
                .mono(),
            ];
            if let Some(fps) = video.fps {
                rows.push(KeyValueRow::new(t("tools.video.probe.out.fps"), format_fps(fps)).mono());
            }
            rows.push(
                KeyValueRow::new(
                    t("tools.video.probe.out.video_codec"),
                    video_codec_text(&video.codec, video.bit_rate),
                )
                .mono(),
            );
            rows
        }
        None => vec![KeyValueRow::new(
            t("tools.video.probe.out.video_codec"),
            t("tools.video.probe.out.no_video"),
        )],
    };
    let audio = match &info.audio {
        Some(audio) => {
            let mut rows = vec![
                KeyValueRow::new(
                    t("tools.video.probe.out.audio_codec"),
                    audio_codec_text(&audio.codec, audio.bit_rate),
                )
                .mono(),
            ];
            if audio.channels > 0 {
                rows.push(
                    KeyValueRow::new(
                        t("tools.video.probe.out.channels"),
                        audio.channels.to_string(),
                    )
                    .mono(),
                );
            }
            if let Some(rate) = audio.sample_rate {
                rows.push(
                    KeyValueRow::new(t("tools.video.probe.out.sample_rate"), format!("{rate} Hz"))
                        .mono(),
                );
            }
            rows
        }
        None => vec![KeyValueRow::new(
            t("tools.video.probe.out.audio_codec"),
            t("tools.video.probe.out.no_audio"),
        )],
    };
    ResultView::KeyValues(KeyValuesView {
        groups: vec![
            KeyValueGroup {
                title: t("tools.media.view.general"),
                rows: general,
            },
            KeyValueGroup {
                title: t("tools.category.video"),
                rows: video,
            },
            KeyValueGroup {
                title: t("tools.category.audio"),
                rows: audio,
            },
        ],
    })
}

//! Herramientas de audio (`audio.*`): conversión, corte, unión, canales, volumen, etc.

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::{ResultView, StatItem, StatsView};
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;

use super::codec::{AudioFormat, DEFAULT_AUDIO_KBPS, push_audio_format};
use super::ffmpeg::{
    MediaInfo, atempo_filter, compact_number, format_time, loudnorm_filter, parse_loudnorm_json,
    parse_max_volume, parse_volume, peak_gain_db, probe, run_ffmpeg, run_ffmpeg_capture,
    split_ranges, write_temp_file,
};
use super::{
    AUDIO_CATEGORIES, FILTER_AUDIO, FILTER_AUDIO_OUT, bool_default, channels_label,
    collect_input_files, descriptor, file_detail, files_view, format_label, parse_range,
    part_label, path_text, required_path, resolve_output, resolve_output_folder, short_duration,
    single_file_view, speed_label, stem_of, validate_input_file, volume_label,
};

/// Etiqueta reutilizada de Compress para el tamaño del archivo generado.
const SIZE_LABEL_KEY: &str = "tools.image.compress.out.after";
/// Etiqueta reutilizada del unidor de archivos para el recuento de pistas.
const JOINED_FILES_LABEL_KEY: &str = "tools.files.join.out.files";

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Convert),
        Box::new(Trim),
        Box::new(Concat),
        Box::new(Split),
        Box::new(Channels),
        Box::new(Volume),
        Box::new(Normalize),
        Box::new(Speed),
        Box::new(ConvertChannels),
        Box::new(StripMetadata),
    ]
}

// ---------------------------------------------------------------------------
// Opciones de los campos Choice
// ---------------------------------------------------------------------------

const CONVERT_FORMATS: &[Choice] = &[
    Choice {
        value: "mp3",
        label_key: "tools.audio.convert.opt.mp3",
    },
    Choice {
        value: "wav",
        label_key: "tools.audio.convert.opt.wav",
    },
    Choice {
        value: "flac",
        label_key: "tools.audio.convert.opt.flac",
    },
    Choice {
        value: "m4a",
        label_key: "tools.audio.convert.opt.m4a",
    },
    Choice {
        value: "ogg",
        label_key: "tools.audio.convert.opt.ogg",
    },
    Choice {
        value: "aac",
        label_key: "tools.audio.convert.opt.aac",
    },
];

const CONVERT_BITRATES: &[Choice] = &[
    Choice {
        value: "128",
        label_key: "tools.audio.convert.opt.128",
    },
    Choice {
        value: "192",
        label_key: "tools.audio.convert.opt.192",
    },
    Choice {
        value: "256",
        label_key: "tools.audio.convert.opt.256",
    },
    Choice {
        value: "320",
        label_key: "tools.audio.convert.opt.320",
    },
];

const SPLIT_MODES: &[Choice] = &[
    Choice {
        value: "duration",
        label_key: "tools.audio.split.opt.duration",
    },
    Choice {
        value: "cuts",
        label_key: "tools.audio.split.opt.cuts",
    },
];

const CHANNELS_MODES: &[Choice] = &[
    Choice {
        value: "mono",
        label_key: "tools.audio.channels.opt.mono",
    },
    Choice {
        value: "stereo",
        label_key: "tools.audio.channels.opt.stereo",
    },
];

const VOLUME_UNITS: &[Choice] = &[
    Choice {
        value: "percent",
        label_key: "tools.audio.volume.opt.percent",
    },
    Choice {
        value: "db",
        label_key: "tools.audio.volume.opt.db",
    },
];

const NORMALIZE_MODES: &[Choice] = &[
    Choice {
        value: "loudnorm",
        label_key: "tools.audio.normalize.opt.loudnorm",
    },
    Choice {
        value: "peak",
        label_key: "tools.audio.normalize.opt.peak",
    },
];

const CHANNEL_MODES: &[Choice] = &[
    Choice {
        value: "left",
        label_key: "tools.audio.convert_channels.opt.left",
    },
    Choice {
        value: "right",
        label_key: "tools.audio.convert_channels.opt.right",
    },
    Choice {
        value: "swap",
        label_key: "tools.audio.convert_channels.opt.swap",
    },
];

// ---------------------------------------------------------------------------
// Helpers de audio
// ---------------------------------------------------------------------------

/// Carga un archivo comprobando que existe y tiene pista de audio.
pub(crate) fn load_audio(path: &Path) -> Result<MediaInfo, ToolError> {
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

/// Resuelve ruta y formato de salida de audio; con `fixed` valida la extensión.
pub(crate) fn resolve_audio_target(
    input: &Path,
    raw_output: &str,
    suffix: &str,
    fixed: Option<AudioFormat>,
) -> Result<(PathBuf, AudioFormat), ToolError> {
    let format = match fixed {
        Some(format) => format,
        None => {
            let raw = raw_output.trim();
            if !raw.is_empty()
                && let Some(ext) = Path::new(raw).extension().and_then(|ext| ext.to_str())
            {
                AudioFormat::from_extension(ext).ok_or_else(|| {
                    ToolError::invalid(format!(
                        "extensión de salida no admitida: .{ext} (usa mp3, wav, flac, aac, m4a u ogg)"
                    ))
                })?
            } else {
                AudioFormat::from_path(input).unwrap_or(AudioFormat::Mp3)
            }
        }
    };
    let output = resolve_output(input, raw_output, format.extension(), suffix)?;
    if fixed.is_some()
        && !raw_output.trim().is_empty()
        && output
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(AudioFormat::from_extension)
            != Some(format)
    {
        return Err(ToolError::invalid(format!(
            "la extensión del archivo de salida no coincide con el formato elegido ({})",
            format.extension()
        )));
    }
    Ok((output, format))
}

/// Argumentos comunes de entrada de audio: sin vídeo y con la primera pista.
fn audio_input_args(source: &Path) -> Vec<String> {
    vec![
        "-i".to_string(),
        path_text(source),
        "-vn".to_string(),
        "-map".to_string(),
        "0:a:0".to_string(),
    ]
}

/// Tamaño en bytes de un archivo existente.
fn file_size(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
}

/// Detalle de la vista Files: tamaño, formato, duración y nota opcional.
fn audio_detail(path: &Path, duration: Option<f64>, note: Option<&str>) -> String {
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
fn duration_text(duration: Option<f64>) -> String {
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

/// Tarjeta secundaria con el tamaño legible del archivo.
fn size_stat(path: &Path) -> Option<StatItem> {
    file_size(path).map(|size| StatItem::new(t(SIZE_LABEL_KEY), human_bytes(size)))
}

/// Tarjeta secundaria con el formato en mayúsculas.
fn format_stat(path: &Path) -> Option<StatItem> {
    let format = format_label(path);
    (!format.is_empty()).then(|| StatItem::new(t("tools.audio.convert.field.format"), format))
}

/// Tarjeta secundaria con el bitrate en kb/s.
fn bitrate_stat(kbps: u64) -> StatItem {
    StatItem::new(t("tools.audio.convert.field.bitrate"), kbps.to_string()).unit("kb/s")
}

/// Vista Stats con un héroe y sus tarjetas secundarias.
fn stats_view(hero: StatItem, items: Vec<StatItem>) -> ResultView {
    let mut all = Vec::with_capacity(items.len() + 1);
    all.push(hero.hero());
    all.extend(items);
    ResultView::Stats(StatsView { items: all })
}

/// Clave de la opción legible del modo de enrutado de canales.
fn channel_mode_label_key(mode: &str) -> &'static str {
    match mode {
        "left" => "tools.audio.convert_channels.opt.left",
        "right" => "tools.audio.convert_channels.opt.right",
        _ => "tools.audio.convert_channels.opt.swap",
    }
}

/// Vista de la unión de audios: duración total, número de pistas, tamaño y formato.
fn concat_result_view(output: &Path, duration: Option<f64>, file_count: usize) -> ResultView {
    let hero = StatItem::new(t("tools.video.probe.out.duration"), duration_text(duration));
    let mut cards = vec![StatItem::new(
        t(JOINED_FILES_LABEL_KEY),
        file_count.to_string(),
    )];
    if let Some(item) = size_stat(output) {
        cards.push(item);
    }
    if let Some(item) = format_stat(output) {
        cards.push(item);
    }
    stats_view(hero, cards)
}

// ---------------------------------------------------------------------------
// Convertir
// ---------------------------------------------------------------------------

struct Convert;

impl Tool for Convert {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.convert", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.convert.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(CONVERT_FORMATS),
                    "tools.audio.convert.field.format",
                )
                .default_value("mp3"),
                ToolField::new(
                    "bitrate",
                    FieldKind::Choice(CONVERT_BITRATES),
                    "tools.audio.convert.field.bitrate",
                )
                .default_value("192")
                .hint("tools.audio.convert.field.bitrate.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.convert.field.output",
                )
                .hint("tools.audio.convert.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let format = AudioFormat::parse(input.choice("format").unwrap_or("mp3"))?;
        let bitrate = match input.choice("bitrate").unwrap_or("192") {
            "128" => 128,
            "192" => 192,
            "256" => 256,
            "320" => 320,
            other => {
                return Err(ToolError::invalid(format!(
                    "bitrate no válido: {other} (usa 128, 192, 256 o 320)"
                )));
            }
        };
        let (output, _) =
            resolve_audio_target(&source, input.text("output"), "-convertido", Some(format))?;
        let mut args = audio_input_args(&source);
        push_audio_format(&mut args, format, bitrate);
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.audio.convert.progress"),
            ctx,
        )?;
        let mut cards = Vec::new();
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        let kbps = if format.codec().is_lossy() {
            Some(u64::from(bitrate))
        } else {
            average_bitrate_kbps(&output, info.duration)
        };
        if let Some(kbps) = kbps {
            cards.push(bitrate_stat(kbps));
        }
        if let Some(item) = format_stat(&output) {
            cards.push(item);
        }
        let hero = StatItem::new(
            t("tools.video.probe.out.duration"),
            duration_text(info.duration),
        );
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Recortar
// ---------------------------------------------------------------------------

struct Trim;

impl Tool for Trim {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.trim", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.trim.field.file",
                )
                .required(),
                ToolField::new("start", FieldKind::Text, "tools.audio.trim.field.start")
                    .placeholder("tools.audio.trim.field.start.placeholder")
                    .hint("tools.audio.trim.field.start.hint"),
                ToolField::new("end", FieldKind::Text, "tools.audio.trim.field.end")
                    .placeholder("tools.audio.trim.field.end.placeholder")
                    .hint("tools.audio.trim.field.end.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.trim.field.output",
                )
                .hint("tools.audio.trim.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let total = info
            .duration
            .ok_or_else(|| ToolError::invalid("no se pudo determinar la duración del audio"))?;
        let (start, end) = parse_range(input, total, true)?;
        let (output, format) =
            resolve_audio_target(&source, input.text("output"), "-recortado", None)?;
        let mut args = vec![
            "-ss".to_string(),
            format_time(start),
            "-t".to_string(),
            format_time(end - start),
            "-i".to_string(),
            path_text(&source),
            "-vn".to_string(),
            "-map".to_string(),
            "0:a:0".to_string(),
        ];
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            Some(end - start),
            &t("tools.audio.trim.progress"),
            ctx,
        )?;
        let view = single_file_view(&output, file_detail(&output, Some(end - start), None));
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Unir
// ---------------------------------------------------------------------------

struct Concat;

impl Tool for Concat {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.concat", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "files",
                    FieldKind::Multiline,
                    "tools.audio.concat.field.files",
                )
                .required()
                .placeholder("tools.audio.concat.field.files.placeholder")
                .hint("tools.audio.concat.field.files.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.concat.field.output",
                )
                .hint("tools.audio.concat.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let files = collect_input_files(
            input,
            "files",
            "indica al menos dos archivos de audio (uno por línea)",
        )?;
        if files.len() < 2 {
            return Err(ToolError::invalid(
                "indica al menos dos archivos de audio para unir (uno por línea)",
            ));
        }
        let mut infos = Vec::new();
        for file in &files {
            infos.push(load_audio(file)?);
        }
        let total: f64 = infos.iter().filter_map(|info| info.duration).sum();
        let total_duration = infos
            .iter()
            .any(|info| info.duration.is_some())
            .then_some(total);
        let (output, format) =
            resolve_audio_target(&files[0], input.text("output"), "-unido", None)?;
        let first = infos[0]
            .audio
            .as_ref()
            .ok_or_else(|| ToolError::invalid("el primer archivo no tiene audio"))?;
        let same_streams = infos.iter().all(|info| {
            info.audio.as_ref().is_some_and(|audio| {
                audio.codec == first.codec
                    && audio.channels == first.channels
                    && audio.sample_rate == first.sample_rate
            })
        });
        let same_format = files
            .iter()
            .all(|file| AudioFormat::from_path(file) == Some(format));
        let copy_allowed = same_streams
            && same_format
            && matches!(
                format,
                AudioFormat::Mp3 | AudioFormat::M4a | AudioFormat::Aac | AudioFormat::Ogg
            );
        if copy_allowed {
            let mut content = String::new();
            for file in &files {
                content.push_str(&format!(
                    "file '{}'\n",
                    super::ffmpeg::escape_concat_path(file)
                ));
            }
            let list = write_temp_file("concat-audio", "txt", &content)?;
            let args = vec![
                "-f".to_string(),
                "concat".to_string(),
                "-safe".to_string(),
                "0".to_string(),
                "-i".to_string(),
                path_text(&list),
                "-vn".to_string(),
                "-c:a".to_string(),
                "copy".to_string(),
                path_text(&output),
            ];
            let result = run_ffmpeg(&args, Some(total), &t("tools.audio.concat.progress"), ctx);
            let _ = fs::remove_file(&list);
            result?;
            let view = concat_result_view(&output, total_duration, files.len());
            return Ok(ToolOutput::files(vec![output]).with_view(view));
        }
        let mut args: Vec<String> = Vec::new();
        for file in &files {
            args.extend(["-i".to_string(), path_text(file)]);
        }
        let mut chains = String::new();
        let mut labels = String::new();
        for index in 0..files.len() {
            chains.push_str(&format!(
                "[{index}:a:0]aresample=44100,aformat=sample_fmts=fltp:channel_layouts=stereo[a{index}];"
            ));
            labels.push_str(&format!("[a{index}]"));
        }
        let filter = format!("{chains}{labels}concat=n={}:v=0:a=1[aout]", files.len());
        args.extend([
            "-filter_complex".to_string(),
            filter,
            "-map".to_string(),
            "[aout]".to_string(),
            "-vn".to_string(),
        ]);
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        run_ffmpeg(&args, Some(total), &t("tools.audio.concat.progress"), ctx)?;
        let view = concat_result_view(&output, total_duration, files.len());
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Dividir
// ---------------------------------------------------------------------------

struct Split;

impl Tool for Split {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.split", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.split.field.file",
                )
                .required(),
                ToolField::new(
                    "mode",
                    FieldKind::Choice(SPLIT_MODES),
                    "tools.audio.split.field.mode",
                )
                .default_value("duration"),
                ToolField::new(
                    "part_duration",
                    FieldKind::Text,
                    "tools.audio.split.field.part_duration",
                )
                .placeholder("tools.audio.split.field.part_duration.placeholder")
                .hint("tools.audio.split.field.part_duration.hint"),
                ToolField::new("cuts", FieldKind::Multiline, "tools.audio.split.field.cuts")
                    .placeholder("tools.audio.split.field.cuts.placeholder")
                    .hint("tools.audio.split.field.cuts.hint"),
                ToolField::new("copy", FieldKind::Bool, "tools.audio.split.field.copy")
                    .default_value("false")
                    .hint("tools.audio.split.field.copy.hint"),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.audio.split.field.output_folder",
                )
                .hint("tools.audio.split.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let total = info
            .duration
            .ok_or_else(|| ToolError::invalid("no se pudo determinar la duración del audio"))?;
        let mode = input.choice("mode").unwrap_or("duration");
        let ranges = split_ranges(total, mode, input.text("part_duration"), input.text("cuts"))?;
        let copy = bool_default(input, "copy", false);
        let (_, format) = resolve_audio_target(&source, "", "-partes", None)?;
        if copy && AudioFormat::from_path(&source) != Some(format) {
            return Err(ToolError::invalid(
                "no se puede copiar audio a otro formato; desactiva copiar para recodificar",
            ));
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
                format.extension()
            ));
            let message = format!(
                "{} {}/{}",
                t("tools.audio.split.progress"),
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
                "-vn".to_string(),
            ];
            if copy {
                args.extend(["-c:a".to_string(), "copy".to_string()]);
            } else {
                args.extend(["-map".to_string(), "0:a:0".to_string()]);
                push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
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
                audio_detail(part, Some(end - start), Some(&part_label(index + 1)))
            })
            .collect();
        let view = files_view(&files, details);
        let summary = format!("{}: {}", t("tools.audio.split.out.parts"), files.len());
        Ok(ToolOutput::mixed(Some(summary), files, Some(folder)).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Convertir a mono/estéreo
// ---------------------------------------------------------------------------

struct Channels;

impl Tool for Channels {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.channels", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.channels.field.file",
                )
                .required(),
                ToolField::new(
                    "channels",
                    FieldKind::Choice(CHANNELS_MODES),
                    "tools.audio.channels.field.channels",
                )
                .default_value("stereo"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.channels.field.output",
                )
                .hint("tools.audio.channels.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let channels = match input.choice("channels").unwrap_or("stereo") {
            "mono" => 1,
            "stereo" => 2,
            other => {
                return Err(ToolError::invalid(format!(
                    "número de canales no válido: {other} (usa mono o stereo)"
                )));
            }
        };
        let (output, format) =
            resolve_audio_target(&source, input.text("output"), "-canales", None)?;
        let mut args = audio_input_args(&source);
        args.extend(["-ac".to_string(), channels.to_string()]);
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.audio.channels.progress"),
            ctx,
        )?;
        let hero = StatItem::new(
            t("tools.video.probe.out.duration"),
            duration_text(info.duration),
        )
        .detail(channels_label(channels));
        let mut cards = Vec::new();
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(kbps) = average_bitrate_kbps(&output, info.duration) {
            cards.push(bitrate_stat(kbps));
        }
        if let Some(item) = format_stat(&output) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Volumen
// ---------------------------------------------------------------------------

struct Volume;

impl Tool for Volume {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.volume", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.volume.field.file",
                )
                .required(),
                ToolField::new(
                    "amount",
                    FieldKind::Number,
                    "tools.audio.volume.field.amount",
                )
                .required()
                .placeholder("tools.audio.volume.field.amount.placeholder")
                .hint("tools.audio.volume.field.amount.hint"),
                ToolField::new(
                    "unit",
                    FieldKind::Choice(VOLUME_UNITS),
                    "tools.audio.volume.field.unit",
                )
                .default_value("percent"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.volume.field.output",
                )
                .hint("tools.audio.volume.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let amount = input.number("amount")?;
        let unit = input.choice("unit").unwrap_or("percent");
        let filter = parse_volume(amount, unit)?;
        let (output, format) =
            resolve_audio_target(&source, input.text("output"), "-volumen", None)?;
        let mut args = audio_input_args(&source);
        args.extend(["-af".to_string(), filter]);
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        run_ffmpeg(&args, info.duration, &t("tools.audio.volume.progress"), ctx)?;
        let hero = StatItem::new(
            t("tools.audio.volume.field.amount"),
            volume_label(amount, unit),
        );
        let mut cards = vec![StatItem::new(
            t("tools.video.probe.out.duration"),
            duration_text(info.duration),
        )];
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Normalizar
// ---------------------------------------------------------------------------

struct Normalize;

impl Tool for Normalize {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.normalize", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.normalize.field.file",
                )
                .required(),
                ToolField::new(
                    "mode",
                    FieldKind::Choice(NORMALIZE_MODES),
                    "tools.audio.normalize.field.mode",
                )
                .default_value("loudnorm")
                .hint("tools.audio.normalize.hint.mode"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.normalize.field.output",
                )
                .hint("tools.audio.normalize.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let mode = input.choice("mode").unwrap_or("loudnorm");
        if !matches!(mode, "loudnorm" | "peak") {
            return Err(ToolError::invalid(format!(
                "modo de normalización no válido: {mode} (usa loudnorm o peak)"
            )));
        }
        let (output, format) =
            resolve_audio_target(&source, input.text("output"), "-normalizado", None)?;
        let analyze = t("tools.audio.normalize.progress.analyze");
        let (filter, analysis_view) = if mode == "loudnorm" {
            let pass = vec![
                "-i".to_string(),
                path_text(&source),
                "-vn".to_string(),
                "-af".to_string(),
                "loudnorm=I=-16:TP=-1.5:LRA=11:print_format=json".to_string(),
                "-f".to_string(),
                "null".to_string(),
                "-".to_string(),
            ];
            let stderr = run_ffmpeg_capture(&pass, None, &analyze, ctx)?;
            let stats = parse_loudnorm_json(&stderr);
            let view = stats
                .as_ref()
                .and_then(|stats| loudnorm_result_view(&stats.input_i));
            (loudnorm_filter(stats.as_ref()), view)
        } else {
            let pass = vec![
                "-i".to_string(),
                path_text(&source),
                "-vn".to_string(),
                "-af".to_string(),
                "volumedetect".to_string(),
                "-f".to_string(),
                "null".to_string(),
                "-".to_string(),
            ];
            let stderr = run_ffmpeg_capture(&pass, None, &analyze, ctx)?;
            let measured = parse_max_volume(&stderr);
            let gain = measured.map(peak_gain_db).unwrap_or(0.0);
            let view = measured.and_then(peak_result_view);
            (format!("volume={}dB", compact_number(gain)), view)
        };
        let mut args = audio_input_args(&source);
        args.extend(["-af".to_string(), filter]);
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.audio.normalize.progress"),
            ctx,
        )?;
        let view = analysis_view.unwrap_or_else(|| {
            single_file_view(&output, audio_detail(&output, info.duration, None))
        });
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

/// Vista EBU R128 con la sonoridad medida y el objetivo de -16 LUFS.
pub(crate) fn loudnorm_result_view(input_i: &str) -> Option<ResultView> {
    let before = input_i
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())?;
    let round1 = |value: f64| (value * 10.0).round() / 10.0;
    let items = vec![
        StatItem::new(t("tools.media.view.after"), compact_number(round1(-16.0)))
            .unit("LUFS")
            .hero(),
        StatItem::new(t("tools.media.view.before"), compact_number(round1(before))).unit("LUFS"),
    ];
    Some(ResultView::Stats(StatsView { items }))
}

/// Vista de normalización por pico: pico medido, objetivo -1 dB y ganancia aplicada.
pub(crate) fn peak_result_view(max_volume_db: f64) -> Option<ResultView> {
    if !max_volume_db.is_finite() {
        return None;
    }
    let round1 = |value: f64| (value * 10.0).round() / 10.0;
    let gain = peak_gain_db(max_volume_db);
    let gain_text = if gain >= 0.0 {
        format!("+{}", compact_number(round1(gain)))
    } else {
        compact_number(round1(gain))
    };
    let items = vec![
        StatItem::new(t("tools.media.view.after"), compact_number(round1(-1.0)))
            .unit("dB")
            .hero(),
        StatItem::new(
            t("tools.media.view.before"),
            compact_number(round1(max_volume_db)),
        )
        .unit("dB"),
        StatItem::new(t("tools.media.view.gain"), gain_text).unit("dB"),
    ];
    Some(ResultView::Stats(StatsView { items }))
}

// ---------------------------------------------------------------------------
// Velocidad
// ---------------------------------------------------------------------------

struct Speed;

impl Tool for Speed {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.speed", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.speed.field.file",
                )
                .required(),
                ToolField::new("speed", FieldKind::Number, "tools.audio.speed.field.speed")
                    .required()
                    .placeholder("tools.audio.speed.field.speed.placeholder")
                    .hint("tools.audio.speed.field.speed.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.speed.field.output",
                )
                .hint("tools.audio.speed.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let speed = input.number("speed")?;
        if !(0.25..=4.0).contains(&speed) {
            return Err(ToolError::invalid("la velocidad debe estar entre 0.25 y 4"));
        }
        let (output, format) =
            resolve_audio_target(&source, input.text("output"), "-velocidad", None)?;
        let mut args = audio_input_args(&source);
        args.extend(["-af".to_string(), atempo_filter(speed)]);
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        let duration = info.duration.map(|value| value / speed);
        run_ffmpeg(&args, duration, &t("tools.audio.speed.progress"), ctx)?;
        let hero = StatItem::new(t("tools.audio.speed.field.speed"), speed_label(speed));
        let mut cards = vec![StatItem::new(
            t("tools.video.probe.out.duration"),
            duration_text(duration),
        )];
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output) {
            cards.push(item);
        }
        let view = stats_view(hero, cards);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Conversor de canales (enrutado y extracción)
// ---------------------------------------------------------------------------

struct ConvertChannels;

impl Tool for ConvertChannels {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("audio.convert_channels", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.convert_channels.field.file",
                )
                .required(),
                ToolField::new(
                    "mode",
                    FieldKind::Choice(CHANNEL_MODES),
                    "tools.audio.convert_channels.field.mode",
                )
                .default_value("left")
                .hint("tools.audio.convert_channels.hint.mode"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO),
                    "tools.audio.convert_channels.field.output",
                )
                .hint("tools.audio.convert_channels.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let channels = info.audio.as_ref().map(|audio| audio.channels).unwrap_or(0);
        let mode = input.choice("mode").unwrap_or("left");
        let filter = match mode {
            "left" => "pan=mono|c0=c0",
            "right" => {
                if channels < 2 {
                    return Err(ToolError::invalid(
                        "el archivo es mono: no tiene canal derecho (usa Izquierdo)",
                    ));
                }
                "pan=mono|c0=c1"
            }
            "swap" => {
                if channels != 2 {
                    return Err(ToolError::invalid(
                        "intercambiar canales solo está disponible para audio estéreo",
                    ));
                }
                "pan=stereo|c0=c1|c1=c0"
            }
            other => {
                return Err(ToolError::invalid(format!(
                    "modo no válido: {other} (usa left, right o swap)"
                )));
            }
        };
        let (output, format) =
            resolve_audio_target(&source, input.text("output"), "-canales", None)?;
        let mut args = audio_input_args(&source);
        args.extend(["-af".to_string(), filter.to_string()]);
        push_audio_format(&mut args, format, DEFAULT_AUDIO_KBPS);
        args.push(path_text(&output));
        run_ffmpeg(
            &args,
            info.duration,
            &t("tools.audio.convert_channels.progress"),
            ctx,
        )?;
        let result_channels = if mode == "swap" { 2 } else { 1 };
        let hero = StatItem::new(
            t("tools.audio.channels.field.channels"),
            result_channels.to_string(),
        )
        .detail(t(channel_mode_label_key(mode)));
        let mut cards = vec![StatItem::new(
            t("tools.video.probe.out.duration"),
            duration_text(info.duration),
        )];
        if let Some(item) = size_stat(&output) {
            cards.push(item);
        }
        if let Some(item) = format_stat(&output) {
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
        descriptor!("audio.strip_metadata", AUDIO_CATEGORIES, || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_AUDIO),
                    "tools.audio.strip_metadata.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_AUDIO_OUT),
                    "tools.audio.strip_metadata.field.output",
                )
                .hint("tools.audio.strip_metadata.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un audio")?;
        let info = load_audio(&source)?;
        let source_ext = source
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| "mp3".to_string());
        let raw_output = input.text("output").trim().to_string();
        let ext = if raw_output.is_empty() {
            source_ext
        } else {
            Path::new(&raw_output)
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or(source_ext)
        };
        let output = resolve_output(&source, &raw_output, &ext, "-sin-metadatos")?;
        // Una sola pista de audio (sin carátula ni vídeo adjunto) y sin etiquetas ni capítulos.
        let mut args = vec![
            "-i".to_string(),
            path_text(&source),
            "-map".to_string(),
            "0:a:0".to_string(),
            "-map_metadata".to_string(),
            "-1".to_string(),
            "-map_chapters".to_string(),
            "-1".to_string(),
            "-c".to_string(),
            "copy".to_string(),
        ];
        if output
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("mp3"))
        {
            // Evita que el muxer MP3 vuelva a escribir etiquetas ID3.
            args.extend([
                "-id3v2_version".to_string(),
                "0".to_string(),
                "-write_id3v1".to_string(),
                "0".to_string(),
            ]);
        }
        args.push(path_text(&output));
        let message = t("tools.audio.strip_metadata.progress");
        if let Err(error) = run_ffmpeg(&args, info.duration, &message, ctx) {
            let _ = fs::remove_file(&output);
            return Err(error);
        }
        let view = single_file_view(&output, audio_detail(&output, info.duration, None));
        let text = format!(
            "{}: {}",
            t("tools.audio.strip_metadata.out.saved"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

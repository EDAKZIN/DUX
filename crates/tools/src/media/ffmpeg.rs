//! Runner común de ffmpeg/ffprobe: localización de sidecars, sondeo, progreso y helpers puros.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use dux_contracts::task::CancelToken;
use dux_contracts::tool::{ToolError, ToolRunContext};
use dux_core::process::{self, CommandSpec, ProcessError, Stream};
use dux_core::sidecars;
use serde_json::Value;

/// Vídeo propietario.
const VIDEO_CODEC: &str = "video";
/// Audio propietario.
const AUDIO_CODEC: &str = "audio";

/// Resuelve un sidecar propio del proyecto o devuelve un error legible si falta.
pub fn sidecar(name: &str) -> Result<PathBuf, ToolError> {
    sidecars::require(name).map_err(|error| {
        ToolError::failed(format!(
            "el sidecar `{name}` no está instalado o no se encuentra: {error}"
        ))
    })
}

/// Ficha de un archivo multimedia obtenida con ffprobe.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub container: String,
    pub container_long: Option<String>,
    pub duration: Option<f64>,
    pub bit_rate: Option<u64>,
    pub video: Option<VideoStream>,
    pub audio: Option<AudioStream>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoStream {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub bit_rate: Option<u64>,
    pub pix_fmt: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioStream {
    pub codec: String,
    pub channels: u32,
    pub sample_rate: Option<u32>,
    pub bit_rate: Option<u64>,
}

impl MediaInfo {
    pub fn has_video(&self) -> bool {
        self.video.is_some()
    }

    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
}

fn value_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).map(str::trim)
}

fn value_u64(value: &Value, key: &str) -> Option<u64> {
    match value.get(key)? {
        Value::Number(number) => number
            .as_u64()
            .or_else(|| number.as_f64().filter(|v| *v >= 0.0).map(|v| v as u64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn value_f64(value: &Value, key: &str) -> Option<f64> {
    let parsed = match value.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }?;
    (parsed.is_finite() && parsed >= 0.0).then_some(parsed)
}

/// Convierte una fracción de ffprobe (`"30000/1001"` o `"25"`) a número positivo.
pub fn parse_rational(raw: &str) -> Option<f64> {
    let raw = raw.trim();
    let value = if let Some((num, den)) = raw.split_once('/') {
        let numerator: f64 = num.trim().parse().ok()?;
        let denominator: f64 = den.trim().parse().ok()?;
        if denominator == 0.0 || numerator <= 0.0 {
            return None;
        }
        numerator / denominator
    } else {
        raw.parse::<f64>().ok()?
    };
    (value.is_finite() && value > 0.0 && value < 1_000_000.0).then_some(value)
}

/// Interpreta la salida JSON de `ffprobe -show_format -show_streams`.
pub fn parse_probe_json(json: &str, path: &Path) -> Result<MediaInfo, ToolError> {
    let root: Value = serde_json::from_str(json).map_err(|error| {
        ToolError::invalid(format!(
            "no se pudo analizar '{}': respuesta de ffprobe no válida ({error})",
            path.display()
        ))
    })?;
    let format = root.get("format");
    let mut info = MediaInfo {
        container: format
            .and_then(|value| value_str(value, "format_name"))
            .unwrap_or_default()
            .to_string(),
        container_long: format
            .and_then(|value| value_str(value, "format_long_name"))
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        duration: format.and_then(|value| value_f64(value, "duration")),
        bit_rate: format.and_then(|value| value_u64(value, "bit_rate")),
        video: None,
        audio: None,
    };
    let mut fallback_duration = 0.0_f64;
    if let Some(streams) = root.get("streams").and_then(Value::as_array) {
        for stream in streams {
            let kind = value_str(stream, "codec_type").unwrap_or("");
            if let Some(duration) = value_f64(stream, "duration") {
                fallback_duration = fallback_duration.max(duration);
            }
            match kind {
                VIDEO_CODEC if info.video.is_none() => {
                    let attached_pic = stream
                        .get("disposition")
                        .and_then(|value| value_u64(value, "attached_pic"))
                        .unwrap_or(0);
                    if attached_pic == 1 {
                        continue;
                    }
                    let fps = value_str(stream, "avg_frame_rate")
                        .and_then(parse_rational)
                        .or_else(|| value_str(stream, "r_frame_rate").and_then(parse_rational));
                    info.video = Some(VideoStream {
                        codec: value_str(stream, "codec_name")
                            .unwrap_or("desconocido")
                            .to_string(),
                        width: value_u64(stream, "width").unwrap_or(0) as u32,
                        height: value_u64(stream, "height").unwrap_or(0) as u32,
                        fps,
                        bit_rate: value_u64(stream, "bit_rate"),
                        pix_fmt: value_str(stream, "pix_fmt").map(str::to_string),
                    });
                }
                AUDIO_CODEC if info.audio.is_none() => {
                    info.audio = Some(AudioStream {
                        codec: value_str(stream, "codec_name")
                            .unwrap_or("desconocido")
                            .to_string(),
                        channels: value_u64(stream, "channels").unwrap_or(0) as u32,
                        sample_rate: value_u64(stream, "sample_rate").map(|v| v as u32),
                        bit_rate: value_u64(stream, "bit_rate"),
                    });
                }
                _ => {}
            }
        }
    }
    if info.duration.is_none() && fallback_duration > 0.0 {
        info.duration = Some(fallback_duration);
    }
    Ok(info)
}

/// Sondea un archivo con ffprobe.
pub fn probe(path: &Path) -> Result<MediaInfo, ToolError> {
    let ffprobe = sidecar("ffprobe")?;
    let spec = CommandSpec::new(ffprobe).args([
        "-v".to_string(),
        "error".to_string(),
        "-print_format".to_string(),
        "json".to_string(),
        "-show_format".to_string(),
        "-show_streams".to_string(),
        path.to_string_lossy().into_owned(),
    ]);
    let output = process::run(&spec, &CancelToken::new(), &mut |_, _| {})
        .map_err(|error| ToolError::failed(format!("no se pudo ejecutar ffprobe: {error}")))?;
    if !output.success {
        let detail = output.stderr.trim();
        let detail = if detail.is_empty() {
            "sin detalles".to_string()
        } else {
            detail.lines().last().unwrap_or(detail).to_string()
        };
        return Err(ToolError::invalid(format!(
            "no se pudo analizar '{}': {detail}",
            path.display()
        )));
    }
    parse_probe_json(&output.stdout, path)
}

/// Avance extraído de una línea de `-progress pipe:1`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgressUpdate {
    pub fraction: Option<f32>,
    pub frame: Option<u64>,
    pub speed: Option<String>,
}

/// Acumula las líneas de `-progress` y emite avances cuando el tiempo cambia.
#[derive(Clone, Debug, Default)]
pub struct ProgressParser {
    duration: Option<f64>,
    frame: Option<u64>,
    speed: Option<String>,
    last_fraction: Option<f32>,
}

impl ProgressParser {
    pub fn new(duration: Option<f64>) -> Self {
        Self {
            duration: duration.filter(|value| value.is_finite() && *value > 0.0),
            frame: None,
            speed: None,
            last_fraction: None,
        }
    }

    pub fn last_fraction(&self) -> f32 {
        self.last_fraction.unwrap_or(0.0)
    }

    /// Procesa una línea de ffmpeg; devuelve un avance si cambió el tiempo o terminó.
    pub fn feed(&mut self, line: &str) -> Option<ProgressUpdate> {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("frame=") {
            self.frame = value.trim().parse().ok();
            return None;
        }
        if let Some(value) = line.strip_prefix("speed=") {
            let value = value.trim();
            if !value.is_empty() && value != "N/A" {
                self.speed = Some(value.to_string());
            }
            return None;
        }
        if let Some(value) = line.strip_prefix("out_time_us=") {
            return self.emit_seconds(parse_microseconds(value));
        }
        if let Some(value) = line.strip_prefix("out_time_ms=") {
            // ffmpeg emite microsegundos también en out_time_ms.
            return self.emit_seconds(parse_microseconds(value));
        }
        if let Some(value) = line.strip_prefix("out_time=") {
            return self.emit_seconds(parse_time(value).ok());
        }
        if line == "progress=end" {
            if self.last_fraction == Some(1.0) {
                return None;
            }
            self.last_fraction = Some(1.0);
            return Some(ProgressUpdate {
                fraction: Some(1.0),
                frame: self.frame,
                speed: self.speed.clone(),
            });
        }
        None
    }

    fn emit_seconds(&mut self, seconds: Option<f64>) -> Option<ProgressUpdate> {
        let seconds = seconds?;
        let fraction = self
            .duration
            .map(|duration| ((seconds / duration).clamp(0.0, 1.0)) as f32);
        if let Some(current) = fraction {
            let keep = match self.last_fraction {
                None => true,
                Some(previous) => (current >= 1.0 && previous < 1.0) || current - previous >= 0.001,
            };
            if !keep {
                return None;
            }
            self.last_fraction = Some(current);
        }
        Some(ProgressUpdate {
            fraction,
            frame: self.frame,
            speed: self.speed.clone(),
        })
    }
}

fn parse_microseconds(raw: &str) -> Option<f64> {
    let value = raw.trim().parse::<i64>().ok()?;
    Some(value.max(0) as f64 / 1_000_000.0)
}

/// Ejecuta ffmpeg con `-progress pipe:1`, notificando el avance por `ctx`.
pub fn run_ffmpeg(
    args: &[String],
    duration: Option<f64>,
    message: &str,
    ctx: &dyn ToolRunContext,
) -> Result<(), ToolError> {
    run_ffmpeg_stderr(args, duration, message, ctx, "error").map(|_| ())
}

/// Como `run_ffmpeg`, capturando la salida de error (para loudnorm y volumedetect).
pub fn run_ffmpeg_capture(
    args: &[String],
    duration: Option<f64>,
    message: &str,
    ctx: &dyn ToolRunContext,
) -> Result<String, ToolError> {
    run_ffmpeg_stderr(args, duration, message, ctx, "info")
}

fn run_ffmpeg_stderr(
    args: &[String],
    duration: Option<f64>,
    message: &str,
    ctx: &dyn ToolRunContext,
    loglevel: &str,
) -> Result<String, ToolError> {
    let program = sidecar("ffmpeg")?;
    let spec = CommandSpec::new(program)
        .args([
            "-hide_banner",
            "-loglevel",
            loglevel,
            "-nostats",
            "-progress",
            "pipe:1",
            "-y",
        ])
        .args(args.iter().cloned());
    let cancel = ctx.cancel_token();
    let known_duration = duration.filter(|value| value.is_finite() && *value > 0.0);
    if known_duration.is_none() {
        ctx.progress_indeterminate(message);
    }
    let mut parser = ProgressParser::new(known_duration);
    let mut stderr_lines: Vec<String> = Vec::new();
    let outcome = process::run(&spec, &cancel, &mut |stream, line| match stream {
        Stream::Stdout => {
            if known_duration.is_some()
                && let Some(update) = parser.feed(line)
                && let Some(fraction) = update.fraction
            {
                ctx.progress(fraction, message);
            }
        }
        Stream::Stderr => {
            let trimmed = line.trim_end();
            if !trimmed.is_empty() {
                stderr_lines.push(trimmed.to_string());
            }
        }
    });
    match outcome {
        Ok(output) if output.success => {
            if known_duration.is_some() && parser.last_fraction() < 1.0 {
                ctx.progress(1.0, message);
            }
            Ok(stderr_lines.join("\n"))
        }
        Ok(output) => Err(ToolError::failed(failure_message(
            &stderr_lines,
            output.code,
        ))),
        Err(ProcessError::Cancelled) => Err(ToolError::Cancelled),
        Err(error) => Err(ToolError::failed(format!(
            "no se pudo ejecutar ffmpeg: {error}"
        ))),
    }
}

fn failure_message(lines: &[String], code: Option<i32>) -> String {
    let tail: Vec<&str> = lines
        .iter()
        .rev()
        .take(4)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let detail = tail.join(" | ");
    match code {
        Some(code) if detail.is_empty() => format!("ffmpeg falló (código {code})"),
        Some(code) => format!("ffmpeg falló (código {code}): {detail}"),
        None if detail.is_empty() => "ffmpeg falló sin detalles".to_string(),
        None => format!("ffmpeg falló: {detail}"),
    }
}

/// Convierte `HH:MM:SS.mmm`, `MM:SS.mmm` o segundos (`12.5`, `12.5s`) a segundos.
pub fn parse_time(raw: &str) -> Result<f64, ToolError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(ToolError::invalid("el tiempo está vacío"));
    }
    let text = text
        .strip_suffix(['s', 'S'])
        .unwrap_or(text)
        .trim()
        .replace(',', ".");
    let invalid = || {
        ToolError::invalid(format!(
            "tiempo no válido: '{raw}' (usa HH:MM:SS.mmm o segundos)"
        ))
    };
    if text.starts_with('-') {
        return Err(invalid());
    }
    let seconds = if text.contains(':') {
        let parts: Vec<&str> = text.split(':').collect();
        match parts.as_slice() {
            [minutes, seconds] => {
                let minutes: u64 = minutes.trim().parse().map_err(|_| invalid())?;
                let seconds: f64 = seconds.trim().parse().map_err(|_| invalid())?;
                if !(0.0..60.0).contains(&seconds) {
                    return Err(invalid());
                }
                minutes as f64 * 60.0 + seconds
            }
            [hours, minutes, seconds] => {
                let hours: u64 = hours.trim().parse().map_err(|_| invalid())?;
                let minutes: u64 = minutes.trim().parse().map_err(|_| invalid())?;
                let seconds: f64 = seconds.trim().parse().map_err(|_| invalid())?;
                if minutes >= 60 || !(0.0..60.0).contains(&seconds) {
                    return Err(invalid());
                }
                hours as f64 * 3600.0 + minutes as f64 * 60.0 + seconds
            }
            _ => return Err(invalid()),
        }
    } else {
        text.parse::<f64>().map_err(|_| invalid())?
    };
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(invalid());
    }
    Ok(seconds)
}

/// Formatea segundos como `HH:MM:SS.mmm`.
pub fn format_time(seconds: f64) -> String {
    let total_ms = if seconds.is_finite() && seconds > 0.0 {
        (seconds * 1000.0).round() as u64
    } else {
        0
    };
    let hours = total_ms / 3_600_000;
    let minutes = (total_ms / 60_000) % 60;
    let secs = (total_ms / 1000) % 60;
    let millis = total_ms % 1000;
    format!("{hours:02}:{minutes:02}:{secs:02}.{millis:03}")
}

/// Número con hasta 4 decimales y sin ceros sobrantes, apto para filtros de ffmpeg.
pub fn compact_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded = (value * 10_000.0).round() / 10_000.0;
    let text = format!("{rounded:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// Factores de `atempo` (0.5..=2.0) cuyo producto equivale a `speed`.
pub fn atempo_factors(speed: f64) -> Vec<f64> {
    if !speed.is_finite() || speed <= 0.0 {
        return Vec::new();
    }
    let mut factors = Vec::new();
    let mut remaining = speed;
    while remaining > 2.0 {
        factors.push(2.0);
        remaining /= 2.0;
    }
    while remaining < 0.5 {
        factors.push(0.5);
        remaining /= 0.5;
    }
    factors.push(remaining);
    factors
}

/// Filtro de audio completo para una velocidad (cadena de `atempo`).
pub fn atempo_filter(speed: f64) -> String {
    atempo_factors(speed)
        .iter()
        .map(|factor| format!("atempo={}", compact_number(*factor)))
        .collect::<Vec<_>>()
        .join(",")
}

/// Filtro `setpts` para la velocidad de vídeo.
pub fn setpts_filter(speed: f64) -> String {
    format!("setpts=PTS/{}", compact_number(speed))
}

/// Convierte un volumen en porcentaje o dB al filtro `volume` de ffmpeg.
pub fn parse_volume(amount: f64, unit: &str) -> Result<String, ToolError> {
    match unit.trim().to_ascii_lowercase().as_str() {
        "percent" | "porcentaje" => {
            if !amount.is_finite() || !(0.0..=1000.0).contains(&amount) {
                return Err(ToolError::invalid(
                    "el porcentaje de volumen debe estar entre 0 y 1000",
                ));
            }
            Ok(format!("volume={}", compact_number(amount / 100.0)))
        }
        "db" => {
            if !amount.is_finite() || !(-60.0..=60.0).contains(&amount) {
                return Err(ToolError::invalid(
                    "el volumen en dB debe estar entre -60 y 60",
                ));
            }
            Ok(format!("volume={}dB", compact_number(amount)))
        }
        other => Err(ToolError::invalid(format!(
            "unidad de volumen no válida: {other} (usa percent o db)"
        ))),
    }
}

/// Calcula las partes `[inicio, fin)` de una división por duración o por cortes.
pub fn split_ranges(
    total: f64,
    mode: &str,
    part_duration: &str,
    cuts: &str,
) -> Result<Vec<(f64, f64)>, ToolError> {
    if !total.is_finite() || total <= 0.0 {
        return Err(ToolError::invalid(
            "no se pudo determinar la duración del archivo",
        ));
    }
    match mode.trim().to_ascii_lowercase().as_str() {
        "duration" | "duracion" | "duración" => {
            let part = parse_time(part_duration)
                .map_err(|_| ToolError::invalid("la duración de cada parte no es válida"))?;
            if part <= 0.0 {
                return Err(ToolError::invalid(
                    "la duración de cada parte debe ser mayor que 0",
                ));
            }
            let mut ranges: Vec<(f64, f64)> = Vec::new();
            let mut start = 0.0;
            while start < total - 1e-6 {
                let end = (start + part).min(total);
                ranges.push((start, end));
                start = end;
            }
            // Absorbe un resto diminuto en la parte anterior.
            if ranges.len() > 1 {
                let last = ranges[ranges.len() - 1];
                if last.1 - last.0 < 0.02 {
                    let previous = ranges[ranges.len() - 2];
                    ranges.pop();
                    ranges.pop();
                    ranges.push((previous.0, last.1));
                }
            }
            Ok(ranges)
        }
        "cuts" | "cortes" => {
            let mut points: Vec<f64> = Vec::new();
            for line in cuts.lines().map(str::trim).filter(|line| !line.is_empty()) {
                let point = parse_time(line)?;
                if point <= 0.0 || point >= total {
                    return Err(ToolError::invalid(format!(
                        "el corte '{line}' debe estar entre 0 y la duración del archivo ({total:.3} s)"
                    )));
                }
                if let Some(previous) = points.last()
                    && point <= *previous
                {
                    return Err(ToolError::invalid(
                        "los cortes deben estar en orden creciente y sin repetirse",
                    ));
                }
                points.push(point);
            }
            if points.is_empty() {
                return Err(ToolError::invalid(
                    "indica al menos un tiempo de corte (uno por línea)",
                ));
            }
            let mut ranges = Vec::new();
            let mut start = 0.0;
            for point in points {
                ranges.push((start, point));
                start = point;
            }
            ranges.push((start, total));
            Ok(ranges)
        }
        other => Err(ToolError::invalid(format!(
            "modo de división no válido: {other} (usa duration o cuts)"
        ))),
    }
}

/// Ruta temporal única para archivos auxiliares de ffmpeg.
pub fn temp_path(prefix: &str, ext: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "dux-media-{prefix}-{}-{id}.{ext}",
        std::process::id()
    ))
}

/// Escribe un archivo temporal pequeño y devuelve su ruta.
pub fn write_temp_file(prefix: &str, ext: &str, content: &str) -> Result<PathBuf, ToolError> {
    let path = temp_path(prefix, ext);
    fs::write(&path, content).map_err(|error| {
        ToolError::failed(format!(
            "no se pudo crear el archivo temporal '{}': {error}",
            path.display()
        ))
    })?;
    Ok(path)
}

/// Ruta para listas del demuxer concat (barras normales y comillas escapadas).
pub fn escape_concat_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''")
}

/// Datos medidos por loudnorm en la primera pasada.
#[derive(Clone, Debug, PartialEq)]
pub struct LoudnormStats {
    pub input_i: String,
    pub input_tp: String,
    pub input_lra: String,
    pub input_thresh: String,
    pub target_offset: String,
}

/// Extrae el JSON de loudnorm de la salida de error de ffmpeg.
pub fn parse_loudnorm_json(stderr: &str) -> Option<LoudnormStats> {
    let start = stderr.rfind('{')?;
    let end = stderr[start..].find('}')? + start;
    let value: Value = serde_json::from_str(&stderr[start..=end]).ok()?;
    let text = |key: &str| -> Option<String> {
        match value.get(key)? {
            Value::String(text) => Some(text.trim().to_string()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        }
    };
    Some(LoudnormStats {
        input_i: text("input_i")?,
        input_tp: text("input_tp")?,
        input_lra: text("input_lra")?,
        input_thresh: text("input_thresh")?,
        target_offset: text("target_offset")?,
    })
}

/// Construye el filtro loudnorm (segunda pasada si hay medidas).
pub fn loudnorm_filter(stats: Option<&LoudnormStats>) -> String {
    let base = "loudnorm=I=-16:TP=-1.5:LRA=11";
    match stats {
        Some(stats) => format!(
            "{base}:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
            stats.input_i, stats.input_tp, stats.input_lra, stats.input_thresh, stats.target_offset
        ),
        None => base.to_string(),
    }
}

/// Extrae `max_volume` de la salida de `volumedetect`.
pub fn parse_max_volume(stderr: &str) -> Option<f64> {
    stderr.lines().rev().find_map(|line| {
        let (_, rest) = line.split_once("max_volume:")?;
        let number = rest.trim().trim_end_matches("dB").trim();
        let value = number.parse::<f64>().ok()?;
        value.is_finite().then_some(value)
    })
}

/// Ganancia para llevar el pico a -1 dB.
pub fn peak_gain_db(max_volume_db: f64) -> f64 {
    if max_volume_db.is_finite() {
        (-1.0 - max_volume_db).clamp(-60.0, 60.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiempos_en_varios_formatos() {
        assert_eq!(parse_time("12.5").unwrap(), 12.5);
        assert_eq!(parse_time(" 90s ").unwrap(), 90.0);
        assert_eq!(parse_time("1,5").unwrap(), 1.5);
        assert_eq!(parse_time("01:30").unwrap(), 90.0);
        assert_eq!(parse_time("1:02:03").unwrap(), 3723.0);
        assert_eq!(parse_time("00:00:02.250").unwrap(), 2.25);
        assert!(parse_time("").is_err());
        assert!(parse_time("-1").is_err());
        assert!(parse_time("abc").is_err());
        assert!(parse_time("1:2:3:4").is_err());
        assert!(parse_time("01:60").is_err());
        assert!(parse_time("01:60:00").is_err());
        assert!(parse_time("1:2.5:00").is_err());
        assert_eq!(format_time(62.25), "00:01:02.250");
        assert_eq!(format_time(3723.5), "01:02:03.500");
        assert_eq!(format_time(1.9996), "00:00:02.000");
        assert_eq!(format_time(-3.0), "00:00:00.000");
        assert_eq!(format_time(f64::NAN), "00:00:00.000");
    }

    #[test]
    fn velocidad_y_volumen() {
        for speed in [0.25, 0.3, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0] {
            let factors = atempo_factors(speed);
            assert!(!factors.is_empty());
            let product: f64 = factors.iter().product();
            assert!(
                (product - speed).abs() < 1e-9,
                "{speed} -> {factors:?} = {product}"
            );
            assert!(
                factors.iter().all(|factor| (0.5..=2.0).contains(factor)),
                "{factors:?}"
            );
        }
        assert_eq!(atempo_filter(1.0), "atempo=1");
        assert_eq!(atempo_filter(0.25), "atempo=0.5,atempo=0.5");
        assert_eq!(atempo_filter(4.0), "atempo=2,atempo=2");
        assert_eq!(atempo_filter(3.0), "atempo=2,atempo=1.5");
        assert_eq!(setpts_filter(1.5), "setpts=PTS/1.5");
        assert_eq!(parse_volume(150.0, "percent").unwrap(), "volume=1.5");
        assert_eq!(parse_volume(50.0, "percent").unwrap(), "volume=0.5");
        assert_eq!(parse_volume(0.0, "percent").unwrap(), "volume=0");
        assert_eq!(parse_volume(-3.0, "db").unwrap(), "volume=-3dB");
        assert_eq!(parse_volume(6.5, "db").unwrap(), "volume=6.5dB");
        assert!(parse_volume(1001.0, "percent").is_err());
        assert!(parse_volume(61.0, "db").is_err());
        assert!(parse_volume(100.0, "otro").is_err());
    }

    #[test]
    fn progreso_parsea_lineas_de_ffmpeg() {
        let mut parser = ProgressParser::new(Some(10.0));
        assert_eq!(parser.feed("frame=42"), None);
        assert_eq!(parser.feed("speed=1.5x"), None);
        let update = parser.feed("out_time_us=5000000").unwrap();
        assert_eq!(update.fraction, Some(0.5));
        assert_eq!(update.frame, Some(42));
        assert_eq!(update.speed.as_deref(), Some("1.5x"));
        // Misma fracción repetida: no emite.
        assert_eq!(parser.feed("out_time_us=5000000"), None);
        let update = parser.feed("out_time_ms=6000000").unwrap();
        assert_eq!(update.fraction, Some(0.6));
        let update = parser.feed("out_time=00:00:07.500000").unwrap();
        assert_eq!(update.fraction, Some(0.75));
        let update = parser.feed("progress=end").unwrap();
        assert_eq!(update.fraction, Some(1.0));
        assert_eq!(parser.feed("progress=end"), None);
        assert_eq!(parser.last_fraction(), 1.0);
        // out_time negativo se trata como cero.
        let mut parser = ProgressParser::new(Some(5.0));
        let update = parser.feed("out_time_us=-100").unwrap();
        assert_eq!(update.fraction, Some(0.0));
        // Sin duración la fracción es None.
        let mut parser = ProgressParser::new(None);
        let update = parser.feed("out_time_us=1000000").unwrap();
        assert_eq!(update.fraction, None);
    }

    #[test]
    fn sondeo_json_se_interpreta() {
        let json = r#"{
            "streams": [
                {"codec_type": "audio", "codec_name": "aac", "channels": 2, "sample_rate": "44100", "bit_rate": "128000"},
                {"codec_type": "video", "codec_name": "h264", "width": 160, "height": 120, "pix_fmt": "yuv420p", "avg_frame_rate": "30000/1001", "r_frame_rate": "30000/1001", "bit_rate": "400000"},
                {"codec_type": "video", "codec_name": "mjpeg", "width": 500, "height": 500, "disposition": {"attached_pic": 1}}
            ],
            "format": {"format_name": "mov,mp4,m4a,3gp,3g2,mj2", "format_long_name": "QuickTime / MOV", "duration": "2.500000", "bit_rate": "600000"}
        }"#;
        let info = parse_probe_json(json, Path::new("a.mp4")).unwrap();
        assert_eq!(info.container, "mov,mp4,m4a,3gp,3g2,mj2");
        assert_eq!(info.duration, Some(2.5));
        assert_eq!(info.bit_rate, Some(600_000));
        let video = info.video.unwrap();
        assert_eq!(video.codec, "h264");
        assert_eq!((video.width, video.height), (160, 120));
        let fps = video.fps.unwrap();
        assert!((fps - 29.970).abs() < 0.01, "{fps}");
        let audio = info.audio.unwrap();
        assert_eq!(audio.codec, "aac");
        assert_eq!(audio.channels, 2);
        assert_eq!(audio.sample_rate, Some(44100));
        assert!(parse_probe_json("no es json", Path::new("x")).is_err());

        let empty = parse_probe_json(r#"{"streams": [], "format": {}}"#, Path::new("x"));
        let empty = empty.unwrap();
        assert!(!empty.has_video() && !empty.has_audio());
        assert_eq!(empty.duration, None);
        // Portada adjunta en un MP3 no debe contar como vídeo.
        let mp3 = r#"{"streams": [
            {"codec_type": "audio", "codec_name": "mp3", "channels": 1, "sample_rate": "44100"},
            {"codec_type": "video", "codec_name": "mjpeg", "width": 300, "height": 300, "disposition": {"attached_pic": 1}}
        ], "format": {"format_name": "mp3", "duration": "3.0"}}"#;
        let info = parse_probe_json(mp3, Path::new("a.mp3")).unwrap();
        assert!(!info.has_video());
        assert_eq!(info.audio.unwrap().channels, 1);
    }

    #[test]
    fn racionales_y_numeros_compactos() {
        assert_eq!(parse_rational("10/1"), Some(10.0));
        assert_eq!(
            parse_rational("30000/1001").map(|v| (v * 1000.0).round()),
            Some(29970.0)
        );
        assert_eq!(parse_rational("0/0"), None);
        assert_eq!(parse_rational("25"), Some(25.0));
        assert_eq!(parse_rational("-5/1"), None);
        assert_eq!(parse_rational("abc"), None);
        assert_eq!(compact_number(1.5000), "1.5");
        assert_eq!(compact_number(2.0), "2");
        assert_eq!(compact_number(0.00001), "0");
        assert_eq!(compact_number(-0.0), "0");
        assert_eq!(compact_number(f64::NAN), "0");
    }

    #[test]
    fn rangos_de_division() {
        let ranges = split_ranges(10.0, "duration", "3", "").unwrap();
        assert_eq!(
            ranges,
            vec![(0.0, 3.0), (3.0, 6.0), (6.0, 9.0), (9.0, 10.0)]
        );
        let ranges = split_ranges(2.0, "duration", "0.8", "").unwrap();
        assert_eq!(ranges.len(), 3);
        assert_eq!(ranges[2], (1.6, 2.0));
        let ranges = split_ranges(2.0, "duration", "1.999", "").unwrap();
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0].1, 2.0);
        let ranges = split_ranges(10.0, "cuts", "", "2\n5.5\n").unwrap();
        assert_eq!(ranges, vec![(0.0, 2.0), (2.0, 5.5), (5.5, 10.0)]);
        let ranges = split_ranges(10.0, "cuts", "", "00:00:04").unwrap();
        assert_eq!(ranges, vec![(0.0, 4.0), (4.0, 10.0)]);

        assert!(split_ranges(0.0, "duration", "3", "").is_err());
        assert!(split_ranges(10.0, "duration", "0", "").is_err());
        assert!(split_ranges(10.0, "duration", "-1", "").is_err());
        assert!(split_ranges(10.0, "cuts", "", "").is_err());
        assert!(split_ranges(10.0, "cuts", "", "5\n3").is_err());
        assert!(split_ranges(10.0, "cuts", "", "5\n5").is_err());
        assert!(split_ranges(10.0, "cuts", "", "0").is_err());
        assert!(split_ranges(10.0, "cuts", "", "10").is_err());
        assert!(split_ranges(10.0, "cuts", "", "12").is_err());
        assert!(split_ranges(10.0, "otro", "", "").is_err());
    }

    #[test]
    fn loudnorm_y_pico_se_interpretan() {
        let stderr = "[Parsed_loudnorm_0 @ 0001] \n{\n\t\"input_i\" : \"-21.05\",\n\t\"input_tp\" : \"-3.10\",\n\t\"input_lra\" : \"1.20\",\n\t\"input_thresh\" : \"-31.05\",\n\t\"target_offset\" : \"0.05\"\n}\n";
        let stats = parse_loudnorm_json(stderr).unwrap();
        assert_eq!(stats.input_i, "-21.05");
        assert_eq!(stats.target_offset, "0.05");
        let filter = loudnorm_filter(Some(&stats));
        assert!(filter.contains("I=-16"));
        assert!(filter.contains("measured_I=-21.05"));
        assert!(filter.contains("linear=true"));
        assert_eq!(loudnorm_filter(None), "loudnorm=I=-16:TP=-1.5:LRA=11");
        assert!(parse_loudnorm_json("sin json").is_none());

        let stderr = "[Parsed_volumedetect_0 @ 0001] max_volume: -4.5 dB\n[Parsed_volumedetect_0 @ 0001] histogram_0db: 0\n";
        assert_eq!(parse_max_volume(stderr), Some(-4.5));
        assert_eq!(parse_max_volume("nada"), None);
        assert_eq!(parse_max_volume("max_volume: -inf dB"), None);
        assert_eq!(peak_gain_db(-4.5), 3.5);
        assert_eq!(peak_gain_db(-1.0), 0.0);
        assert_eq!(peak_gain_db(10.0), -11.0);
    }
}

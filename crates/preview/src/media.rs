//! Modos de vídeo y audio: sondeo con ffprobe, filmstrip/forma de onda con ffmpeg,
//! timeline y reproductor del rango seleccionado (fotogramas + audio con `waveOut`).

use std::fmt;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use dux_ui::kit::{self, BannerKind};
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::{Theme, widgets};
use serde_json::Value;

use crate::common::{self, draw_button, fit_text, format_time_ms, tr, tr_args};
use crate::playback::{
    AUDIO_PLAY_RATE, AudioOutput, FfmpegSource, MAX_AUDIO_PLAY_MS, MAX_VIDEO_PLAY_MS, MediaSource,
    VIDEO_PLAY_FPS, WaveOut,
};
use crate::timeline::{Handle, TIMELINE_ID, TimeRangeState, draw_timeline, scrub_rect, track_rect};
use crate::{PreviewKind, PreviewRequest, PreviewValues};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Fotogramas que se extraen para la tira de vídeo.
pub const FILMSTRIP_FRAMES: usize = 12;
const FILMSTRIP_W: u32 = 240;
/// Columnas (pares mínimo/máximo) de la forma de onda.
pub const WAVEFORM_COLUMNS: usize = 1000;
/// Frecuencia de muestreo del PCM que se decodifica para la forma de onda.
pub const AUDIO_RATE: u32 = 8000;
/// Duración máxima de audio que se decodifica y se muestra (10 minutos).
pub const MAX_AUDIO_MS: u64 = 10 * 60 * 1000;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const FRAME_TIMEOUT: Duration = Duration::from_secs(10);
const WAVEFORM_TIMEOUT: Duration = Duration::from_secs(45);
/// Pasos de los botones «−1 s», «−0,1 s», «+0,1 s», «+1 s».
pub const STEP_DELTAS_MS: [i64; 4] = [-1000, -100, 100, 1000];

pub const TIME_ACTIVE_START: &str = "preview.time.active_start";
pub const TIME_ACTIVE_END: &str = "preview.time.active_end";
pub const TIME_STEP: &str = "preview.time.step";
pub const TIME_ALL: &str = "preview.time.all";
/// Región del botón Reproducir / Detener.
pub const TIME_PLAY: &str = "preview.play";
const VK_SPACE: u32 = 0x20;

/// Datos del archivo obtenidos con `ffprobe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaProbe {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub has_video: bool,
    pub has_audio: bool,
}

/// Fotograma de la tira de vídeo o de la reproducción.
#[derive(Clone, Debug)]
pub struct Frame {
    pub png: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

/// Error interno de ejecución de un sidecar (detalle solo para el log).
pub enum RunError {
    Timeout,
    Spawn(String),
    Failed { stderr: String },
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Timeout => f.write_str("tiempo de espera agotado"),
            RunError::Spawn(detail) => write!(f, "no se pudo lanzar ({detail})"),
            RunError::Failed { stderr } => write!(f, "código de error ({})", detail_line(stderr)),
        }
    }
}

/// Estado del reproductor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayPhase {
    Idle,
    /// El usuario pulsó Reproducir; la extracción se hace en el siguiente `tick`.
    Preparing,
    Playing,
}

fn value_f64(value: &Value, key: &str) -> Option<f64> {
    let parsed = match value.get(key)? {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (parsed.is_finite() && parsed >= 0.0).then_some(parsed)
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

/// Interpreta la salida JSON de `ffprobe -show_format -show_streams`.
pub fn parse_probe_json(json: &str) -> Result<MediaProbe, String> {
    let root: Value = serde_json::from_str(json)
        .map_err(|error| format!("respuesta de ffprobe no válida ({error})"))?;
    let mut duration = root
        .get("format")
        .and_then(|format| value_f64(format, "duration"));
    let mut fallback = 0.0_f64;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut has_video = false;
    let mut has_audio = false;
    if let Some(streams) = root.get("streams").and_then(Value::as_array) {
        for stream in streams {
            if let Some(seconds) = value_f64(stream, "duration") {
                fallback = fallback.max(seconds);
            }
            match stream.get("codec_type").and_then(Value::as_str) {
                Some("video") if !has_video => {
                    let attached_pic = stream
                        .get("disposition")
                        .and_then(|disposition| value_u64(disposition, "attached_pic"))
                        .unwrap_or(0);
                    if attached_pic == 1 {
                        continue;
                    }
                    has_video = true;
                    width = value_u64(stream, "width").unwrap_or(0) as u32;
                    height = value_u64(stream, "height").unwrap_or(0) as u32;
                }
                Some("audio") => has_audio = true,
                _ => {}
            }
        }
    }
    if duration.is_none() && fallback > 0.0 {
        duration = Some(fallback);
    }
    let duration_ms = (duration.unwrap_or(0.0) * 1000.0).round().max(0.0) as u64;
    if duration_ms == 0 {
        return Err(tr(
            "preview.error.duration",
            "No se pudo determinar la duración del archivo.",
        ));
    }
    Ok(MediaProbe {
        duration_ms,
        width,
        height,
        has_video,
        has_audio,
    })
}

/// Dimensiones de un PNG a partir de su cabecera IHDR.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

/// Calcula picos (mínimo y máximo por columna) normalizados a `-1..=1` a partir de PCM i16.
pub fn compute_peaks(samples: &[i16], columns: usize) -> Vec<(f32, f32)> {
    if columns == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![(0.0, 0.0); columns];
    }
    let mut peaks = Vec::with_capacity(columns);
    for column in 0..columns {
        let start = column * samples.len() / columns;
        let end = (((column + 1) * samples.len() / columns).max(start + 1)).min(samples.len());
        let mut low = 1.0_f32;
        let mut high = -1.0_f32;
        for &sample in &samples[start..end] {
            let value = (sample as f32 / 32768.0).clamp(-1.0, 1.0);
            low = low.min(value);
            high = high.max(value);
        }
        if high < low {
            low = 0.0;
            high = 0.0;
        }
        peaks.push((low, high));
    }
    peaks
}

/// Decodifica PCM `s16le` mono (se ignoran los bytes impares sobrantes).
pub fn decode_pcm_s16le(bytes: &[u8]) -> Vec<i16> {
    bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

fn detail_line(stderr: &str) -> String {
    let line = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("sin detalles");
    let mut text: String = line.chars().take(220).collect();
    if line.chars().count() > 220 {
        text.push('…');
    }
    text
}

/// Ruta del sidecar del proyecto; el texto de error es un detalle técnico (solo log).
pub(crate) fn sidecar_path(name: &str) -> Result<PathBuf, String> {
    dux_core::sidecars::resolve(name).ok_or_else(|| match name {
        "ffprobe" => tr(
            "preview.error.ffprobe_missing",
            "No se pudo analizar el archivo: falta el componente ffprobe del proyecto.",
        ),
        _ => tr(
            "preview.error.ffmpeg_missing",
            "No se pudo cargar la vista previa: falta el componente ffmpeg del proyecto.",
        ),
    })
}

/// Ejecuta un sidecar oculto, captura su salida estándar y aplica un tiempo máximo.
pub(crate) fn run_capture(
    program: &Path,
    args: &[String],
    timeout: Duration,
) -> Result<Vec<u8>, RunError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = command
        .spawn()
        .map_err(|error| RunError::Spawn(error.to_string()))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stdout.as_mut() {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    });
    let err_reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stderr.as_mut() {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_reader.join();
                let _ = err_reader.join();
                return Err(RunError::Spawn(error.to_string()));
            }
        }
    };
    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    match status {
        None => Err(RunError::Timeout),
        Some(status) if status.success() => Ok(stdout),
        Some(_) => Err(RunError::Failed {
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        }),
    }
}

fn run_error_message(error: RunError, spawn_key: (&str, &str), failed_key: (&str, &str)) -> String {
    match error {
        RunError::Timeout => tr("preview.error.timeout", "La operación tardó demasiado."),
        RunError::Spawn(detail) => tr_args(spawn_key.0, spawn_key.1, &[("detail", &detail)]),
        RunError::Failed { stderr } => tr_args(
            failed_key.0,
            failed_key.1,
            &[("detail", &detail_line(&stderr))],
        ),
    }
}

/// Sondea un archivo multimedia con el `ffprobe` del proyecto.
pub fn probe(path: &Path) -> Result<MediaProbe, String> {
    let ffprobe = sidecar_path("ffprobe")?;
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-print_format".to_string(),
        "json".to_string(),
        "-show_format".to_string(),
        "-show_streams".to_string(),
        path.to_string_lossy().into_owned(),
    ];
    match run_capture(&ffprobe, &args, PROBE_TIMEOUT) {
        Ok(bytes) => parse_probe_json(&String::from_utf8_lossy(&bytes)),
        Err(error) => Err(run_error_message(
            error,
            (
                "preview.error.probe_spawn",
                "No se pudo ejecutar ffprobe: {detail}",
            ),
            (
                "preview.error.probe_failed",
                "No se pudo analizar el archivo multimedia: {detail}",
            ),
        )),
    }
}

/// Extrae [`FILMSTRIP_FRAMES`] fotogramas repartidos a lo largo del vídeo.
fn extract_filmstrip(path: &Path, duration_ms: u64) -> Result<Vec<Frame>, String> {
    let ffmpeg = sidecar_path("ffmpeg")?;
    let duration_s = duration_ms as f64 / 1000.0;
    let source = path.to_string_lossy().into_owned();
    let mut frames = Vec::new();
    for index in 0..FILMSTRIP_FRAMES {
        // Muestreo en el centro de cada tramo para no pedir el último fotograma exacto.
        let seconds = duration_s * (index as f64 + 0.5) / FILMSTRIP_FRAMES as f64;
        let args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-ss".to_string(),
            format!("{seconds:.3}"),
            "-i".to_string(),
            source.clone(),
            "-frames:v".to_string(),
            "1".to_string(),
            "-an".to_string(),
            "-sn".to_string(),
            "-vf".to_string(),
            format!("scale={FILMSTRIP_W}:-2"),
            "-f".to_string(),
            "image2pipe".to_string(),
            "-vcodec".to_string(),
            "png".to_string(),
            "-".to_string(),
        ];
        match run_capture(&ffmpeg, &args, FRAME_TIMEOUT) {
            Ok(bytes) => {
                if let Some((w, h)) = png_dimensions(&bytes) {
                    frames.push(Frame { png: bytes, w, h });
                }
            }
            // Un fotograma que falle no invalida el resto de la tira.
            Err(RunError::Timeout) | Err(RunError::Failed { .. }) | Err(RunError::Spawn(_)) => {}
        }
    }
    if frames.is_empty() {
        return Err(tr(
            "preview.error.filmstrip",
            "No se pudieron extraer fotogramas del vídeo.",
        ));
    }
    Ok(frames)
}

/// Decodifica hasta `effective_ms` de audio a PCM mono de 8 kHz y calcula sus picos.
fn load_waveform(path: &Path, effective_ms: u64) -> Result<Vec<(f32, f32)>, String> {
    let ffmpeg = sidecar_path("ffmpeg")?;
    let seconds = (effective_ms as f64 / 1000.0).max(0.001);
    let args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-i".to_string(),
        path.to_string_lossy().into_owned(),
        "-vn".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        AUDIO_RATE.to_string(),
        "-t".to_string(),
        format!("{seconds:.3}"),
        "-f".to_string(),
        "s16le".to_string(),
        "-acodec".to_string(),
        "pcm_s16le".to_string(),
        "-".to_string(),
    ];
    let bytes = match run_capture(&ffmpeg, &args, WAVEFORM_TIMEOUT) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Err(run_error_message(
                error,
                (
                    "preview.error.ffmpeg_spawn",
                    "No se pudo ejecutar ffmpeg: {detail}",
                ),
                (
                    "preview.error.audio_decode",
                    "No se pudo decodificar el audio: {detail}",
                ),
            ));
        }
    };
    let samples = decode_pcm_s16le(&bytes);
    if samples.is_empty() {
        return Err(tr(
            "preview.error.no_audio",
            "El archivo no tiene audio o no se pudo decodificar.",
        ));
    }
    Ok(compute_peaks(&samples, WAVEFORM_COLUMNS))
}

enum MediaBackground {
    Filmstrip(Vec<Frame>),
    Waveform(Vec<(f32, f32)>),
}

/// Estado de los modos de vídeo y audio.
pub(crate) struct MediaState {
    /// Vídeo (true) o audio (false).
    video: bool,
    path: PathBuf,
    has_audio: bool,
    background: MediaBackground,
    pub(crate) range: TimeRangeState,
    /// Rango inicial cuando el visor admite edición (`applicable`); en un visor puro es `None`.
    baseline: Option<(u64, u64)>,
    applicable: bool,
    warning: Option<String>,
    track_rect: Option<Rect>,
    timeline_card: Option<Rect>,
    /// Posición explorada con la regla (fotograma mostrado en el monitor sin reproducir).
    scrub_ms: Option<u64>,
    scrub_drag: bool,
    // Reproductor.
    source: Box<dyn MediaSource>,
    output: Box<dyn AudioOutput>,
    phase: PlayPhase,
    play_started: Option<Instant>,
    play_origin_ms: u64,
    play_duration_ms: u64,
    play_elapsed_ms: u64,
    playhead_ms: Option<u64>,
    play_frames: Vec<Frame>,
    notice: Option<String>,
}

impl Drop for MediaState {
    fn drop(&mut self) {
        self.output.stop();
    }
}

impl MediaState {
    pub fn load(request: &PreviewRequest) -> Result<(Self, String), String> {
        let path = &request.path;
        common::readable_file_size(path)?;
        let probe = probe(path)?;
        let initial = match &request.initial {
            PreviewValues::TimeRange { start_ms, end_ms } => Some((*start_ms, *end_ms)),
            _ => None,
        };
        let applicable = initial.is_some();
        let video = matches!(request.kind, PreviewKind::Video);
        match request.kind {
            PreviewKind::Video => {
                if !probe.has_video {
                    return Err(tr(
                        "preview.error.no_video",
                        "El archivo no tiene pista de vídeo.",
                    ));
                }
                let frames = extract_filmstrip(path, probe.duration_ms)?;
                let duration = probe.duration_ms;
                let range = TimeRangeState::new(duration, initial);
                let baseline = applicable.then_some((range.start_ms, range.end_ms));
                let resolution = if probe.width > 0 && probe.height > 0 {
                    format!(" · {} × {}", probe.width, probe.height)
                } else {
                    String::new()
                };
                let subtitle = format!(
                    "{} · {} · {}{}",
                    common::file_name(path),
                    tr("preview.kind.video", "Vídeo"),
                    format_time_ms(duration),
                    resolution,
                );
                let state = Self {
                    video,
                    path: path.clone(),
                    has_audio: probe.has_audio,
                    background: MediaBackground::Filmstrip(frames),
                    range,
                    baseline,
                    applicable,
                    warning: None,
                    track_rect: None,
                    timeline_card: None,
                    scrub_ms: None,
                    scrub_drag: false,
                    source: Box::new(FfmpegSource),
                    output: Box::new(WaveOut::new()),
                    phase: PlayPhase::Idle,
                    play_started: None,
                    play_origin_ms: 0,
                    play_duration_ms: 0,
                    play_elapsed_ms: 0,
                    playhead_ms: None,
                    play_frames: Vec::new(),
                    notice: None,
                };
                Ok((state, subtitle))
            }
            PreviewKind::Audio => {
                if !probe.has_audio {
                    return Err(tr(
                        "preview.error.no_audio",
                        "El archivo no tiene audio o no se pudo decodificar.",
                    ));
                }
                let effective = probe.duration_ms.min(MAX_AUDIO_MS);
                let peaks = load_waveform(path, effective)?;
                let warning = (probe.duration_ms > MAX_AUDIO_MS).then(|| {
                    tr_args(
                        "preview.audio.long_warning",
                        "Audio largo: la vista previa y el rango cubren solo los primeros {minutes} minutos.",
                        &[("minutes", &(MAX_AUDIO_MS / 60_000).to_string())],
                    )
                });
                let range = TimeRangeState::new(effective, initial);
                let baseline = applicable.then_some((range.start_ms, range.end_ms));
                let subtitle = format!(
                    "{} · {} · {}",
                    common::file_name(path),
                    tr("preview.kind.audio", "Audio"),
                    format_time_ms(effective),
                );
                let state = Self {
                    video,
                    path: path.clone(),
                    has_audio: true,
                    background: MediaBackground::Waveform(peaks),
                    range,
                    baseline,
                    applicable,
                    warning,
                    track_rect: None,
                    timeline_card: None,
                    scrub_ms: None,
                    scrub_drag: false,
                    source: Box::new(FfmpegSource),
                    output: Box::new(WaveOut::new()),
                    phase: PlayPhase::Idle,
                    play_started: None,
                    play_origin_ms: 0,
                    play_duration_ms: 0,
                    play_elapsed_ms: 0,
                    playhead_ms: None,
                    play_frames: Vec::new(),
                    notice: None,
                };
                Ok((state, subtitle))
            }
            _ => Err(tr(
                "preview.error.media_kind",
                "Este tipo de vista previa no admite medios.",
            )),
        }
    }

    #[cfg(test)]
    pub(crate) fn background_len(&self) -> usize {
        match &self.background {
            MediaBackground::Filmstrip(frames) => frames.len(),
            MediaBackground::Waveform(peaks) => peaks.len(),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_video(&self) -> bool {
        self.video
    }

    #[cfg(test)]
    pub(crate) fn phase(&self) -> PlayPhase {
        self.phase
    }

    #[cfg(test)]
    pub(crate) fn playhead_ms(&self) -> Option<u64> {
        self.playhead_ms
    }

    #[cfg(test)]
    pub(crate) fn scrub_ms(&self) -> Option<u64> {
        self.scrub_ms
    }

    #[cfg(test)]
    pub(crate) fn effective_playhead(&self) -> Option<u64> {
        if self.phase == PlayPhase::Playing {
            self.playhead_ms.or(self.scrub_ms)
        } else {
            self.scrub_ms
        }
    }

    #[cfg(test)]
    pub(crate) fn is_scrub_drag(&self) -> bool {
        self.scrub_drag
    }

    #[cfg(test)]
    pub(crate) fn monitor_frame_png(&self) -> Option<Vec<u8>> {
        self.monitor_frame().map(|frame| frame.png.clone())
    }

    #[cfg(test)]
    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn play_frame_count(&self) -> usize {
        self.play_frames.len()
    }

    #[cfg(test)]
    pub(crate) fn inject_playback(
        &mut self,
        source: Box<dyn MediaSource>,
        output: Box<dyn AudioOutput>,
    ) {
        self.source = source;
        self.output = output;
    }

    pub fn apply_state(&self) -> Option<bool> {
        if !self.applicable {
            return None;
        }
        let baseline = self.baseline?;
        Some((self.range.start_ms, self.range.end_ms) != baseline)
    }

    pub fn apply(&self) -> Option<PreviewValues> {
        if self.apply_state() == Some(true) {
            Some(self.range.values())
        } else {
            None
        }
    }

    pub fn status(&self) -> (String, bool) {
        // Los tiempos ya se muestran en la cabecera de la pista: el pie no repite el resumen.
        (String::new(), false)
    }

    /// `true` mientras hay una reproducción o preparación en curso (main debe llamar a `tick`).
    pub fn wants_ticks(&self) -> bool {
        self.phase != PlayPhase::Idle
    }

    /// Detiene la salida de audio y reinicia el estado visual del reproductor.
    fn stop_playback(&mut self) {
        self.output.stop();
        self.phase = PlayPhase::Idle;
        self.play_started = None;
        self.play_origin_ms = 0;
        self.play_duration_ms = 0;
        self.play_elapsed_ms = 0;
        self.playhead_ms = None;
        self.play_frames.clear();
    }

    /// Detiene la reproducción (al cerrar la ventana o cambiar de contenido).
    pub(crate) fn stop(&mut self) {
        self.stop_playback();
    }

    fn toggle_playback(&mut self) -> bool {
        match self.phase {
            PlayPhase::Preparing => false,
            PlayPhase::Playing => {
                self.stop_playback();
                true
            }
            PlayPhase::Idle => {
                self.notice = None;
                // La reproducción arranca desde el inicio de la selección, no del scrub.
                self.scrub_ms = None;
                self.scrub_drag = false;
                self.phase = PlayPhase::Preparing;
                true
            }
        }
    }

    /// Cabeza visible: la de reproducción mientras suena o la del scrub en reposo.
    fn visible_playhead(&self) -> Option<u64> {
        if self.phase == PlayPhase::Playing {
            self.playhead_ms.or(self.scrub_ms)
        } else {
            self.scrub_ms
        }
    }

    /// Ajusta la vista previa al tirador que se arrastra o edita (fotograma del corte).
    fn sync_scrub_to_drag(&mut self) {
        if let Some(handle) = self.range.drag {
            self.scrub_ms = Some(match handle {
                Handle::Start => self.range.start_ms,
                Handle::End => self.range.end_ms,
            });
        } else if self.range.range_drag.is_some() {
            self.scrub_ms = Some(self.range.start_ms);
        }
    }

    fn sync_scrub_to_active(&mut self) {
        self.scrub_ms = Some(match self.range.active {
            Handle::Start => self.range.start_ms,
            Handle::End => self.range.end_ms,
        });
    }

    /// Si el usuario cambia el rango mientras suena, se detiene y libera el dispositivo.
    fn range_changed(&mut self, before: (u64, u64)) {
        if before != (self.range.start_ms, self.range.end_ms) {
            if self.phase != PlayPhase::Idle {
                self.stop_playback();
            }
            self.notice = None;
        }
    }

    /// Avanza la reproducción. Devuelve `true` si cambió el estado y hay que repintar.
    pub fn tick(&mut self) -> bool {
        match self.phase {
            PlayPhase::Idle => false,
            PlayPhase::Preparing => {
                self.prepare_playback();
                true
            }
            PlayPhase::Playing => {
                let elapsed = self
                    .play_started
                    .map(|started| started.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                if elapsed >= self.play_duration_ms {
                    self.stop_playback();
                } else {
                    self.play_elapsed_ms = elapsed;
                    let head = self.play_origin_ms.saturating_add(elapsed).min(
                        self.play_origin_ms
                            .saturating_add(self.play_duration_ms.saturating_sub(1)),
                    );
                    self.playhead_ms = Some(head);
                }
                true
            }
        }
    }

    /// Extrae el tramo y arranca la reproducción (síncrono y acotado: 10 s de vídeo o 15 s de audio).
    fn prepare_playback(&mut self) {
        let (origin, selected) = if self.applicable {
            (self.range.start_ms, self.range.selected_ms())
        } else {
            (0, self.range.duration_ms)
        };
        let limit = if self.video {
            MAX_VIDEO_PLAY_MS
        } else {
            MAX_AUDIO_PLAY_MS
        };
        let duration = selected.min(limit);
        let mut notices: Vec<String> = Vec::new();
        if selected > limit {
            notices.push(if self.video {
                tr(
                    "preview.play.trimmed_video",
                    "El tramo supera los 10 s: se reproducen los primeros 10 s.",
                )
            } else {
                tr(
                    "preview.play.trimmed_audio",
                    "El tramo supera los 15 s: se reproducen los primeros 15 s.",
                )
            });
        }
        let audio_error = tr(
            "preview.error.play_audio",
            "No se pudo reproducir el audio.",
        );
        let video_error = tr(
            "preview.error.play_video",
            "No se pudo reproducir el vídeo.",
        );
        if duration == 0 {
            self.phase = PlayPhase::Idle;
            self.notice = (!notices.is_empty()).then(|| notices.join(" · "));
            return;
        }
        if self.video {
            let frames = match self.source.extract_frames(&self.path, origin, duration) {
                Ok(frames) if !frames.is_empty() => Ok(frames),
                Ok(_) => Err("sin fotogramas".to_string()),
                Err(detail) => Err(detail),
            };
            match frames {
                Ok(frames) => self.play_frames = frames,
                Err(detail) => {
                    common::log_detail(
                        &format!("reproducir vídeo {}", self.path.display()),
                        &detail,
                    );
                    notices.push(video_error);
                    self.phase = PlayPhase::Idle;
                    self.notice = Some(notices.join(" · "));
                    return;
                }
            }
            // El vídeo sigue sin sonido si el audio falla.
            if self.has_audio {
                match self
                    .source
                    .decode_audio(&self.path, origin, duration, AUDIO_PLAY_RATE)
                {
                    Ok(pcm) if !pcm.is_empty() => {
                        if let Err(detail) = self.output.play(&pcm, AUDIO_PLAY_RATE) {
                            common::log_detail(
                                &format!("reproducir audio de vídeo {}", self.path.display()),
                                &detail,
                            );
                            notices.push(audio_error);
                        }
                    }
                    Ok(_) => {
                        common::log_detail(
                            &format!("reproducir audio de vídeo {}", self.path.display()),
                            "ffmpeg no devolvió audio",
                        );
                        notices.push(audio_error);
                    }
                    Err(detail) => {
                        common::log_detail(
                            &format!("reproducir audio de vídeo {}", self.path.display()),
                            &detail,
                        );
                        notices.push(audio_error);
                    }
                }
            }
        } else {
            let decoded =
                match self
                    .source
                    .decode_audio(&self.path, origin, duration, AUDIO_PLAY_RATE)
                {
                    Ok(pcm) if !pcm.is_empty() => Ok(pcm),
                    Ok(_) => Err("ffmpeg no devolvió audio".to_string()),
                    Err(detail) => Err(detail),
                };
            match decoded {
                Ok(pcm) => {
                    if let Err(detail) = self.output.play(&pcm, AUDIO_PLAY_RATE) {
                        common::log_detail(
                            &format!("reproducir audio {}", self.path.display()),
                            &detail,
                        );
                        notices.push(audio_error);
                        self.phase = PlayPhase::Idle;
                        self.notice = Some(notices.join(" · "));
                        return;
                    }
                }
                Err(detail) => {
                    common::log_detail(
                        &format!("reproducir audio {}", self.path.display()),
                        &detail,
                    );
                    notices.push(audio_error);
                    self.phase = PlayPhase::Idle;
                    self.notice = Some(notices.join(" · "));
                    return;
                }
            }
        }
        self.phase = PlayPhase::Playing;
        self.play_origin_ms = origin;
        self.play_duration_ms = duration;
        self.play_elapsed_ms = 0;
        self.playhead_ms = Some(origin);
        self.play_started = Some(Instant::now());
        self.notice = (!notices.is_empty()).then(|| notices.join(" · "));
    }

    /// Fotograma visible en el recuadro de vídeo: el de reproducción, el de la posición
    /// explorada con la regla (`scrub_ms`) o el póster del inicio del tramo.
    fn monitor_frame(&self) -> Option<&Frame> {
        if !self.video {
            return None;
        }
        if self.phase == PlayPhase::Playing && !self.play_frames.is_empty() {
            let index = ((self
                .play_elapsed_ms
                .saturating_mul(u64::from(VIDEO_PLAY_FPS)))
                / 1000) as usize;
            return self.play_frames.get(index.min(self.play_frames.len() - 1));
        }
        let MediaBackground::Filmstrip(frames) = &self.background else {
            return None;
        };
        if frames.is_empty() {
            return None;
        }
        let time = self.scrub_ms.unwrap_or(self.range.start_ms);
        if self.range.duration_ms == 0 {
            return frames.first();
        }
        // Cada fotograma de la tira representa el centro de su tramo: se elige el tramo
        // que contiene el tiempo pedido (el último si cae en el borde final).
        let fraction = (time as f64 / self.range.duration_ms as f64).clamp(0.0, 0.999_999);
        let index = ((fraction * frames.len() as f64).floor() as usize).min(frames.len() - 1);
        frames.get(index)
    }

    pub fn click(&mut self, id: &'static str, extra: u64, x: f32, y: f32) -> bool {
        if id == TIME_PLAY {
            return self.toggle_playback();
        }
        if !self.applicable {
            return false;
        }
        let before = (self.range.start_ms, self.range.end_ms);
        let changed = match id {
            TIMELINE_ID => match (self.timeline_card, self.track_rect) {
                (Some(card), Some(track)) if scrub_rect(card).contains(x, y) => {
                    self.range.release();
                    self.scrub_drag = true;
                    if self.phase != PlayPhase::Idle {
                        self.stop_playback();
                    }
                    self.scrub_ms = Some(self.range.ms_at_x(x, track));
                    true
                }
                (_, Some(track)) => {
                    self.scrub_drag = false;
                    let pressed = self.range.press(x, track);
                    self.sync_scrub_to_drag();
                    pressed
                }
                _ => false,
            },
            TIME_ACTIVE_START => {
                let changed = self.range.active != Handle::Start;
                self.range.active = Handle::Start;
                changed
            }
            TIME_ACTIVE_END => {
                let changed = self.range.active != Handle::End;
                self.range.active = Handle::End;
                changed
            }
            TIME_STEP => {
                let Some(&delta) = STEP_DELTAS_MS.get(extra as usize) else {
                    return false;
                };
                let changed = self.range.nudge(self.range.active, delta);
                if changed {
                    self.sync_scrub_to_active();
                }
                changed
            }
            TIME_ALL => {
                let changed = self.range.set_full();
                if changed {
                    self.scrub_ms = None;
                }
                changed
            }
            _ => false,
        };
        if changed && before != (self.range.start_ms, self.range.end_ms) {
            self.range_changed(before);
        }
        changed
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, held: bool) -> bool {
        if self.scrub_drag {
            if !held {
                self.scrub_drag = false;
                return true;
            }
            let Some(track) = self.track_rect else {
                return false;
            };
            let ms = self.range.ms_at_x(x, track);
            let changed = self.scrub_ms != Some(ms);
            self.scrub_ms = Some(ms);
            return changed;
        }
        if !self.applicable {
            return false;
        }
        let before = (self.range.start_ms, self.range.end_ms);
        let dragging = self.range.drag.is_some() || self.range.range_drag.is_some();
        let mut changed = false;
        if (dragging || held)
            && let Some(track) = self.track_rect
        {
            changed = self.range.drag_to(x, held, track);
            if changed {
                self.sync_scrub_to_drag();
            }
        }
        if !held {
            // Al soltar (o sin arrastre) se actualiza el resaltado por hover.
            let hovered = match (self.timeline_card, self.track_rect) {
                (Some(card), Some(track)) if card.contains(x, y) => {
                    self.range.update_hover(x, track)
                }
                _ => self.range.clear_hover(),
            };
            changed |= hovered;
        }
        if before != (self.range.start_ms, self.range.end_ms) {
            self.range_changed(before);
        }
        changed
    }

    pub fn end_drag(&mut self) -> bool {
        let was_scrub = std::mem::take(&mut self.scrub_drag);
        if !self.applicable {
            return was_scrub;
        }
        self.range.release() || was_scrub
    }

    pub fn wheel(&mut self, _delta: i32, _pointer: (f32, f32)) -> bool {
        false
    }

    pub fn key(&mut self, vk: u32, shift: bool) -> bool {
        if vk == VK_SPACE {
            return self.toggle_playback();
        }
        if !self.applicable {
            return false;
        }
        let before = (self.range.start_ms, self.range.end_ms);
        let changed = self.range.key(vk, shift);
        if changed {
            self.sync_scrub_to_active();
            self.range_changed(before);
        }
        changed
    }

    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        body: Rect,
        hover: Option<(&'static str, u64)>,
    ) -> dux_ui::Result<()> {
        let inner = Rect::new(
            body.x + 24.0,
            body.y + 16.0,
            (body.w - 48.0).max(0.0),
            (body.h - 32.0).max(0.0),
        );
        if inner.w < 80.0 || inner.h < 80.0 {
            self.track_rect = None;
            self.timeline_card = None;
            return Ok(());
        }
        let editable = self.applicable;
        let playhead = self.visible_playhead();
        let mut top = inner.y;
        if let Some(warning) = &self.warning {
            let height = kit::draw_banner(
                painter,
                theme,
                Rect::new(inner.x, top, inner.w, 0.0),
                BannerKind::Warning,
                warning,
            )?;
            top += height + 10.0;
        }
        let avail = (inner.y + inner.h - top).max(0.0);
        let labels_h = 42.0;
        let gap_labels = 6.0;
        let gap_card = 10.0;
        let controls_h = 36.0;
        let notice_h = if self.notice.is_some() { 24.0 } else { 0.0 };
        let keys_h = if editable { 22.0 } else { 0.0 };
        let fixed = labels_h + gap_labels + gap_card + controls_h + notice_h + keys_h;
        let (monitor_h, card_h, total_h) = if self.video {
            let card = 150.0_f32.min((avail - fixed - 8.0).max(96.0));
            let spare = (avail - fixed - card - 10.0).clamp(0.0, 280.0);
            let monitor = if spare >= 60.0 { spare } else { 0.0 };
            let extra_gap = if monitor > 0.0 { 10.0 } else { 0.0 };
            (monitor, card, monitor + extra_gap + fixed + card)
        } else {
            let card = (avail - fixed).clamp(110.0, 340.0);
            (0.0, card, fixed + card)
        };
        let block_top = top + ((avail - total_h) / 2.0).max(0.0);
        let mut y = block_top;

        if self.video && monitor_h > 0.0 {
            let box_h = monitor_h;
            let box_w = (box_h * 16.0 / 9.0).min(inner.w);
            let monitor_rect = Rect::new(inner.x + (inner.w - box_w) / 2.0, y, box_w, box_h);
            self.draw_monitor(painter, theme, monitor_rect)?;
            y += box_h + 10.0;
        }

        // 1) Etiquetas: Inicio · duración/posición actual · Fin.
        let col_w = inner.w / 3.0;
        let center = match playhead {
            Some(position) => (
                tr("preview.play.position", "Posición").to_uppercase(),
                format!(
                    "{} / {}",
                    format_time_ms(position),
                    format_time_ms(self.range.selected_ms())
                ),
                Align::Center,
                13.5,
                700,
            ),
            None => (
                tr("preview.time.selected", "Duración seleccionada").to_uppercase(),
                format_time_ms(self.range.selected_ms()),
                Align::Center,
                17.0,
                700,
            ),
        };
        let entries = [
            (
                tr("preview.time.start", "Inicio").to_uppercase(),
                format_time_ms(self.range.start_ms),
                Align::Left,
                15.0,
                600,
            ),
            center,
            (
                tr("preview.time.end", "Fin").to_uppercase(),
                format_time_ms(self.range.end_ms),
                Align::Right,
                15.0,
                600,
            ),
        ];
        for (index, (label, value, align, size, weight)) in entries.into_iter().enumerate() {
            let cx = inner.x + col_w * index as f32;
            painter.text(
                &label,
                Rect::new(cx, y, col_w, 16.0),
                TextStyle::new(10.5, 700, theme.muted, align),
            )?;
            let value = fit_text(painter, &value, (col_w - 8.0).max(0.0), size, weight);
            painter.text(
                &value,
                Rect::new(cx, y + 18.0, col_w, 24.0),
                TextStyle::new(size, weight, theme.text, align).with_mono(),
            )?;
        }
        y += labels_h + gap_labels;

        // 2) Tarjeta de línea de tiempo con la tira de fotogramas o la forma de onda.
        let card = Rect::new(inner.x, y, inner.w, card_h);
        self.timeline_card = Some(card);
        self.track_rect = editable.then(|| track_rect(card));
        {
            let range = &self.range;
            let background = &self.background;
            draw_timeline(
                painter,
                theme,
                card,
                range,
                editable,
                playhead,
                hover == Some((TIMELINE_ID, 0)),
                |painter, rect| draw_background(painter, theme, rect, background),
            )?;
        }
        y += card_h + gap_card;

        // 3) Controles: Reproducir/Detener, tirador activo, pasos homogéneos y rango completo.
        let ctrl_y = y;
        let (play_label, play_glyph, primary, enabled) = match self.phase {
            PlayPhase::Preparing => (
                tr("preview.play.preparing", "Preparando…"),
                "\u{E768}",
                true,
                false,
            ),
            PlayPhase::Playing => (tr("preview.play.stop", "Detener"), "\u{E71A}", false, true),
            PlayPhase::Idle => (
                tr("preview.play.play", "Reproducir"),
                "\u{E768}",
                true,
                true,
            ),
        };
        let play_w = (painter.measure_text(&play_label, 12.5, 600) + 13.0 + 6.0 + 34.0).max(128.0);
        let play_rect = Rect::new(inner.x, ctrl_y, play_w, controls_h);
        common::draw_button_icon(
            painter,
            theme,
            TIME_PLAY,
            0,
            play_rect,
            play_glyph,
            &play_label,
            primary,
            enabled,
            hover == Some((TIME_PLAY, 0)),
        )?;
        let mut x = play_rect.x + play_rect.w + 12.0;
        if editable {
            let seg_w = 164.0_f32.min((inner.w * 0.24).max(112.0));
            let start_label = tr("preview.time.start", "Inicio");
            let end_label = tr("preview.time.end", "Fin");
            widgets::segmented(
                painter,
                theme,
                TIME_ACTIVE_START,
                &[TIME_ACTIVE_START, TIME_ACTIVE_END],
                Rect::new(x, ctrl_y, seg_w, controls_h),
                &[start_label.as_str(), end_label.as_str()],
                usize::from(self.range.active == Handle::End),
            )?;
            x += seg_w + 10.0;
            let step_labels = [
                tr("preview.time.minus_1s", "−1 s"),
                tr("preview.time.minus_01s", "−0,1 s"),
                tr("preview.time.plus_01s", "+0,1 s"),
                tr("preview.time.plus_1s", "+1 s"),
            ];
            let widest = step_labels
                .iter()
                .map(|label| painter.measure_text(label, 12.0, 600))
                .fold(0.0_f32, f32::max);
            let step_w = widest + 20.0;
            let all_label = tr("preview.time.full", "Todo");
            let all_w = painter.measure_text(&all_label, 12.5, 600) + 28.0;
            let all_x = inner.x + inner.w - all_w;
            // Los pasos nunca pisan el botón «Todo»: si no caben todos, se omiten los últimos.
            let step_limit = (all_x - 6.0).max(x);
            for (index, label) in step_labels.iter().enumerate() {
                if x + step_w > step_limit + 0.5 {
                    break;
                }
                draw_button(
                    painter,
                    theme,
                    TIME_STEP,
                    index as u64,
                    Rect::new(x, ctrl_y + 2.0, step_w, 32.0),
                    label,
                    false,
                    true,
                    hover == Some((TIME_STEP, index as u64)),
                )?;
                x += step_w + 6.0;
            }
            if all_x >= inner.x + 0.5 {
                draw_button(
                    painter,
                    theme,
                    TIME_ALL,
                    0,
                    Rect::new(all_x, ctrl_y, all_w, controls_h),
                    &all_label,
                    false,
                    true,
                    hover == Some((TIME_ALL, 0)),
                )?;
            }
        }
        y = ctrl_y + controls_h;

        // 4) Aviso discreto de límite o fallo de reproducción.
        if let Some(notice) = &self.notice {
            y += 6.0;
            let line = fit_text(painter, notice, inner.w, 11.5, 500);
            painter.text(
                &line,
                Rect::new(inner.x, y, inner.w, 18.0),
                TextStyle::new(11.5, 500, theme.warning(), Align::Left),
            )?;
            y += 18.0;
        }

        // 5) Ayuda corta de teclado (solo si el rango es editable).
        if editable {
            y += 6.0;
            let keys = fit_text(
                painter,
                &tr(
                    "preview.time.keys",
                    "Espacio: reproducir · ←/→: 0,1 s · Mayús: 1 s · Arrastra el centro: mover · Regla: ver fotograma",
                ),
                inner.w,
                11.0,
                400,
            );
            painter.text(
                &keys,
                Rect::new(inner.x, y, inner.w, 16.0),
                TextStyle::new(11.0, 400, theme.muted, Align::Left),
            )?;
        }
        Ok(())
    }

    fn draw_monitor(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
    ) -> dux_ui::Result<()> {
        painter.rounded_rect(rect, 12.0, theme.track)?;
        painter.round_rect_stroke(rect, 12.0, 1.0, theme.border)?;
        let Some(frame) = self.monitor_frame() else {
            return Ok(());
        };
        if frame.w == 0 || frame.h == 0 {
            return Ok(());
        }
        let pad = 6.0;
        let avail_w = (rect.w - pad * 2.0).max(1.0);
        let avail_h = (rect.h - pad * 2.0).max(1.0);
        let scale = (avail_w / frame.w as f32).min(avail_h / frame.h as f32);
        let iw = (frame.w as f32 * scale).max(1.0);
        let ih = (frame.h as f32 * scale).max(1.0);
        let image = Rect::new(
            rect.x + (rect.w - iw) / 2.0,
            rect.y + (rect.h - ih) / 2.0,
            iw,
            ih,
        );
        painter.push_clip(Rect::new(
            rect.x + 1.0,
            rect.y + 1.0,
            (rect.w - 2.0).max(0.0),
            (rect.h - 2.0).max(0.0),
        ));
        painter.image(image, 6.0, &frame.png)?;
        painter.pop_clip();
        Ok(())
    }
}

fn draw_background(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    background: &MediaBackground,
) -> dux_ui::Result<()> {
    match background {
        MediaBackground::Filmstrip(frames) => {
            if frames.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return Ok(());
            }
            let slot_w = rect.w / frames.len() as f32;
            for (index, frame) in frames.iter().enumerate() {
                if frame.w == 0 || frame.h == 0 {
                    continue;
                }
                let center_x = rect.x + (index as f32 + 0.5) * slot_w;
                let avail_w = (slot_w - 2.0).max(1.0);
                let avail_h = (rect.h - 6.0).max(1.0);
                let scale = (avail_w / frame.w as f32).min(avail_h / frame.h as f32);
                let w = (frame.w as f32 * scale).max(1.0);
                let h = (frame.h as f32 * scale).max(1.0);
                let image = Rect::new(center_x - w / 2.0, rect.y + (rect.h - h) / 2.0, w, h);
                painter.image(image, 6.0, &frame.png)?;
            }
        }
        MediaBackground::Waveform(peaks) => {
            if peaks.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return Ok(());
            }
            let center_y = rect.y + rect.h / 2.0;
            painter.hline(
                rect.x,
                center_y,
                rect.w,
                1.0,
                theme.muted_faint.with_alpha(80),
            )?;
            let cols = ((rect.w / 2.0).floor() as usize).clamp(1, 480);
            let bar_w = rect.w / cols as f32;
            let half = (rect.h * 0.42).max(1.0);
            for col in 0..cols {
                let start = col * peaks.len() / cols;
                let end = (((col + 1) * peaks.len() / cols).max(start + 1)).min(peaks.len());
                let mut low = 0.0_f32;
                let mut high = 0.0_f32;
                for &(min, max) in &peaks[start..end] {
                    low = low.min(min);
                    high = high.max(max);
                }
                let top = center_y - high * half;
                let bottom = center_y - low * half;
                let height = (bottom - top).max(1.5);
                let x = rect.x + col as f32 * bar_w;
                painter.rounded_rect(
                    Rect::new(x, top, (bar_w - 0.7).max(1.0), height),
                    0.9,
                    theme.load,
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/media_tests.rs"]
mod tests;

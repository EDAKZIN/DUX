//! Modos de vídeo y audio: sondeo con ffprobe, filmstrip/forma de onda con ffmpeg y timeline.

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
use crate::timeline::{Handle, TIMELINE_ID, TimeRangeState, draw_timeline, track_rect};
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

/// Datos del archivo obtenidos con `ffprobe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaProbe {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub has_video: bool,
    pub has_audio: bool,
}

/// Fotograma de la tira de vídeo.
#[derive(Clone, Debug)]
pub struct Frame {
    pub png: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

enum RunError {
    Timeout,
    Spawn(String),
    Failed { stderr: String },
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

fn sidecar_path(name: &str) -> Result<PathBuf, String> {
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
fn run_capture(program: &Path, args: &[String], timeout: Duration) -> Result<Vec<u8>, RunError> {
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
    background: MediaBackground,
    pub(crate) range: TimeRangeState,
    baseline: (u64, u64),
    warning: Option<String>,
    track_rect: Option<Rect>,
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
                let baseline = (range.start_ms, range.end_ms);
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
                    background: MediaBackground::Filmstrip(frames),
                    range,
                    baseline,
                    warning: None,
                    track_rect: None,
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
                let baseline = (range.start_ms, range.end_ms);
                let subtitle = format!(
                    "{} · {} · {}",
                    common::file_name(path),
                    tr("preview.kind.audio", "Audio"),
                    format_time_ms(effective),
                );
                let state = Self {
                    background: MediaBackground::Waveform(peaks),
                    range,
                    baseline,
                    warning,
                    track_rect: None,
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

    pub fn apply_state(&self) -> Option<bool> {
        Some((self.range.start_ms, self.range.end_ms) != self.baseline)
    }

    pub fn apply(&self) -> Option<PreviewValues> {
        if self.apply_state() == Some(true) {
            Some(self.range.values())
        } else {
            None
        }
    }

    pub fn status(&self) -> (String, bool) {
        (
            tr_args(
                "preview.time.summary",
                "{start} – {end} · {duration}",
                &[
                    ("start", &format_time_ms(self.range.start_ms)),
                    ("end", &format_time_ms(self.range.end_ms)),
                    ("duration", &format_time_ms(self.range.selected_ms())),
                ],
            ),
            false,
        )
    }

    pub fn click(&mut self, id: &'static str, extra: u64, x: f32, _y: f32) -> bool {
        match id {
            TIMELINE_ID => match self.track_rect {
                Some(track) => self.range.press(x, track),
                None => false,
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
                self.range.nudge(self.range.active, delta)
            }
            TIME_ALL => self.range.set_full(),
            _ => false,
        }
    }

    pub fn pointer_move(&mut self, x: f32, _y: f32, held: bool) -> bool {
        match self.track_rect {
            Some(track) => self.range.drag_to(x, held, track),
            None => false,
        }
    }

    pub fn end_drag(&mut self) -> bool {
        self.range.release()
    }

    pub fn wheel(&mut self, _delta: i32, _pointer: (f32, f32)) -> bool {
        false
    }

    pub fn key(&mut self, vk: u32, shift: bool) -> bool {
        self.range.key(vk, shift)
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
            body.y + 18.0,
            (body.w - 48.0).max(0.0),
            (body.h - 36.0).max(0.0),
        );
        if inner.w < 80.0 || inner.h < 80.0 {
            self.track_rect = None;
            return Ok(());
        }
        let mut top = inner.y;
        if let Some(warning) = &self.warning {
            let height = kit::draw_banner(
                painter,
                theme,
                Rect::new(inner.x, top, inner.w, 0.0),
                BannerKind::Warning,
                warning,
            )?;
            top += height + 12.0;
        }
        let avail_h = (inner.y + inner.h - top).max(0.0);
        // Altura de la tarjeta de la pista: se encoge si la ventana es baja.
        let fixed = 42.0 + 10.0 + 18.0 + 34.0 + 14.0 + 18.0;
        let card_h = (avail_h - fixed).clamp(96.0, 174.0);
        let block_h = 42.0 + 10.0 + card_h + 18.0 + 34.0 + 14.0 + 18.0;
        let block_top = top + ((avail_h - block_h) / 2.0).max(0.0);

        // 1) Etiquetas: Inicio · Duración seleccionada · Fin.
        let col_w = inner.w / 3.0;
        let entries = [
            (
                tr("preview.time.start", "Inicio").to_uppercase(),
                format_time_ms(self.range.start_ms),
                Align::Left,
                15.0,
                600,
            ),
            (
                tr("preview.time.selected", "Duración seleccionada").to_uppercase(),
                format_time_ms(self.range.selected_ms()),
                Align::Center,
                17.0,
                700,
            ),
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
                Rect::new(cx, block_top, col_w, 16.0),
                TextStyle::new(10.5, 700, theme.muted, align),
            )?;
            painter.text(
                &value,
                Rect::new(cx, block_top + 18.0, col_w, 24.0),
                TextStyle::new(size, weight, theme.text, align).with_mono(),
            )?;
        }

        // 2) Tarjeta de línea de tiempo con la tira de fotogramas o la forma de onda.
        let card = Rect::new(inner.x, block_top + 52.0, inner.w, card_h);
        self.track_rect = Some(track_rect(card));
        let range = &self.range;
        let background = &self.background;
        draw_timeline(painter, theme, card, range, false, |painter, rect| {
            draw_background(painter, theme, rect, background)
        })?;

        // 3) Controles: tirador activo, pasos y rango completo.
        let ctrl_y = card.y + card.h + 18.0;
        let ctrl_h = 34.0;
        let mut x = inner.x;
        let seg_w = 176.0_f32.min((inner.w * 0.32).max(96.0));
        let start_label = tr("preview.time.start", "Inicio");
        let end_label = tr("preview.time.end", "Fin");
        widgets::segmented(
            painter,
            theme,
            TIME_ACTIVE_START,
            &[TIME_ACTIVE_START, TIME_ACTIVE_END],
            Rect::new(x, ctrl_y, seg_w, ctrl_h),
            &[start_label.as_str(), end_label.as_str()],
            usize::from(self.range.active == Handle::End),
        )?;
        x += seg_w + 12.0;
        let step_labels = [
            tr("preview.time.minus_1s", "−1 s"),
            tr("preview.time.minus_01s", "−0,1 s"),
            tr("preview.time.plus_01s", "+0,1 s"),
            tr("preview.time.plus_1s", "+1 s"),
        ];
        for (index, label) in step_labels.iter().enumerate() {
            let width = painter.measure_text(label, 12.0, 600) + 20.0;
            if x + width > inner.x + inner.w + 0.5 {
                break;
            }
            draw_button(
                painter,
                theme,
                TIME_STEP,
                index as u64,
                Rect::new(x, ctrl_y, width, ctrl_h),
                label,
                false,
                true,
                hover == Some((TIME_STEP, index as u64)),
            )?;
            x += width + 6.0;
        }
        let all_label = tr("preview.time.full", "Todo");
        let all_w = painter.measure_text(&all_label, 12.5, 600) + 26.0;
        let all_x = inner.x + inner.w - all_w;
        if all_x >= x + 6.0 {
            draw_button(
                painter,
                theme,
                TIME_ALL,
                0,
                Rect::new(all_x, ctrl_y, all_w, ctrl_h),
                &all_label,
                false,
                true,
                hover == Some((TIME_ALL, 0)),
            )?;
        }

        // 4) Pista de ayuda.
        let hint_y = ctrl_y + ctrl_h + 14.0;
        if hint_y + 18.0 <= inner.y + inner.h + 0.5 {
            let hint = tr(
                "preview.time.hint",
                "Arrastra los tiradores o haz clic en la línea de tiempo para colocar el tirador activo. Con el teclado: ← → 0,1 s, Mayús 1 s, Inicio/Fin a los extremos.",
            );
            let hint = fit_text(painter, &hint, inner.w, 11.5, 400);
            painter.text(
                &hint,
                Rect::new(inner.x, hint_y, inner.w, 18.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
        }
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

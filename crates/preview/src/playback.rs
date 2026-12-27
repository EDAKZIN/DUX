//! Reproducción de la vista previa: salida de audio WinMM (`waveOut`) y extracción de
//! fotogramas y PCM con los sidecars de ffmpeg. Los rasgos permiten inyectar dobles en
//! las pruebas para no abrir nunca un dispositivo de audio real.

use std::time::Duration;

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, waveOutClose,
    waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
};
use windows::core::PSTR;

use crate::media::Frame;

/// Intervalo recomendado de `tick()` mientras la vista previa reproduce.
pub const PLAYBACK_TICK_MS: u32 = 33;
/// Frecuencia del PCM que se reproduce.
pub const AUDIO_PLAY_RATE: u32 = 44_100;
/// Duración máxima que se reproduce en audio (15 s).
pub const MAX_AUDIO_PLAY_MS: u64 = 15_000;
/// Duración máxima que se reproduce en vídeo (10 s).
pub const MAX_VIDEO_PLAY_MS: u64 = 10_000;
/// Fotogramas por segundo del vídeo reproducido.
pub const VIDEO_PLAY_FPS: u32 = 24;
/// Ancho al que se decodifican los fotogramas de reproducción.
pub const VIDEO_PLAY_WIDTH: u32 = 384;
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(30);
const DECODE_TIMEOUT: Duration = Duration::from_secs(15);

/// Salida de audio del reproductor. La implementación real usa WinMM `waveOut`.
pub trait AudioOutput {
    /// Corta lo que estuviera sonando y reproduce `samples` mono a `rate` Hz.
    fn play(&mut self, samples: &[i16], rate: u32) -> Result<(), String>;
    /// Detiene la reproducción y libera el dispositivo.
    fn stop(&mut self);
}

/// Fuente de medios del reproductor (ffmpeg en producción; dobles en pruebas). Es `Send +
/// Sync` porque la extracción se ejecuta en un hilo mientras la UI sigue respondiendo.
pub trait MediaSource: Send + Sync {
    /// Extrae fotogramas del tramo `[start_ms, start_ms + duration_ms)` a ~[`VIDEO_PLAY_FPS`] fps.
    fn extract_frames(
        &self,
        path: &std::path::Path,
        start_ms: u64,
        duration_ms: u64,
    ) -> Result<Vec<Frame>, String>;
    /// Decodifica PCM mono i16 del tramo `[start_ms, start_ms + duration_ms)` a `rate` Hz.
    fn decode_audio(
        &self,
        path: &std::path::Path,
        start_ms: u64,
        duration_ms: u64,
        rate: u32,
    ) -> Result<Vec<i16>, String>;
}

/// Dispositivo de salida WinMM (`winmm.dll`). Mantiene vivos el búfer y su cabecera
/// mientras el sistema los reproduce; `stop`/`Drop` lo detienen y liberan.
pub struct WaveOut {
    current: Option<WaveBuffer>,
}

struct WaveBuffer {
    handle: HWAVEOUT,
    header: Box<WAVEHDR>,
    // El puntero de `header.lpData` apunta a este búfer: no debe moverse ni liberarse antes.
    _data: Vec<u8>,
}

impl Default for WaveOut {
    fn default() -> Self {
        Self::new()
    }
}

impl WaveOut {
    pub fn new() -> Self {
        Self { current: None }
    }
}

impl AudioOutput for WaveOut {
    fn play(&mut self, samples: &[i16], rate: u32) -> Result<(), String> {
        self.stop();
        if samples.is_empty() {
            return Err("no hay muestras PCM para reproducir".to_string());
        }
        if rate == 0 {
            return Err("frecuencia de muestreo no válida".to_string());
        }
        let mut data = Vec::with_capacity(samples.len() * 2);
        for sample in samples {
            data.extend_from_slice(&sample.to_le_bytes());
        }
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEOUT::default();
        let open = unsafe {
            waveOutOpen(
                Some(&mut handle),
                WAVE_MAPPER,
                &format,
                None,
                None,
                CALLBACK_NULL,
            )
        };
        if open != 0 {
            return Err(format!("waveOutOpen devolvió {open}"));
        }
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(data.as_mut_ptr()),
            dwBufferLength: data.len() as u32,
            ..Default::default()
        });
        let prepare =
            unsafe { waveOutPrepareHeader(handle, header.as_mut(), size_of::<WAVEHDR>() as u32) };
        if prepare != 0 {
            unsafe {
                let _ = waveOutClose(handle);
            }
            return Err(format!("waveOutPrepareHeader devolvió {prepare}"));
        }
        let write = unsafe { waveOutWrite(handle, header.as_mut(), size_of::<WAVEHDR>() as u32) };
        if write != 0 {
            unsafe {
                let _ =
                    waveOutUnprepareHeader(handle, header.as_mut(), size_of::<WAVEHDR>() as u32);
                let _ = waveOutClose(handle);
            }
            return Err(format!("waveOutWrite devolvió {write}"));
        }
        self.current = Some(WaveBuffer {
            handle,
            header,
            _data: data,
        });
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(mut buffer) = self.current.take() {
            unsafe {
                let _ = waveOutReset(buffer.handle);
                let _ = waveOutUnprepareHeader(
                    buffer.handle,
                    buffer.header.as_mut(),
                    size_of::<WAVEHDR>() as u32,
                );
                let _ = waveOutClose(buffer.handle);
            }
        }
    }
}

impl Drop for WaveOut {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Separa una salida concatenada de PNG (`image2pipe`) en fotogramas individuales.
/// Recorre los bloques del PNG hasta `IEND`, de modo que no depende de los bytes del flujo.
pub fn split_png_stream(bytes: &[u8]) -> Vec<(Vec<u8>, u32, u32)> {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    let mut frames = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        if &bytes[pos..pos + 8] != SIGNATURE {
            let Some(offset) = bytes[pos + 1..]
                .windows(8)
                .position(|window| window == SIGNATURE)
            else {
                break;
            };
            pos += 1 + offset;
            continue;
        }
        let start = pos;
        let mut cursor = pos + 8;
        let mut end = None;
        while cursor + 12 <= bytes.len() {
            let length = u32::from_be_bytes([
                bytes[cursor],
                bytes[cursor + 1],
                bytes[cursor + 2],
                bytes[cursor + 3],
            ]) as usize;
            let kind = &bytes[cursor + 4..cursor + 8];
            let Some(next) = cursor
                .checked_add(12)
                .and_then(|value| value.checked_add(length))
            else {
                break;
            };
            if next > bytes.len() {
                break;
            }
            cursor = next;
            if kind == b"IEND" {
                end = Some(cursor);
                break;
            }
        }
        let Some(end) = end else {
            break;
        };
        let chunk = bytes[start..end].to_vec();
        if let Some((w, h)) = crate::media::png_dimensions(&chunk) {
            frames.push((chunk, w, h));
        }
        pos = end;
    }
    frames
}

/// Fuente real: consulta `ffmpeg.exe` de los sidecars del proyecto.
pub struct FfmpegSource;

impl MediaSource for FfmpegSource {
    fn extract_frames(
        &self,
        path: &std::path::Path,
        start_ms: u64,
        duration_ms: u64,
    ) -> Result<Vec<Frame>, String> {
        let ffmpeg = crate::media::sidecar_path("ffmpeg")?;
        let args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-ss".to_string(),
            format!("{:.3}", start_ms as f64 / 1000.0),
            "-t".to_string(),
            format!("{:.3}", duration_ms as f64 / 1000.0),
            "-i".to_string(),
            path.to_string_lossy().into_owned(),
            "-an".to_string(),
            "-sn".to_string(),
            "-vf".to_string(),
            format!("fps={VIDEO_PLAY_FPS},scale={VIDEO_PLAY_WIDTH}:-2"),
            "-f".to_string(),
            "image2pipe".to_string(),
            "-vcodec".to_string(),
            "png".to_string(),
            "-".to_string(),
        ];
        let bytes = crate::media::run_capture(&ffmpeg, &args, EXTRACT_TIMEOUT)
            .map_err(|error| format!("ffmpeg (fotogramas): {error}"))?;
        let frames: Vec<Frame> = split_png_stream(&bytes)
            .into_iter()
            .map(|(png, w, h)| Frame { png, w, h })
            .collect();
        if frames.is_empty() {
            return Err("ffmpeg no devolvió fotogramas".to_string());
        }
        Ok(frames)
    }

    fn decode_audio(
        &self,
        path: &std::path::Path,
        start_ms: u64,
        duration_ms: u64,
        rate: u32,
    ) -> Result<Vec<i16>, String> {
        let ffmpeg = crate::media::sidecar_path("ffmpeg")?;
        let args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-ss".to_string(),
            format!("{:.3}", start_ms as f64 / 1000.0),
            "-i".to_string(),
            path.to_string_lossy().into_owned(),
            "-t".to_string(),
            format!("{:.3}", duration_ms as f64 / 1000.0),
            "-vn".to_string(),
            "-ac".to_string(),
            "1".to_string(),
            "-ar".to_string(),
            rate.to_string(),
            "-f".to_string(),
            "s16le".to_string(),
            "-acodec".to_string(),
            "pcm_s16le".to_string(),
            "-".to_string(),
        ];
        let bytes = crate::media::run_capture(&ffmpeg, &args, DECODE_TIMEOUT)
            .map_err(|error| format!("ffmpeg (audio): {error}"))?;
        let samples = crate::media::decode_pcm_s16le(&bytes);
        if samples.is_empty() {
            return Err("ffmpeg no devolvió audio".to_string());
        }
        Ok(samples)
    }
}

/// Salida de audio que no suena (pruebas y capturas).
#[cfg(test)]
pub struct SilentOutput {
    pub played: usize,
}

#[cfg(test)]
impl AudioOutput for SilentOutput {
    fn play(&mut self, samples: &[i16], _rate: u32) -> Result<(), String> {
        self.played += samples.len();
        Ok(())
    }

    fn stop(&mut self) {}
}

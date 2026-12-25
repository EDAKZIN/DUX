//! Contenedores, códecs y argumentos de codificación para ffmpeg.

use std::path::Path;

use dux_contracts::tool::ToolError;

use super::ffmpeg::MediaInfo;

/// CRF por defecto de las recodificaciones.
pub const DEFAULT_CRF: u8 = 23;
/// Bitrate de audio por defecto en kb/s.
pub const DEFAULT_AUDIO_KBPS: u32 = 192;

/// Contenedor de vídeo de salida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mkv,
    Webm,
    Mov,
    Avi,
}

impl Container {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "mp4" | "m4v" => Some(Self::Mp4),
            "mkv" | "matroska" => Some(Self::Mkv),
            "webm" => Some(Self::Webm),
            "mov" => Some(Self::Mov),
            "avi" => Some(Self::Avi),
            _ => None,
        }
    }

    /// Valor de un campo `Choice` de formato de vídeo.
    pub fn parse_choice(raw: &str) -> Result<Self, ToolError> {
        Self::parse(raw).ok_or_else(|| {
            ToolError::invalid(format!(
                "formato de vídeo no válido: {raw} (usa mp4, mkv, webm, mov o avi)"
            ))
        })
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|ext| ext.to_str())
            .and_then(Self::parse)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
            Self::Mov => "mov",
            Self::Avi => "avi",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Webm => "WebM",
            Self::Mov => "MOV",
            Self::Avi => "AVI",
        }
    }

    pub fn default_video(self) -> VideoCodec {
        match self {
            Self::Webm => VideoCodec::Vp9,
            Self::Avi => VideoCodec::Mpeg4,
            _ => VideoCodec::H264,
        }
    }

    pub fn default_audio(self) -> AudioCodec {
        match self {
            Self::Webm => AudioCodec::Opus,
            Self::Avi => AudioCodec::Mp3,
            _ => AudioCodec::Aac,
        }
    }

    /// Si el contenedor admite codificar con ese códec de vídeo.
    pub fn allows_video_encode(self, codec: VideoCodec) -> bool {
        match codec {
            VideoCodec::H264 | VideoCodec::Mpeg4 => self != Self::Webm,
            VideoCodec::Hevc => matches!(self, Self::Mp4 | Self::Mkv | Self::Mov),
            VideoCodec::Vp9 | VideoCodec::Av1 => {
                matches!(self, Self::Mp4 | Self::Mkv | Self::Webm)
            }
            VideoCodec::Vp8 => matches!(self, Self::Mkv | Self::Webm),
            VideoCodec::Auto | VideoCodec::Copy => true,
        }
    }

    /// Si el contenedor admite codificar con ese códec de audio.
    pub fn allows_audio_encode(self, codec: AudioCodec) -> bool {
        match codec {
            AudioCodec::Aac => matches!(self, Self::Mp4 | Self::Mkv | Self::Mov),
            AudioCodec::Mp3 => self != Self::Webm,
            AudioCodec::Opus => matches!(self, Self::Mkv | Self::Webm),
            AudioCodec::Vorbis => matches!(self, Self::Mkv | Self::Webm),
            AudioCodec::Flac => self == Self::Mkv,
            AudioCodec::Pcm => matches!(self, Self::Mkv | Self::Mov | Self::Avi),
            AudioCodec::Auto | AudioCodec::Copy | AudioCodec::None => true,
        }
    }

    /// Si el contenedor admite copiar sin recodificar ese códec de vídeo.
    pub fn supports_video_copy(self, codec: &str) -> bool {
        match self {
            Self::Mkv => true,
            Self::Webm => matches!(codec, "vp8" | "vp9" | "av1"),
            Self::Mp4 | Self::Mov => matches!(
                codec,
                "h264" | "hevc" | "mpeg4" | "av1" | "vp9" | "mjpeg" | "prores"
            ),
            Self::Avi => matches!(codec, "mpeg4" | "h264" | "hevc" | "mjpeg"),
        }
    }

    /// Si el contenedor admite copiar sin recodificar ese códec de audio.
    pub fn supports_audio_copy(self, codec: &str) -> bool {
        match self {
            Self::Mkv => true,
            Self::Webm => matches!(codec, "opus" | "vorbis"),
            Self::Mp4 | Self::Mov => matches!(codec, "aac" | "mp3" | "alac"),
            Self::Avi => matches!(
                codec,
                "mp3" | "ac3" | "aac" | "pcm_s16le" | "pcm_s16be" | "pcm_u8"
            ),
        }
    }
}

/// Códec de vídeo de salida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    Auto,
    H264,
    Hevc,
    Vp9,
    Vp8,
    Av1,
    Mpeg4,
    Copy,
}

impl VideoCodec {
    pub fn parse(raw: &str) -> Result<Self, ToolError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "h264" => Ok(Self::H264),
            "hevc" | "h265" => Ok(Self::Hevc),
            "vp9" => Ok(Self::Vp9),
            "vp8" => Ok(Self::Vp8),
            "av1" => Ok(Self::Av1),
            "mpeg4" => Ok(Self::Mpeg4),
            "copy" | "copiar" => Ok(Self::Copy),
            other => Err(ToolError::invalid(format!(
                "códec de vídeo no válido: {other} (usa auto, h264, hevc, vp9, vp8, av1, mpeg4 o copy)"
            ))),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "automático",
            Self::H264 => "H.264",
            Self::Hevc => "H.265",
            Self::Vp9 => "VP9",
            Self::Vp8 => "VP8",
            Self::Av1 => "AV1",
            Self::Mpeg4 => "MPEG-4",
            Self::Copy => "copiar",
        }
    }
}

/// Códec de audio de salida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCodec {
    Auto,
    Aac,
    Mp3,
    Opus,
    Vorbis,
    Flac,
    Pcm,
    Copy,
    None,
}

impl AudioCodec {
    pub fn parse(raw: &str) -> Result<Self, ToolError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "aac" => Ok(Self::Aac),
            "mp3" => Ok(Self::Mp3),
            "opus" => Ok(Self::Opus),
            "vorbis" => Ok(Self::Vorbis),
            "flac" => Ok(Self::Flac),
            "pcm" => Ok(Self::Pcm),
            "copy" | "copiar" => Ok(Self::Copy),
            "none" | "ninguno" => Ok(Self::None),
            other => Err(ToolError::invalid(format!(
                "códec de audio no válido: {other} (usa auto, aac, mp3, opus, vorbis, copy o none)"
            ))),
        }
    }

    pub fn encoder(self) -> &'static str {
        match self {
            Self::Aac => "aac",
            Self::Mp3 => "libmp3lame",
            Self::Opus => "libopus",
            Self::Vorbis => "libvorbis",
            Self::Flac => "flac",
            Self::Pcm => "pcm_s16le",
            _ => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "automático",
            Self::Aac => "AAC",
            Self::Mp3 => "MP3",
            Self::Opus => "Opus",
            Self::Vorbis => "Vorbis",
            Self::Flac => "FLAC",
            Self::Pcm => "PCM",
            Self::Copy => "copiar",
            Self::None => "ninguno",
        }
    }

    pub fn is_lossy(self) -> bool {
        matches!(self, Self::Aac | Self::Mp3 | Self::Opus | Self::Vorbis)
    }
}

/// Formatos de audio de las herramientas de audio y de la extracción.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    Mp3,
    Wav,
    Flac,
    Aac,
    M4a,
    Ogg,
}

impl AudioFormat {
    pub fn parse(raw: &str) -> Result<Self, ToolError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mp3" => Ok(Self::Mp3),
            "wav" => Ok(Self::Wav),
            "flac" => Ok(Self::Flac),
            "aac" => Ok(Self::Aac),
            "m4a" => Ok(Self::M4a),
            "ogg" => Ok(Self::Ogg),
            other => Err(ToolError::invalid(format!(
                "formato de audio no válido: {other} (usa mp3, wav, flac, aac, m4a u ogg)"
            ))),
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "mp3" => Some(Self::Mp3),
            "wav" | "wave" => Some(Self::Wav),
            "flac" => Some(Self::Flac),
            "aac" => Some(Self::Aac),
            "m4a" => Some(Self::M4a),
            "ogg" | "oga" | "opus" => Some(Self::Ogg),
            _ => None,
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|ext| ext.to_str())
            .and_then(Self::from_extension)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Aac => "aac",
            Self::M4a => "m4a",
            Self::Ogg => "ogg",
        }
    }

    pub fn codec(self) -> AudioCodec {
        match self {
            Self::Mp3 => AudioCodec::Mp3,
            Self::Wav => AudioCodec::Pcm,
            Self::Flac => AudioCodec::Flac,
            Self::Aac | Self::M4a => AudioCodec::Aac,
            Self::Ogg => AudioCodec::Vorbis,
        }
    }

    /// Muxer de ffmpeg para fijar el formato aunque la ruta no ayude.
    pub fn muxer(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Aac => "adts",
            Self::M4a => "ipod",
            Self::Ogg => "ogg",
        }
    }
}

/// Tasa de bits aproximada para códecs sin CRF a partir del CRF (0-51), tamaño y fps.
/// Calibrada con x264 CRF 23 a ~0.09 bits por píxel y fotograma.
pub fn crf_bitrate_kbps(crf: u8, width: u32, height: u32, fps: f64) -> u32 {
    let crf = f64::from(crf.min(51));
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        25.0
    };
    let width = f64::from(width.max(2));
    let height = f64::from(height.max(2));
    let bits_per_pixel = 0.09 * 2f64.powf((23.0 - crf) / 6.0);
    let kbps = (width * height * fps * bits_per_pixel / 1000.0).round();
    if !kbps.is_finite() {
        return 50;
    }
    (kbps as u32).clamp(50, 50_000)
}

/// Equivalente de cuantizador MPEG-4 (2..31, menor es más calidad) para un CRF 0-51.
pub fn mpeg4_qscale(crf: u8) -> u8 {
    let q = (2 + (u32::from(crf.min(51)) * 29 + 25) / 51).clamp(2, 31);
    q as u8
}

/// Añade a `args` el códec de vídeo y sus parámetros de calidad.
pub fn push_video_encode(
    args: &mut Vec<String>,
    container: Container,
    codec: VideoCodec,
    crf: u8,
    info: Option<&MediaInfo>,
) -> Result<(), ToolError> {
    let codec = match codec {
        VideoCodec::Auto => container.default_video(),
        VideoCodec::Copy => {
            args.extend(["-c:v".to_string(), "copy".to_string()]);
            return Ok(());
        }
        other => other,
    };
    if !container.allows_video_encode(codec) {
        return Err(ToolError::invalid(format!(
            "el contenedor {} no admite el códec de vídeo {}; elige otro códec o contenedor",
            container.label(),
            codec.label()
        )));
    }
    let (width, height, fps) = info
        .and_then(|info| info.video.as_ref())
        .map(|video| (video.width, video.height, video.fps.unwrap_or(25.0)))
        .unwrap_or((1280, 720, 25.0));
    let kbps = crf_bitrate_kbps(crf, width, height, fps);
    let crf = crf.min(51);
    match codec {
        VideoCodec::H264 => args.extend([
            "-c:v".into(),
            "libopenh264".into(),
            "-b:v".into(),
            format!("{kbps}k"),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ]),
        VideoCodec::Hevc => args.extend([
            "-c:v".into(),
            "libkvazaar".into(),
            "-b:v".into(),
            format!("{kbps}k"),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ]),
        VideoCodec::Vp9 => args.extend([
            "-c:v".into(),
            "libvpx-vp9".into(),
            "-crf".into(),
            crf.to_string(),
            "-b:v".into(),
            "0".into(),
            "-row-mt".into(),
            "1".into(),
            "-cpu-used".into(),
            "4".into(),
        ]),
        VideoCodec::Vp8 => args.extend([
            "-c:v".into(),
            "libvpx".into(),
            "-crf".into(),
            crf.to_string(),
            "-b:v".into(),
            format!("{kbps}k"),
        ]),
        VideoCodec::Av1 => args.extend([
            "-c:v".into(),
            "libsvtav1".into(),
            "-crf".into(),
            crf.to_string(),
            "-preset".into(),
            "8".into(),
        ]),
        VideoCodec::Mpeg4 => args.extend([
            "-c:v".into(),
            "mpeg4".into(),
            "-q:v".into(),
            mpeg4_qscale(crf).to_string(),
        ]),
        VideoCodec::Auto | VideoCodec::Copy => unreachable!(),
    }
    Ok(())
}

/// Añade a `args` el códec de audio y su bitrate si es con pérdida.
pub fn push_audio_encode(
    args: &mut Vec<String>,
    container: Container,
    codec: AudioCodec,
    bitrate_kbps: u32,
) -> Result<(), ToolError> {
    let codec = match codec {
        AudioCodec::Auto => container.default_audio(),
        AudioCodec::Copy => {
            args.extend(["-c:a".to_string(), "copy".to_string()]);
            return Ok(());
        }
        AudioCodec::None => {
            args.push("-an".to_string());
            return Ok(());
        }
        other => other,
    };
    if !container.allows_audio_encode(codec) {
        return Err(ToolError::invalid(format!(
            "el contenedor {} no admite el códec de audio {}; elige otro códec o contenedor",
            container.label(),
            codec.label()
        )));
    }
    args.extend(["-c:a".to_string(), codec.encoder().to_string()]);
    if codec.is_lossy() {
        args.extend(["-b:a".to_string(), format!("{bitrate_kbps}k")]);
    }
    Ok(())
}

/// Comprueba que se puede copiar vídeo y audio sin recodificar al contenedor.
pub fn validate_copy(container: Container, info: &MediaInfo) -> Result<(), ToolError> {
    if let Some(video) = &info.video
        && !container.supports_video_copy(&video.codec)
    {
        return Err(ToolError::invalid(format!(
            "el contenedor {} no admite copiar vídeo {}; elige otro contenedor o recodifica",
            container.label(),
            video.codec
        )));
    }
    if let Some(audio) = &info.audio
        && !container.supports_audio_copy(&audio.codec)
    {
        return Err(ToolError::invalid(format!(
            "el contenedor {} no admite copiar audio {}; elige otro contenedor o recodifica",
            container.label(),
            audio.codec
        )));
    }
    Ok(())
}

/// Añade vídeo y audio de salida para una conversión: valida compatibilidades de `copy`.
pub fn push_video_output(
    args: &mut Vec<String>,
    container: Container,
    video: VideoCodec,
    audio: AudioCodec,
    crf: u8,
    audio_kbps: u32,
    info: &MediaInfo,
) -> Result<(), ToolError> {
    match video {
        VideoCodec::Copy => {
            let source = info.video.as_ref().ok_or_else(|| {
                ToolError::invalid("el archivo no tiene pista de vídeo que copiar")
            })?;
            if !container.supports_video_copy(&source.codec) {
                return Err(ToolError::invalid(format!(
                    "el contenedor {} no admite copiar vídeo {}; elige recodificar",
                    container.label(),
                    source.codec
                )));
            }
            args.extend(["-c:v".to_string(), "copy".to_string()]);
        }
        other => push_video_encode(args, container, other, crf, Some(info))?,
    }
    match &info.audio {
        None => args.push("-an".to_string()),
        Some(source) => match audio {
            AudioCodec::None => args.push("-an".to_string()),
            AudioCodec::Copy => {
                if !container.supports_audio_copy(&source.codec) {
                    return Err(ToolError::invalid(format!(
                        "el contenedor {} no admite copiar audio {}; elige recodificar",
                        container.label(),
                        source.codec
                    )));
                }
                args.extend(["-c:a".to_string(), "copy".to_string()]);
            }
            AudioCodec::Auto => {
                push_audio_encode(args, container, container.default_audio(), audio_kbps)?;
            }
            other => push_audio_encode(args, container, other, audio_kbps)?,
        },
    }
    Ok(())
}

/// Recodifica vídeo al códec por defecto del contenedor y el audio al suyo (si existe).
pub fn push_reencode(
    args: &mut Vec<String>,
    container: Container,
    crf: u8,
    audio_kbps: u32,
    info: &MediaInfo,
) -> Result<(), ToolError> {
    push_video_encode(args, container, container.default_video(), crf, Some(info))?;
    if info.audio.is_some() {
        push_audio_encode(args, container, container.default_audio(), audio_kbps)?;
    } else {
        args.push("-an".to_string());
    }
    Ok(())
}

/// Copia el audio si el contenedor lo admite; si no, lo recodifica al códec por defecto.
pub fn push_passthrough_audio(
    args: &mut Vec<String>,
    container: Container,
    audio_kbps: u32,
    info: &MediaInfo,
) -> Result<(), ToolError> {
    match &info.audio {
        None => {
            args.push("-an".to_string());
            Ok(())
        }
        Some(audio) if container.supports_audio_copy(&audio.codec) => {
            args.extend(["-c:a".to_string(), "copy".to_string()]);
            Ok(())
        }
        Some(_) => push_audio_encode(args, container, container.default_audio(), audio_kbps),
    }
}

/// Añade los argumentos de códec y muxer de un formato de audio concreto.
pub fn push_audio_format(args: &mut Vec<String>, format: AudioFormat, bitrate_kbps: u32) {
    let codec = format.codec();
    args.extend(["-c:a".to_string(), codec.encoder().to_string()]);
    if codec.is_lossy() {
        args.extend(["-b:a".to_string(), format!("{bitrate_kbps}k")]);
    }
    args.extend(["-f".to_string(), format.muxer().to_string()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contenedores_y_codecs_se_parsean() {
        assert_eq!(Container::parse("MP4"), Some(Container::Mp4));
        assert_eq!(Container::parse(".mkv"), Some(Container::Mkv));
        assert_eq!(Container::parse("m4v"), Some(Container::Mp4));
        assert_eq!(Container::parse("xyz"), None);
        assert_eq!(
            Container::from_path(Path::new("C:/a/b.webm")),
            Some(Container::Webm)
        );
        assert_eq!(Container::Webm.extension(), "webm");
        assert_eq!(Container::Webm.default_video(), VideoCodec::Vp9);
        assert_eq!(Container::Webm.default_audio(), AudioCodec::Opus);
        assert_eq!(Container::Mp4.default_video(), VideoCodec::H264);
        assert_eq!(Container::Mp4.default_audio(), AudioCodec::Aac);
        assert_eq!(Container::Avi.default_video(), VideoCodec::Mpeg4);
        assert_eq!(Container::Avi.default_audio(), AudioCodec::Mp3);
        assert!(Container::parse_choice("mov").is_ok());
        assert!(Container::parse_choice("ogg").is_err());
    }

    #[test]
    fn compatibilidades_de_contenedor() {
        assert!(!Container::Webm.allows_video_encode(VideoCodec::H264));
        assert!(Container::Webm.allows_video_encode(VideoCodec::Vp9));
        assert!(!Container::Webm.allows_audio_encode(AudioCodec::Aac));
        assert!(Container::Webm.allows_audio_encode(AudioCodec::Opus));
        assert!(Container::Mp4.allows_audio_encode(AudioCodec::Aac));
        assert!(Container::Mkv.allows_video_encode(VideoCodec::Hevc));
        assert!(!Container::Avi.allows_video_encode(VideoCodec::Vp9));
        assert!(Container::Webm.supports_video_copy("vp9"));
        assert!(!Container::Webm.supports_video_copy("h264"));
        assert!(Container::Mp4.supports_audio_copy("aac"));
        assert!(!Container::Webm.supports_audio_copy("aac"));
        assert!(Container::Mkv.supports_audio_copy("flac"));
    }

    #[test]
    fn calidad_a_bitrate_y_cuantizador() {
        let low = crf_bitrate_kbps(18, 1280, 720, 30.0);
        let mid = crf_bitrate_kbps(23, 1280, 720, 30.0);
        let high = crf_bitrate_kbps(35, 1280, 720, 30.0);
        assert!(low > mid && mid > high, "{low} {mid} {high}");
        assert!(crf_bitrate_kbps(0, 16, 16, 1.0) >= 50);
        assert!(crf_bitrate_kbps(51, 7680, 4320, 60.0) <= 50_000);
        assert_eq!(mpeg4_qscale(0), 2);
        assert_eq!(mpeg4_qscale(51), 31);
        assert!(mpeg4_qscale(23) > 2 && mpeg4_qscale(23) < 31);
    }

    #[test]
    fn construye_argumentos_de_codec() {
        let mut args = Vec::new();
        push_video_encode(&mut args, Container::Webm, VideoCodec::Vp9, 30, None).unwrap();
        let text = args.join(" ");
        assert!(text.contains("-c:v libvpx-vp9"));
        assert!(text.contains("-crf 30"));
        assert!(text.contains("-b:v 0"));

        let mut args = Vec::new();
        assert!(push_video_encode(&mut args, Container::Webm, VideoCodec::H264, 23, None).is_err());

        let mut args = Vec::new();
        push_video_encode(&mut args, Container::Mp4, VideoCodec::H264, 23, None).unwrap();
        let text = args.join(" ");
        assert!(text.contains("-c:v libopenh264"));
        assert!(text.contains("-b:v"));
        assert!(text.contains("-pix_fmt yuv420p"));

        let mut args = Vec::new();
        push_audio_encode(&mut args, Container::Webm, AudioCodec::Opus, 192).unwrap();
        assert_eq!(args.join(" "), "-c:a libopus -b:a 192k");

        let mut args = Vec::new();
        push_audio_encode(&mut args, Container::Mp4, AudioCodec::Aac, 128).unwrap();
        assert_eq!(args.join(" "), "-c:a aac -b:a 128k");

        let mut args = Vec::new();
        assert!(push_audio_encode(&mut args, Container::Webm, AudioCodec::Aac, 128).is_err());

        let mut args = Vec::new();
        push_audio_encode(&mut args, Container::Mp4, AudioCodec::None, 128).unwrap();
        assert_eq!(args, vec!["-an"]);
    }

    #[test]
    fn audio_format_tiene_codec_y_muxer() {
        assert_eq!(AudioFormat::parse("M4A").unwrap(), AudioFormat::M4a);
        assert!(AudioFormat::parse("wma").is_err());
        assert_eq!(
            AudioFormat::from_path(Path::new("x.opus")),
            Some(AudioFormat::Ogg)
        );
        assert_eq!(AudioFormat::Mp3.codec(), AudioCodec::Mp3);
        assert_eq!(AudioFormat::Wav.codec(), AudioCodec::Pcm);
        assert_eq!(AudioFormat::Flac.codec(), AudioCodec::Flac);
        assert_eq!(AudioFormat::M4a.codec(), AudioCodec::Aac);
        assert_eq!(AudioFormat::Ogg.codec(), AudioCodec::Vorbis);
        let mut args = Vec::new();
        push_audio_format(&mut args, AudioFormat::Aac, 192);
        assert_eq!(args.join(" "), "-c:a aac -b:a 192k -f adts");
        let mut args = Vec::new();
        push_audio_format(&mut args, AudioFormat::Flac, 192);
        assert_eq!(args.join(" "), "-c:a flac -f flac");
    }
}

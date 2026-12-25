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

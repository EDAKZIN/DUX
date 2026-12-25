use super::*;

const MIXED: &str = r#"{
  "title": "Video de prueba",
  "formats": [
    {"format_id":"139","ext":"m4a","vcodec":"none","acodec":"mp4a.40.5","abr":48.9,"filesize":1000,"tbr":48.9},
    {"format_id":"140","ext":"m4a","vcodec":"none","acodec":"mp4a.40.2","abr":129.5,"filesize":2000,"tbr":129.5},
    {"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","abr":160.1,"filesize_approx":3000,"tbr":160.1},
    {"format_id":"18","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":360,"width":640,"tbr":500,"fps":30,"filesize":5000},
    {"format_id":"136","ext":"mp4","vcodec":"avc1","acodec":"none","height":720,"width":1280,"tbr":1500,"filesize":15000},
    {"format_id":"247","ext":"webm","vcodec":"vp9","acodec":"none","height":720,"width":1280,"tbr":1700,"filesize_approx":16000},
    {"format_id":"137","ext":"mp4","vcodec":"avc1","acodec":"none","height":1080,"width":1920,"tbr":4000,"fps":60,"filesize":40000},
    {"format_id":"22","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":720,"width":1280,"tbr":2000,"fps":30,"filesize":25000},
    {"format_id":"sb0","ext":"mhtml","vcodec":"none","acodec":"none"},
    {"format_id":"233","ext":"mp4","vcodec":"none","acodec":"none"}
  ]
}"#;

const VIDEO_ONLY: &str = r#"{
  "title": "Solo video",
  "formats": [
    {"format_id":"247","ext":"webm","vcodec":"vp9","acodec":"none","height":720,"tbr":1700},
    {"format_id":"137","ext":"mp4","vcodec":"avc1","acodec":"none","height":1080,"tbr":4000},
    {"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","abr":160.1}
  ]
}"#;

#[test]
fn genera_formatos_de_video_y_audio_acotados() {
    let formats = parse_formats(MIXED).unwrap();
    let videos: Vec<&DownloadFormat> = formats
        .iter()
        .filter(|f| f.kind == DownloadKind::Video)
        .collect();
    let audios: Vec<&DownloadFormat> = formats
        .iter()
        .filter(|f| f.kind == DownloadKind::Audio)
        .collect();
    assert_eq!(videos.len(), 3);
    assert_eq!(audios.len(), 3);

    // 1080p: solo vídeo (137) + mejor audio (251).
    assert_eq!(videos[0].id, "137+251");
    assert_eq!(videos[0].label, "1080p60");
    assert_eq!(videos[0].extension, "mp4");
    assert_eq!(videos[0].height, Some(1080));
    assert_eq!(videos[0].bitrate_kbps, Some(4000));
    assert_eq!(videos[0].size_bytes, Some(40000));

    // 720p: existe progresivo (22), se prefiere al vídeo suelto.
    assert_eq!(videos[1].id, "22");
    assert_eq!(videos[1].label, "720p");
    assert_eq!(videos[1].height, Some(720));
    assert_eq!(videos[1].size_bytes, Some(25000));

    assert_eq!(videos[2].id, "18");
    assert_eq!(videos[2].label, "360p");
    assert_eq!(videos[2].height, Some(360));

    assert_eq!(audios[0].id, "251");
    assert_eq!(audios[0].label, "160 kbps (webm)");
    assert_eq!(audios[0].bitrate_kbps, Some(160));
    assert_eq!(audios[0].extension, "webm");
    assert_eq!(audios[0].size_bytes, Some(3000));
    assert_eq!(audios[0].height, None);
    assert_eq!(audios[1].id, "140");
    assert_eq!(audios[1].label, "130 kbps (m4a)");
    assert_eq!(audios[2].id, "139");
    assert_eq!(audios[2].label, "49 kbps (m4a)");
}

#[test]
fn fusiona_video_suelto_con_mkv_si_no_es_mp4() {
    let formats = parse_formats(VIDEO_ONLY).unwrap();
    assert_eq!(formats[0].id, "137+251");
    assert_eq!(formats[0].extension, "mp4");
    assert_eq!(formats[1].id, "247+251");
    assert_eq!(formats[1].extension, "mkv");
    assert_eq!(formats[1].height, Some(720));
    assert_eq!(formats[2].kind, DownloadKind::Audio);
}

#[test]
fn respuestas_invalidas_o_vacias_fallan() {
    assert!(parse_formats("no es json").is_err());
    assert!(parse_formats("{\"title\":\"x\"}").is_err());
    assert!(parse_formats("{\"formats\":[]}").is_err());
    let with_entries = r#"{"entries":[{"formats":[{"format_id":"1","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":480}]}]}"#;
    let formats = parse_formats(with_entries).unwrap();
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].height, Some(480));
}

#[test]
fn parsea_tamanos_y_etas() {
    assert_eq!(parse_human_size("10.00MiB"), Some(10.0 * 1024.0 * 1024.0));
    assert_eq!(
        parse_human_size("1.50GB"),
        Some(1.5 * 1024.0 * 1024.0 * 1024.0)
    );
    assert_eq!(parse_human_size("512B"), Some(512.0));
    assert_eq!(parse_human_size("1.23MiB/s"), Some(1.23 * 1024.0 * 1024.0));
    assert_eq!(parse_human_size("Unknown"), None);
    assert_eq!(parse_human_size("N/A"), None);
    assert_eq!(parse_eta("00:05"), Some(5));
    assert_eq!(parse_eta("01:02:03"), Some(3723));
    assert_eq!(parse_eta("Unknown"), None);
}

#[test]
fn parsea_lineas_de_progreso() {
    let progress =
        parse_progress_line("[download]  12.3% of  10.00MiB at  1.23MiB/s ETA 00:05").unwrap();
    assert!((progress.fraction.unwrap() - 0.123).abs() < 1e-4);
    assert_eq!(progress.total_bytes, Some(10 * 1024 * 1024));
    let speed = progress.speed_bytes_per_sec.unwrap();
    assert!((speed - 1.23 * 1024.0 * 1024.0).abs() < 1.0);
    assert_eq!(progress.eta_secs, Some(5));
    assert!(progress.downloaded_bytes.unwrap() > 1_000_000);

    let unknown =
        parse_progress_line("[download]  50.0% of ~ 2.00MiB at Unknown B/s ETA Unknown").unwrap();
    assert_eq!(unknown.fraction, Some(50.0 / 100.0));
    assert_eq!(unknown.total_bytes, Some(2 * 1024 * 1024));
    assert_eq!(unknown.speed_bytes_per_sec, None);
    assert_eq!(unknown.eta_secs, None);

    let done = parse_progress_line("[download] 100% of  1.00MiB in 00:01").unwrap();
    assert_eq!(done.fraction, Some(1.0));
    assert_eq!(done.total_bytes, Some(1024 * 1024));
    assert_eq!(done.eta_secs, None);

    let long =
        parse_progress_line("[download]  25.0% of 1.50GB at  2.50MB/s ETA 01:02:03").unwrap();
    assert_eq!(
        long.total_bytes,
        Some((1.5 * 1024.0 * 1024.0 * 1024.0) as u64)
    );
    assert_eq!(long.eta_secs, Some(3723));

    assert!(parse_progress_line("[download] Destination: C:\\x\\y.mp4").is_none());
}

#[test]
fn interpreta_lineas_de_salida() {
    assert_eq!(
        parse_output_line("[download] Destination: C:\\Descargas\\video.mp4"),
        YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\video.mp4"))
    );
    assert_eq!(
        parse_output_line("[Merger] Merging formats into \"C:\\Descargas\\video.mp4\""),
        YtDlpLine::Merged(PathBuf::from(r"C:\Descargas\video.mp4"))
    );
    assert_eq!(
        parse_output_line("[ExtractAudio] Destination: C:\\Descargas\\cancion.mp3"),
        YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\cancion.mp3"))
    );
    assert_eq!(
        parse_output_line("[download] C:\\Descargas\\video.mp4 has already been downloaded"),
        YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\video.mp4"))
    );
    assert_eq!(
        parse_output_line("C:\\Descargas\\video.mp4"),
        YtDlpLine::FinalPath(PathBuf::from(r"C:\Descargas\video.mp4"))
    );
    assert_eq!(
        parse_output_line("/home/user/video.mp4"),
        YtDlpLine::FinalPath(PathBuf::from("/home/user/video.mp4"))
    );
    assert_eq!(
        parse_output_line("[youtube] Extracting URL: https://youtu.be/x"),
        YtDlpLine::Other
    );
    assert_eq!(
        parse_output_line("https://www.youtube.com/watch?v=abc"),
        YtDlpLine::Other
    );
    assert_eq!(parse_output_line("   "), YtDlpLine::Other);
    match parse_output_line("[download]  10.0% of  5.00MiB at  1.00MiB/s ETA 00:04") {
        YtDlpLine::Progress(progress) => {
            assert!((progress.fraction.unwrap() - 0.1).abs() < 1e-4);
        }
        other => panic!("línea inesperada: {other:?}"),
    }
}

#[test]
fn can_handle_excluye_directos_y_hls() {
    let backend = YtDlpBackend::new();
    assert!(backend.can_handle("https://www.youtube.com/watch?v=abc"));
    assert!(backend.can_handle("https://vimeo.com/12345"));
    assert!(!backend.can_handle("https://x.test/video.mp4"));
    assert!(!backend.can_handle("https://x.test/master.m3u8"));
    assert!(!backend.can_handle("file:///C:/video.mp4"));
}

#[test]
fn resumen_de_error_prioriza_linea_error() {
    let text = "WARNING: algo\nERROR: Unsupported URL: https://x.test\nnota final";
    assert_eq!(
        last_error_summary(text),
        "ERROR: Unsupported URL: https://x.test"
    );
    assert_eq!(last_error_summary("   "), "sin detalle");
}

#[test]
fn candidato_sin_altura_no_rompe() {
    let json = r#"{"formats":[
        {"format_id":"hls","ext":"mp4","vcodec":"avc1","acodec":"mp4a","tbr":800},
        {"format_id":"a","ext":"mp3","vcodec":"none","acodec":"mp3","abr":128}
    ]}"#;
    let formats = parse_formats(json).unwrap();
    assert_eq!(formats[0].kind, DownloadKind::Video);
    assert_eq!(formats[0].id, "hls");
    assert_eq!(formats[0].label, "Video");
    assert_eq!(formats[1].kind, DownloadKind::Audio);
    assert_eq!(formats[1].label, "128 kbps (mp3)");
}

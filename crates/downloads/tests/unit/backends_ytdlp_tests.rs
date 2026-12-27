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
    // 3 audios nativos + el MP3 sintético de solo audio.
    assert_eq!(audios.len(), 4);
    assert_eq!(audios[3].id, MP3_FORMAT_ID);
    assert_eq!(audios[3].label, "MP3");
    assert_eq!(audios[3].extension, "mp3");
    assert_eq!(audios[3].kind, DownloadKind::Audio);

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
    assert_eq!(formats.len(), 2);
    assert_eq!(formats[0].height, Some(480));
    assert_eq!(formats[1].id, MP3_FORMAT_ID);
}

#[test]
fn agrega_mp3_solo_si_hay_pista_de_audio() {
    let sin_audio = r#"{"formats":[{"format_id":"137","ext":"mp4","vcodec":"avc1","acodec":"none","height":1080}]}"#;
    let formats = parse_formats(sin_audio).unwrap();
    assert!(formats.iter().all(|format| format.id != MP3_FORMAT_ID));
    assert_eq!(formats.len(), 1);

    let solo_audio = r#"{"formats":[{"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","abr":160}]}"#;
    let formats = parse_formats(solo_audio).unwrap();
    let mp3 = formats.last().unwrap();
    assert_eq!(mp3.id, MP3_FORMAT_ID);
    assert_eq!(mp3.label, "MP3");
    assert_eq!(mp3.extension, "mp3");
    assert_eq!(mp3.kind, DownloadKind::Audio);
}

#[test]
fn playlist_se_ofrece_como_lista_unica() {
    let flat = r#"{"_type":"playlist","id":"PL","title":"Mi lista","entries":[
        {"_type":"url","id":"a","url":"https://x.test/a","title":"A"},
        {"_type":"url","id":"b","url":"https://x.test/b","title":"B"},
        null
    ]}"#;
    let formats = parse_formats(flat).unwrap();
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].id, "playlist");
    assert_eq!(formats[0].label, "Lista (2)");
    assert_eq!(formats[0].kind, DownloadKind::Playlist);
    assert_eq!(formats[0].extension, "mp4");

    // Con entradas completas (no planas) también es una lista y no se mezclan sus formatos.
    let full = r#"{"_type":"playlist","title":"Otra","entries":[
        {"formats":[{"format_id":"1","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":720}]},
        {"formats":[]}
    ]}"#;
    let formats = parse_formats(full).unwrap();
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].label, "Lista (2)");

    // Lista vacía: error legible.
    let error = parse_formats(r#"{"_type":"playlist","entries":[]}"#).unwrap_err();
    assert!(error.0.contains("vacía"), "error inesperado: {}", error.0);
}

#[test]
fn interpreta_inicio_de_elemento_de_lista() {
    assert_eq!(
        parse_output_line("[download] Downloading item 2 of 5"),
        YtDlpLine::PlaylistItem { index: 2, total: 5 }
    );
    let mut printed = PrintedPaths::default();
    printed.record(YtDlpLine::PlaylistItem { index: 1, total: 2 });
    assert!(printed.ordered().is_empty());
}

#[test]
fn resuelve_primer_archivo_de_lista() {
    let dir = temp_out("lista");
    let before = snapshot_dir(&dir);
    let started = SystemTime::now();
    let uno = dir.join("1 - Uno.mp4");
    let dos = dir.join("2 - Dos.mp4");
    fs::write(&dos, vec![b'b'; 80]).unwrap();
    fs::write(&uno, vec![b'a'; 40]).unwrap();

    // Las rutas impresas en orden de aparición tienen prioridad (primer elemento).
    let mut printed = PrintedPaths::default();
    printed.record(YtDlpLine::FinalPath(dos.clone()));
    printed.record(YtDlpLine::FinalPath(uno.clone()));
    assert_eq!(
        resolve_playlist_path(&dir, &before, started, &printed),
        Some(dos.clone())
    );

    // Sin rutas impresas: primer archivo nuevo ordenado por nombre.
    assert_eq!(
        resolve_playlist_path(&dir, &before, started, &PrintedPaths::default()),
        Some(uno)
    );
    fs::remove_dir_all(&dir).unwrap();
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
fn parsea_rutas_de_posprocesado_y_impresas() {
    assert_eq!(
        parse_output_line(
            "[Merger] Merging formats into \"C:\\Descargas\\Título con espacios.mp4\""
        ),
        YtDlpLine::Merged(PathBuf::from(r"C:\Descargas\Título con espacios.mp4"))
    );
    assert_eq!(
        parse_output_line("[ExtractAudio] Destination: C:\\Descargas\\canción.mp3"),
        YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\canción.mp3"))
    );
    assert_eq!(
        parse_output_line("[VideoConvertor] Destination: C:\\Descargas\\convertido.mkv"),
        YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\convertido.mkv"))
    );
    assert_eq!(
        parse_output_line("\u{feff}  C:\\Descargas\\video.webm  "),
        YtDlpLine::FinalPath(PathBuf::from(r"C:\Descargas\video.webm"))
    );
    assert_eq!(
        parse_output_line(
            "[download] C:\\Descargas\\viejo.mp4 has already been downloaded and merged"
        ),
        YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\viejo.mp4"))
    );
    assert_eq!(
        parse_output_line("https://x.test/video.mp4"),
        YtDlpLine::Other
    );
}

#[test]
fn reconoce_listas_y_videos_en_la_url() {
    // `list=` con valor en la consulta (watch, youtu.be, radio/mix...).
    assert!(url_has_query_param(
        "https://www.youtube.com/watch?v=zPSrV2uUJwQ&list=RDzPSrV2uUJwQ&start_radio=1",
        "list"
    ));
    assert!(url_has_query_param("https://youtu.be/abc?list=PL1", "list"));
    assert!(url_has_query_param("https://x.test/v?LIST=PL1", "list"));
    assert!(!url_has_query_param(
        "https://www.youtube.com/watch?v=abc",
        "list"
    ));
    assert!(!url_has_query_param(
        "https://www.youtube.com/watch?v=abc&list=",
        "list"
    ));
    assert!(!url_has_query_param(
        "https://x.test/v?start_radio=1",
        "list"
    ));
    assert!(!url_has_query_param(
        "https://x.test/pagina#list=PL1",
        "list"
    ));
    assert!(!url_has_query_param(
        "https://x.test/pagina?xlist=PL1",
        "list"
    ));
    // Vídeos concretos (pueden llevar lista) frente a listas sueltas.
    assert!(url_looks_like_video(
        "https://www.youtube.com/watch?v=zPSrV2uUJwQ&list=RDzPSrV2uUJwQ&start_radio=1"
    ));
    assert!(url_looks_like_video("https://youtu.be/abc?list=PL1"));
    assert!(url_looks_like_video(
        "https://www.youtube.com/shorts/abc?list=PL1"
    ));
    assert!(url_looks_like_video("https://www.youtube.com/live/abc"));
    assert!(url_looks_like_video("https://www.youtube.com/embed/abc"));
    assert!(url_looks_like_video(
        "https://video.test/watch?v=abc&list=PL1"
    ));
    assert!(!url_looks_like_video(
        "https://www.youtube.com/playlist?list=PL1"
    ));
    assert!(!url_looks_like_video(
        "https://www.youtube.com/@canal/videos"
    ));
    assert!(!url_looks_like_video("https://video.test/video?list=PL1"));
}

fn temp_out(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-ytdlp-{name}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn resolve_in_dir(
    dir: &Path,
    url: &str,
    requested_ext: &str,
    before: &Snapshot,
    started: SystemTime,
    printed: &PrintedPaths,
) -> Option<PathBuf> {
    resolve_download_path(dir, url, requested_ext, before, started, printed)
}

#[test]
fn reserva_localiza_archivos_nuevos_con_nombres_dificiles() {
    // Sin ninguna ruta impresa: archivo normal, Unicode con emojis, otra extensión y subcarpeta.
    let dir = temp_out("reserva");
    let before = snapshot_dir(&dir);
    let started = SystemTime::now();
    let normal = dir.join("Video de prueba.mp4");
    fs::write(&normal, vec![b'x'; 64]).unwrap();
    let printed = PrintedPaths::default();
    assert_eq!(
        resolve_in_dir(
            &dir,
            "https://www.tiktok.com/@usuario/video/2136814757755621618",
            "mp4",
            &before,
            started,
            &printed
        ),
        Some(normal)
    );

    // Otro directorio limpio por escenario para no mezclar candidatos.
    for (name, requested, url) in [
        ("Canción 🎵 ñandú (oficial).mp4", "mp4", "https://x.test/v"),
        ("Clip final.webm", "mp4", "https://x.test/v"),
        ("subcarpeta/Video dentro.mp4", "mp4", "https://x.test/v"),
    ] {
        let dir = temp_out("reserva-caso");
        let before = snapshot_dir(&dir);
        let started = SystemTime::now();
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, vec![b'x'; 128]).unwrap();
        let found = resolve_in_dir(
            &dir,
            url,
            requested,
            &before,
            started,
            &PrintedPaths::default(),
        );
        assert_eq!(found.as_deref(), Some(path.as_path()), "caso {name}");
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn reserva_ignora_parciales_y_archivos_vacios() {
    let dir = temp_out("parciales");
    let before = snapshot_dir(&dir);
    let started = SystemTime::now();
    fs::write(dir.join("Video.mp4.part"), vec![b'x'; 512]).unwrap();
    fs::write(dir.join("Video.mp4.ytdl"), vec![b'x'; 512]).unwrap();
    fs::write(dir.join("Video.mp4"), Vec::new()).unwrap();
    fs::write(dir.join("notas.txt"), b"hola").unwrap();
    let found = resolve_in_dir(
        &dir,
        "https://x.test/v",
        "mp4",
        &before,
        started,
        &PrintedPaths::default(),
    );
    assert_eq!(found, None, "no debe aceptar .part, .ytdl, vacíos ni .txt");

    // Un archivo previo que no cambió y es antiguo no se acepta como resultado nuevo.
    let old = dir.join("viejo.mp4");
    fs::write(&old, vec![b'x'; 80]).unwrap();
    let before = snapshot_dir(&dir);
    let future_start = SystemTime::now() + Duration::from_secs(30);
    let found = resolve_in_dir(
        &dir,
        "https://x.test/v",
        "mp4",
        &before,
        future_start,
        &PrintedPaths::default(),
    );
    assert_eq!(found, None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn reserva_prefiere_el_mas_reciente_y_el_id_de_la_url() {
    let dir = temp_out("prioridad");
    let before = snapshot_dir(&dir);
    let started = SystemTime::now();
    let first = dir.join("uno.mp4");
    fs::write(&first, vec![b'a'; 40]).unwrap();
    std::thread::sleep(Duration::from_millis(40));
    let second = dir.join("dos.mp4");
    fs::write(&second, vec![b'b'; 60]).unwrap();
    let printed = PrintedPaths::default();
    assert_eq!(
        resolve_in_dir(&dir, "https://x.test/v", "mp4", &before, started, &printed),
        Some(second.clone()),
        "el más reciente gana"
    );
    fs::remove_dir_all(&dir).unwrap();

    // Si un candidato lleva el id largo de la URL, se prefiere aunque el otro sea más reciente.
    let dir = temp_out("prioridad-id");
    let before = snapshot_dir(&dir);
    let started = SystemTime::now();
    let with_id = dir.join("2136814757755621618.mp4");
    fs::write(&with_id, vec![b'a'; 40]).unwrap();
    std::thread::sleep(Duration::from_millis(40));
    fs::write(dir.join("otro.mp4"), vec![b'b'; 60]).unwrap();
    assert_eq!(
        resolve_in_dir(
            &dir,
            "https://www.tiktok.com/@usuario/video/2136814757755621618",
            "mp4",
            &before,
            started,
            &printed
        ),
        Some(with_id)
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ruta_impresa_corrupta_o_ausente_cae_en_la_busqueda() {
    let dir = temp_out("impresa");
    let before = snapshot_dir(&dir);
    let started = SystemTime::now();
    let real = dir.join("Canción ñandú.mp4");
    fs::write(&real, vec![b'x'; 100]).unwrap();
    let mut printed = PrintedPaths::default();
    // Ruta impresa con caracteres de reemplazo (bytes que no eran UTF-8) y otra inexistente.
    printed.parse_text(
        "C:\\Descargas\\Canci\u{fffd}n \u{fffd}and\u{fffd}.mp4\nC:\\otra\\No existe.mp4\n",
    );
    assert_eq!(
        resolve_in_dir(&dir, "https://x.test/v", "mp4", &before, started, &printed),
        Some(real.clone())
    );

    // Si la ruta impresa es válida pero apunta a otra carpeta, se prueba su nombre en output_dir.
    let dir2 = temp_out("impresa-nombre");
    let before2 = snapshot_dir(&dir2);
    let started2 = SystemTime::now();
    let actual = dir2.join("video.mp4");
    fs::write(&actual, vec![b'x'; 100]).unwrap();
    let mut printed2 = PrintedPaths::default();
    printed2.parse_text("D:\\OtraCarpeta\\video.mp4\n");
    assert_eq!(
        resolve_in_dir(
            &dir2,
            "https://x.test/v",
            "mp4",
            &before2,
            started2,
            &printed2
        ),
        Some(actual)
    );
    fs::remove_dir_all(&dir).unwrap();
    fs::remove_dir_all(&dir2).unwrap();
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

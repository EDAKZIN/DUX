mod common;

use std::sync::Arc;

use common::{Response, TempDir, TestCtx, TestServer};
use dux_contracts::download::{DownloadBackend, DownloadRequest};
use dux_contracts::task::CancelToken;
use dux_core::process::{self, CommandSpec};
use dux_downloads::{HlsBackend, probe};

const MASTER: &str = "#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360
360p/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=4500000,RESOLUTION=1920x1080
720p/index.m3u8
";

const MEDIA: &str = "#EXTM3U
#EXT-X-TARGETDURATION:4
#EXTINF:4.0,
seg0.ts
#EXTINF:4.0,
seg1.ts
#EXTINF:2.0,
seg2.ts
#EXT-X-ENDLIST
";

const ENCRYPTED: &str = "#EXTM3U
#EXT-X-KEY:METHOD=AES-128,URI=\"clave.key\"
#EXTINF:2.0,
a.ts
";

#[test]
fn formatos_de_lista_maestra_media_y_cifrado() {
    let server = TestServer::start(move |req| match req.path.as_str() {
        "/hls/master.m3u8" => Response::text("application/vnd.apple.mpegurl", MASTER),
        "/hls/360p/index.m3u8" | "/hls/720p/index.m3u8" => {
            Response::text("application/vnd.apple.mpegurl", MEDIA)
        }
        "/hls/cifrado.m3u8" => Response::text("application/vnd.apple.mpegurl", ENCRYPTED),
        _ => Response::status(404, "no existe"),
    });
    let backend = HlsBackend::new();
    let ctx = TestCtx::new();
    assert!(backend.can_handle(&server.url("/hls/master.m3u8")));
    assert!(!backend.can_handle("https://x.test/video.mp4"));

    let formats = backend
        .formats(&server.url("/hls/master.m3u8"), &ctx)
        .unwrap();
    assert_eq!(formats.len(), 2);
    // La mejor calidad va primero.
    assert_eq!(formats[0].height, Some(1080));
    assert_eq!(formats[0].bitrate_kbps, Some(4500));
    assert_eq!(formats[0].label, "1080p");
    assert_eq!(formats[0].id, server.url("/hls/720p/index.m3u8"));
    assert_eq!(formats[0].extension, "mp4");
    assert_eq!(
        formats[0].kind,
        dux_contracts::download::DownloadKind::Video
    );
    assert_eq!(formats[1].height, Some(360));
    assert_eq!(formats[1].id, server.url("/hls/360p/index.m3u8"));

    // `probe` enruta .m3u8 directamente a HLS.
    let probed = probe(&server.url("/hls/master.m3u8")).unwrap();
    assert_eq!(probed.len(), 2);

    // Una lista de medios ofrece un único formato «fuente».
    let single = backend
        .formats(&server.url("/hls/360p/index.m3u8"), &ctx)
        .unwrap();
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].id, "source");
    assert_eq!(single[0].label, "Vídeo HLS");
    assert_eq!(single[0].extension, "mp4");

    // Cifrado AES-128: error legible.
    let error = backend
        .formats(&server.url("/hls/cifrado.m3u8"), &ctx)
        .unwrap_err();
    assert!(error.to_string().contains("AES-128"), "{error}");
}

#[test]
fn descarga_segmentos_y_remuxea_a_mp4_con_ffmpeg_propio() {
    let Some(ffmpeg) = dux_core::sidecars::resolve("ffmpeg") else {
        eprintln!("sidecar ffmpeg ausente: se omite la prueba de remux HLS");
        return;
    };
    // Se genera un HLS real y pequeño con el ffmpeg del proyecto.
    let generated = TempDir::new("hls-gen");
    let segment_pattern = generated.join("seg%d.ts");
    let media_path = generated.join("media.m3u8");
    let token = CancelToken::new();
    let spec = CommandSpec::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=640x480:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100",
            "-t",
            "4.0",
            "-c:v",
            "mpeg2video",
            "-b:v",
            "6000k",
            "-g",
            "30",
            "-c:a",
            "aac",
            "-f",
            "hls",
            "-hls_time",
            "1.0",
            "-hls_list_size",
            "0",
        ])
        .arg("-hls_segment_filename")
        .arg(segment_pattern.to_string_lossy().into_owned())
        .arg(media_path.to_string_lossy().into_owned());
    let output = process::run(&spec, &token, &mut |_, _| {}).unwrap();
    assert!(
        output.success,
        "no se pudo generar el HLS de prueba: {}",
        output.stderr
    );
    let media = std::fs::read_to_string(&media_path).unwrap();
    let segments: Vec<(String, Vec<u8>)> = std::fs::read_dir(generated.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ts"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&path).unwrap())
        })
        .collect();
    assert!(!segments.is_empty());
    let segments = Arc::new(segments);
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=500000,RESOLUTION=64x64\nmedia.m3u8\n";
    let media_for_server = media.clone();
    let segments_for_server = Arc::clone(&segments);
    let server = TestServer::start(move |req| match req.path.as_str() {
        "/hls/master.m3u8" => Response::text("application/vnd.apple.mpegurl", master),
        "/hls/media.m3u8" => Response::text("application/vnd.apple.mpegurl", &media_for_server),
        other => {
            let name = other.trim_start_matches("/hls/");
            match segments_for_server.iter().find(|(file, _)| file == name) {
                Some((_, bytes)) => Response::ok("video/mp2t", bytes.clone()),
                None => Response::status(404, "no existe"),
            }
        }
    });

    let backend = HlsBackend::new();
    let ctx = TestCtx::new();
    let formats = backend
        .formats(&server.url("/hls/master.m3u8"), &ctx)
        .unwrap();
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].height, Some(64));

    let out_tmp = TempDir::new("hls-out");
    let out = out_tmp.join("salida");
    let request = DownloadRequest {
        url: server.url("/hls/master.m3u8"),
        output_dir: out.clone(),
        format: formats[0].clone(),
        referer: None,
    };
    let mut events = Vec::new();
    let path = backend
        .run(&request, &ctx, &mut |progress| events.push(progress))
        .unwrap();
    assert_eq!(path, out.join("master.mp4"));
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.len() > 1000);
    assert_eq!(&bytes[4..8], b"ftyp");
    assert_eq!(events.last().unwrap().fraction, Some(1.0));

    // Regresión: los segmentos son mayores que el búfer de copia (64 KB), así que cada uno
    // llega en varios trozos. El progreso debe informar bytes reales (nunca la suma de los
    // acumulados parciales, que disparaba el contador a GB/TB) y la velocidad ser razonable.
    let total_downloaded: u64 = segments.iter().map(|(_, data)| data.len() as u64).sum();
    assert!(
        segments.iter().any(|(_, data)| data.len() > 64 * 1024),
        "se necesitan segmentos mayores que el búfer para cubrir el caso"
    );
    let mut prev = 0u64;
    let mut max_reported = 0u64;
    for event in events
        .iter()
        .filter(|e| e.fraction.is_some_and(|f| f < 1.0))
    {
        if let Some(downloaded) = event.downloaded_bytes {
            assert!(
                downloaded >= prev,
                "el progreso retrocede: {prev} -> {downloaded}"
            );
            prev = downloaded;
            max_reported = max_reported.max(downloaded);
        }
        if let Some(speed) = event.speed_bytes_per_sec {
            assert!(
                speed.is_finite() && speed >= 0.0,
                "velocidad invalida: {speed}"
            );
            assert!(
                speed <= total_downloaded as f64 / 0.05 + 1.0,
                "velocidad irreal: {speed} B/s para {total_downloaded} bytes"
            );
        }
    }
    assert!(
        max_reported <= total_downloaded + 1024,
        "progreso informado {max_reported} > descargado real {total_downloaded}"
    );
    assert_eq!(prev, total_downloaded);

    let requested: Vec<String> = server
        .requests()
        .into_iter()
        .map(|request| request.path)
        .collect();
    assert!(requested.iter().any(|path| path == "/hls/media.m3u8"));
    for (name, _) in segments.iter() {
        let expected = format!("/hls/{name}");
        assert!(requested.iter().any(|path| path == &expected), "{expected}");
    }
}

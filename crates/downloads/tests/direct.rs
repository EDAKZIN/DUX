mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Response, TempDir, TestCtx, TestServer, file_response, payload};
use dux_contracts::download::{
    DownloadBackend, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_downloads::{DirectBackend, detect_resources};

fn direct_request(url: &str, dir: &Path) -> DownloadRequest {
    DownloadRequest {
        url: url.to_string(),
        output_dir: dir.to_path_buf(),
        format: DownloadFormat::new("direct", "Archivo", "bin", DownloadKind::File),
        referer: None,
    }
}

fn no_part_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "part"))
        .collect()
}

#[test]
fn descarga_directa_completa_con_progreso_y_nombre_de_cabecera() {
    let data = payload(b"%PDF-1.7\n", 1_200_000);
    let body = data.clone();
    let server = TestServer::start(move |req| {
        if req.path == "/descargar" {
            file_response(req, &body, "application/pdf").header(
                "Content-Disposition",
                "attachment; filename=\"informe final.pdf\"",
            )
        } else {
            Response::status(404, "no existe")
        }
    });
    let tmp = TempDir::new("direct-full");
    let out = tmp.join("salida");
    let backend = DirectBackend::new();
    let ctx = TestCtx::new();
    let mut events: Vec<DownloadProgress> = Vec::new();
    let request = direct_request(&server.url("/descargar"), &out);
    let path = backend
        .run(&request, &ctx, &mut |progress| events.push(progress))
        .unwrap();

    assert_eq!(path, out.join("informe final.pdf"));
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert!(events.len() >= 2);
    let last = events.last().unwrap();
    assert_eq!(last.fraction, Some(1.0));
    assert_eq!(last.total_bytes, Some(data.len() as u64));
    assert_eq!(last.downloaded_bytes, Some(data.len() as u64));
    assert!(
        events
            .iter()
            .any(|event| event.total_bytes == Some(data.len() as u64)
                && event.downloaded_bytes.unwrap_or(0) > 0)
    );
    assert!(no_part_files(&out).is_empty());
}

#[test]
fn corrige_extension_por_sniffing_cuando_la_url_no_tiene_extension() {
    let data = payload(b"\x89PNG\r\n\x1a\n", 40_000);
    let body = data.clone();
    let server =
        TestServer::start(move |_req| Response::ok("application/octet-stream", body.clone()));
    let tmp = TempDir::new("direct-sniff");
    let out = tmp.join("salida");
    let backend = DirectBackend::new();
    let ctx = TestCtx::new();
    let request = direct_request(&server.url("/descarga/archivo"), &out);
    let path = backend.run(&request, &ctx, &mut |_| {}).unwrap();
    assert_eq!(path, out.join("archivo.png"));
    assert_eq!(std::fs::read(&path).unwrap(), data);
}

#[test]
fn pausa_conserva_parcial_y_reanuda_con_range() {
    let data = payload(b"", 600_000);
    let body = data.clone();
    let server = TestServer::start(move |req| {
        file_response(req, &body, "application/octet-stream")
            .throttled(16 * 1024, Duration::from_millis(8))
    });
    let tmp = TempDir::new("direct-resume");
    let out = tmp.join("salida");
    let backend = DirectBackend::new();
    let request = direct_request(&server.url("/archivo.bin"), &out);

    let partial_size;
    {
        let ctx = TestCtx::new();
        let cancel = ctx.token.clone();
        let mut cancelled = false;
        let result = backend.run(&request, &ctx, &mut |progress| {
            if !cancelled && progress.downloaded_bytes.unwrap_or(0) > 100_000 {
                cancelled = true;
                cancel.cancel();
            }
        });
        let error = result.unwrap_err();
        assert!(cancelled);
        assert!(error.to_string().contains("cancelado"), "{error}");
        let part = out.join("archivo.bin.part");
        assert!(part.is_file());
        partial_size = std::fs::metadata(&part).unwrap().len();
        assert!(partial_size > 0 && partial_size < data.len() as u64);
        assert!(!out.join("archivo.bin").exists());
    }

    server.clear_requests();
    let ctx = TestCtx::new();
    let mut events: Vec<DownloadProgress> = Vec::new();
    let path = backend
        .run(&request, &ctx, &mut |progress| events.push(progress))
        .unwrap();
    assert_eq!(path, out.join("archivo.bin"));
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert!(no_part_files(&out).is_empty());

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let expected_range = format!("bytes={partial_size}-");
    assert_eq!(requests[0].header("range"), Some(expected_range.as_str()));
    assert!(
        events
            .iter()
            .any(|event| event.total_bytes == Some(data.len() as u64))
    );
    assert_eq!(events.last().unwrap().fraction, Some(1.0));
}

#[test]
fn error_http_y_url_no_soportada() {
    let server = TestServer::start(|_req| Response::status(404, "no existe"));
    let tmp = TempDir::new("direct-error");
    let backend = DirectBackend::new();
    let ctx = TestCtx::new();
    let request = direct_request(&server.url("/nada.bin"), tmp.path());
    let error = backend.run(&request, &ctx, &mut |_| {}).unwrap_err();
    assert!(error.to_string().contains("404"), "{error}");

    let bad = direct_request("ftp://x.test/a.bin", tmp.path());
    assert!(backend.run(&bad, &ctx, &mut |_| {}).is_err());
    assert!(!backend.can_handle("ftp://x.test/a.bin"));
    assert!(backend.can_handle("https://x.test/a.bin"));
}

#[test]
fn descubre_recursos_de_una_pagina_html_servida() {
    let page = r##"<html><head><meta property="og:image" content="/img/portada.jpg"></head><body>
      <a href="/docs/manual.pdf">manual</a>
      <a href="/otra.html">otra</a>
      <img src="fotos/equipo.png">
      <video src="/media/clip.mp4"></video>
      <a href="/stream/master.m3u8">stream</a>
    </body></html>"##;
    let server = TestServer::start(move |req| match req.path.as_str() {
        "/pagina/index.html" => Response::text("text/html; charset=utf-8", page),
        "/archivo.bin" => Response::ok("application/octet-stream", vec![1, 2, 3]),
        _ => Response::status(404, "no existe"),
    });
    let ctx = TestCtx::new();
    let page_url = server.url("/pagina/index.html");
    let links = detect_resources(&page_url, &ctx).unwrap();
    let urls: Vec<String> = links.iter().map(|link| link.url.clone()).collect();
    // Página con vídeo real: la portada y la imagen suelta son decoración y no se ofrecen;
    // quedan el archivo, los dos vídeos y la opción de lista.
    assert_eq!(
        urls,
        vec![
            server.url("/docs/manual.pdf"),
            server.url("/media/clip.mp4"),
            server.url("/stream/master.m3u8"),
            page_url.clone(),
        ]
    );
    assert_eq!(links[0].kind, DownloadKind::File);
    assert_eq!(links[1].kind, DownloadKind::Video);
    assert_eq!(links[2].kind, DownloadKind::Video);
    assert_eq!(links[2].extension.as_deref(), Some("m3u8"));
    // Con varios recursos se añade la opción de lista al final.
    assert_eq!(links[3].kind, DownloadKind::Playlist);
    assert_eq!(links[3].label, "Lista (3)");
    assert_eq!(links[3].extension, None);
    assert!(links.iter().all(|link| !link.preview));

    // Un recurso binario no se analiza como HTML.
    let error = detect_resources(&server.url("/archivo.bin"), &ctx).unwrap_err();
    assert!(
        error.to_string().contains("no es una página HTML"),
        "{error}"
    );

    // Con el token cancelado no se hace la petición.
    ctx.token.cancel();
    let cancelled = detect_resources(&server.url("/pagina/index.html"), &ctx).unwrap_err();
    assert!(cancelled.to_string().contains("cancelado"));
}

mod common;

use common::{Response, TempDir, TestServer};
use dux_contracts::download::DownloadKind;
use dux_downloads::{Engine, probe};

#[test]
fn probe_encuentra_recursos_en_pagina_sin_sidecars() {
    let empty = TempDir::new("no-sidecars");
    // Este binario de test solo tiene esta prueba: aislar los sidecars es seguro.
    // `set_var` es unsafe desde Rust 2024.
    unsafe {
        std::env::set_var("DUX_SIDECARS", empty.path());
    }
    let page = "<html><body><img src=\"/img/a.png\"><a href=\"/archivos/guia.pdf\">guia</a><a href=\"/stream/x.m3u8\">x</a><a href=\"/otra.html\">otra</a></body></html>";
    let server = TestServer::start(move |req| match req.path.as_str() {
        "/pagina.html" => Response::text("text/html; charset=utf-8", page),
        _ => Response::status(404, "no existe"),
    });
    let tmp = TempDir::new("probe-html");
    let (engine, _events) = Engine::new(tmp.join("downloads.json"), tmp.join("out"), 2);

    // Extensión directa: no necesita red ni sidecars.
    let direct = probe("https://ejemplo.test/video.mp4?x=1").unwrap();
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].id, "direct");
    assert_eq!(direct[0].kind, DownloadKind::Video);

    // Página HTML con un vídeo real: la imagen suelta (decoración) se descarta; quedan el
    // archivo, el vídeo y una opción de lista con ambos.
    let formats = engine.probe(&server.url("/pagina.html")).unwrap();
    let ids: Vec<String> = formats.iter().map(|format| format.id.clone()).collect();
    let page_url = server.url("/pagina.html");
    assert_eq!(
        ids,
        vec![
            format!("res:{}", server.url("/archivos/guia.pdf")),
            format!("res:{}", server.url("/stream/x.m3u8")),
            format!("list:{page_url}"),
        ]
    );
    assert_eq!(formats[0].kind, DownloadKind::File);
    assert_eq!(formats[0].extension, "pdf");
    assert_eq!(formats[0].label, "guia.pdf");
    assert_eq!(formats[1].kind, DownloadKind::Video);
    assert_eq!(formats[1].extension, "m3u8");
    assert_eq!(formats[2].kind, DownloadKind::Playlist);
    assert_eq!(formats[2].label, "Lista (2)");
    assert_eq!(formats[2].extension, "");

    // URL sin extensión y sin sidecars: se intenta analizar como HTML y, si no, cae a directo.
    let fallback = engine.discover(&server.url("/sin-extension")).unwrap();
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].id, "direct");

    // Esquema no admitido.
    assert!(probe("ftp://x.test/archivo.zip").is_err());

    // Página tipo Next.js: el vídeo viaja por un endpoint XHR/JSON de la misma página.
    let xhr_page = r#"<html><body>
      <video poster="/img/poster.webp"></video>
      <a href="/api/navegacion">no es xhr</a>
      <script>self.__next_f.push([1,"7:{\"previewSrc\":\"/preview/index.m3u8\"}\n"])</script>
      <script>fetch('/api/reproductor/42').then(function (r) { return r.json(); });</script>
      <script>fetch('/api/extra1'); fetch('/api/extra2'); fetch('/api/extra3'); fetch('/api/extra4');</script>
    </body></html>"#;
    let xhr_server = TestServer::start(move |req| match req.path.as_str() {
        "/videos/1" => Response::text("text/html; charset=utf-8", xhr_page),
        "/api/reproductor/42" => Response::text(
            "application/json; charset=utf-8",
            r#"{"sources":[{"file":"/media/video.mp4","label":"720p","type":"video/mp4"},{"file":"/stream/master.m3u8","label":"HLS"}]}"#,
        ),
        "/api/banner/red" => Response::new(200, "image/png", vec![0x89, b'P', b'N', b'G']),
        path if path.starts_with("/api/") => Response::text("application/json", r#"{"ok":true}"#),
        _ => Response::status(404, "no existe"),
    });
    let temp = TempDir::new("probe-xhr");
    let (xhr_engine, _events) = Engine::new(temp.join("downloads.json"), temp.join("out"), 2);
    let xhr_url = xhr_server.url("/videos/1");
    let formats = xhr_engine.probe(&xhr_url).unwrap();
    let ids: Vec<String> = formats.iter().map(|format| format.id.clone()).collect();
    assert_eq!(
        ids,
        vec![
            format!("res:{}", xhr_server.url("/media/video.mp4")),
            format!("res:{}", xhr_server.url("/stream/master.m3u8")),
            format!("list:{xhr_url}"),
        ],
        "se descartan la vista previa y el póster, y se añaden los medios del XHR y la lista"
    );
    assert_eq!(formats[0].kind, DownloadKind::Video);
    assert_eq!(formats[0].extension, "mp4");
    assert_eq!(formats[1].kind, DownloadKind::Video);
    assert_eq!(formats[1].extension, "m3u8");
    assert_eq!(formats[2].label, "Lista (2)");
    let requested: Vec<String> = xhr_server
        .requests()
        .into_iter()
        .map(|request| request.path)
        .collect();
    assert!(requested.iter().any(|path| path == "/api/reproductor/42"));
    assert!(
        !requested.iter().any(|path| path == "/api/navegacion"),
        "los enlaces de navegación /api no se siguen"
    );
    assert!(
        !requested.iter().any(|path| path == "/preview/index.m3u8"),
        "las vistas previas no se descargan como recursos"
    );
    let api_requests = requested
        .iter()
        .filter(|path| path.starts_with("/api/"))
        .count();
    assert!(
        api_requests <= 4,
        "se limita el número de endpoints seguidos: {api_requests}"
    );

    // La opción de lista descarga todos los recursos de la página en la carpeta de salida.
    let list_page = r#"<html><body><a href="/archivo1.txt">Uno</a><a href="/sub/archivo2.txt">Dos</a></body></html>"#;
    let list_server = TestServer::start(move |req| match req.path.as_str() {
        "/lista.html" => Response::text("text/html; charset=utf-8", list_page),
        "/archivo1.txt" => Response::text("text/plain; charset=utf-8", "contenido uno"),
        "/sub/archivo2.txt" => Response::text("text/plain; charset=utf-8", "contenido dos"),
        _ => Response::status(404, "no existe"),
    });
    let list_tmp = TempDir::new("probe-lista");
    let list_out = list_tmp.join("out");
    let (list_engine, _events) = Engine::new(list_tmp.join("downloads.json"), list_out.clone(), 1);
    let list_url = list_server.url("/lista.html");
    let formats = list_engine.probe(&list_url).unwrap();
    let list_format = formats
        .into_iter()
        .find(|format| format.kind == DownloadKind::Playlist)
        .expect("opción de lista");
    assert_eq!(list_format.id, format!("list:{list_url}"));
    assert_eq!(list_format.label, "Lista (2)");
    let id = list_engine.enqueue(&list_url, list_format, None);
    assert!(list_engine.wait_idle(std::time::Duration::from_secs(20)));
    let entry = list_engine.entry(id).expect("entrada de lista");
    assert_eq!(entry.state, dux_downloads::DownloadState::Completed);
    assert_eq!(entry.kind, DownloadKind::Playlist);
    assert_eq!(entry.backend, "page-list");
    let first = entry.file_path.clone().expect("primer archivo");
    assert!(first.is_file(), "no existe {}", first.display());
    assert_eq!(first.file_name().unwrap(), "archivo1.txt");
    assert_eq!(
        std::fs::read(list_out.join("archivo1.txt")).unwrap(),
        b"contenido uno"
    );
    assert_eq!(
        std::fs::read(list_out.join("archivo2.txt")).unwrap(),
        b"contenido dos"
    );
}

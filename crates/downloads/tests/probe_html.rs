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

    // Página HTML: recursos como formatos `res:<url>`.
    let formats = engine.probe(&server.url("/pagina.html")).unwrap();
    let urls: Vec<String> = formats
        .iter()
        .map(|format| {
            format
                .id
                .strip_prefix("res:")
                .expect("id de recurso")
                .to_string()
        })
        .collect();
    assert_eq!(
        urls,
        vec![
            server.url("/img/a.png"),
            server.url("/archivos/guia.pdf"),
            server.url("/stream/x.m3u8"),
        ]
    );
    assert_eq!(formats[0].kind, DownloadKind::Images);
    assert_eq!(formats[0].extension, "png");
    assert_eq!(formats[0].label, "a.png");
    assert_eq!(formats[1].kind, DownloadKind::File);
    assert_eq!(formats[1].extension, "pdf");
    assert_eq!(formats[2].kind, DownloadKind::Video);
    assert_eq!(formats[2].extension, "m3u8");

    // URL sin extensión y sin sidecars: se intenta analizar como HTML y, si no, cae a directo.
    let fallback = engine.discover(&server.url("/sin-extension")).unwrap();
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].id, "direct");

    // Esquema no admitido.
    assert!(probe("ftp://x.test/archivo.zip").is_err());
}

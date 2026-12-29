use super::*;

#[test]
fn rutado_por_url_y_formato() {
    assert_eq!(
        resolve_route("https://x.test/video.mp4", "direct"),
        ("https://x.test/video.mp4".to_string(), BackendKind::Direct)
    );
    assert_eq!(
        resolve_route("https://x.test/master.m3u8", "source"),
        ("https://x.test/master.m3u8".to_string(), BackendKind::Hls)
    );
    assert_eq!(
        resolve_route("https://x.test/pagina", "res:https://cdn.test/foto.jpg"),
        ("https://cdn.test/foto.jpg".to_string(), BackendKind::Direct)
    );
    assert_eq!(
        resolve_route("https://x.test/pagina", "res:https://cdn.test/index.m3u8"),
        ("https://cdn.test/index.m3u8".to_string(), BackendKind::Hls)
    );
    assert_eq!(
        resolve_route("https://x.test/pagina", GALLERY_FORMAT_ID),
        ("https://x.test/pagina".to_string(), BackendKind::GalleryDl)
    );
    assert_eq!(
        resolve_route("https://x.test/pagina", "list:https://x.test/pagina"),
        ("https://x.test/pagina".to_string(), BackendKind::List)
    );
    assert_eq!(
        resolve_route("https://x.test/pagina", "137+140"),
        ("https://x.test/pagina".to_string(), BackendKind::YtDlp)
    );
    assert_eq!(BackendKind::parse("page-list"), Some(BackendKind::List));
}

#[test]
fn normaliza_formatos_de_recursos() {
    let (url, backend, id) =
        normalize_route("https://x.test/pagina", "res:https://cdn.test/archivo.pdf");
    assert_eq!(url, "https://cdn.test/archivo.pdf");
    assert_eq!(backend, BackendKind::Direct);
    assert_eq!(id, "direct");

    let (url, backend, id) =
        normalize_route("https://x.test/pagina", "res:https://cdn.test/master.m3u8");
    assert_eq!(url, "https://cdn.test/master.m3u8");
    assert_eq!(backend, BackendKind::Hls);
    assert_eq!(id, "source");

    let (url, backend, id) = normalize_route("https://x.test/pagina", "137+140");
    assert_eq!(url, "https://x.test/pagina");
    assert_eq!(backend, BackendKind::YtDlp);
    assert_eq!(id, "137+140");

    let (url, backend, id) = normalize_route("https://x.test/pagina", "list:https://x.test/pagina");
    assert_eq!(url, "https://x.test/pagina");
    assert_eq!(backend, BackendKind::List);
    assert_eq!(id, "list");
}

#[test]
fn titulo_desde_url() {
    assert_eq!(
        title_from_url("https://x.test/carpeta/video%20final.mp4?x=1"),
        "video%20final.mp4"
    );
    assert_eq!(title_from_url("https://x.test/"), "x.test");
    assert_eq!(title_from_url("   "), "descarga");
}

#[test]
fn cambiar_carpeta_de_descargas_afecta_a_las_nuevas() {
    let base = std::env::temp_dir().join(format!("dux-engine-carpeta-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let (engine, _events) = Engine::new(base.join("store.json"), base.join("vieja"), 1);
    assert_eq!(engine.download_dir(), base.join("vieja"));
    let formato = || {
        DownloadFormat::new(
            "direct",
            "Archivo",
            "mp4",
            dux_contracts::download::DownloadKind::Video,
        )
    };
    // Las ya encoladas conservan la carpeta con la que se crearon.
    let antes = engine.enqueue("ftp://invalida.test/antes.mp4", formato(), None);
    engine.set_download_dir(base.join("nueva"));
    assert_eq!(engine.download_dir(), base.join("nueva"));
    let despues = engine.enqueue("ftp://invalida.test/despues.mp4", formato(), None);
    // Una carpeta explícita manda sobre la del motor.
    let explicita = engine.enqueue(
        "ftp://invalida.test/explicita.mp4",
        formato(),
        Some(base.join("otra")),
    );
    let entrada = |id: DownloadId| {
        engine
            .list()
            .into_iter()
            .find(|entry| entry.id == id)
            .expect("entrada")
    };
    assert_eq!(entrada(antes).output_dir, base.join("vieja"));
    assert_eq!(entrada(despues).output_dir, base.join("nueva"));
    assert_eq!(entrada(explicita).output_dir, base.join("otra"));
    engine.shutdown();
    let _ = std::fs::remove_dir_all(&base);
}

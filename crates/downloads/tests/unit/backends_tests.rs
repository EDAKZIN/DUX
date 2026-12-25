use super::*;

#[test]
fn reconoce_extensiones_directas_y_hls() {
    assert!(has_direct_extension("https://x.test/video.mp4?token=1"));
    assert!(has_direct_extension("https://x.test/foto.JPG"));
    assert!(!has_direct_extension("https://x.test/ver?i=2"));
    assert!(!has_direct_extension("https://x.test/pagina.html"));
    assert!(is_hls_url("https://x.test/master.m3u8?x=1"));
    assert!(!is_hls_url("https://x.test/video.mp4"));
    assert_eq!(url_extension("https://x.test/a.tar.gz"), Some("gz".into()));
    assert_eq!(url_extension("https://x.test/sin_extension"), None);
}

#[test]
fn clasifica_extensiones() {
    assert_eq!(kind_for_extension("mp4"), DownloadKind::Video);
    assert_eq!(kind_for_extension("MP3"), DownloadKind::Audio);
    assert_eq!(kind_for_extension("png"), DownloadKind::Images);
    assert_eq!(kind_for_extension("zip"), DownloadKind::File);
}

#[test]
fn resuelve_urls_relativas() {
    assert_eq!(
        resolve_url("https://x.test/a/b.html", "c.mp4").as_deref(),
        Some("https://x.test/a/c.mp4")
    );
    assert_eq!(
        resolve_url("https://x.test/a/", "../d.png").as_deref(),
        Some("https://x.test/d.png")
    );
    assert_eq!(resolve_url("https://x.test/", "mailto:a@b.c"), None);
    assert_eq!(
        resolve_url("https://x.test/", "//cdn.test/x.jpg").as_deref(),
        Some("https://cdn.test/x.jpg")
    );
}

#[test]
fn limpia_nombres_invalidos() {
    assert_eq!(
        sanitize_filename("a/b:c*d?.mp4").as_deref(),
        Some("a_b_c_d_.mp4")
    );
    assert_eq!(sanitize_filename("  ...  "), None);
    assert_eq!(sanitize_filename("CON.txt").as_deref(), Some("_CON.txt"));
    assert_eq!(
        sanitize_filename("normal.mp4").as_deref(),
        Some("normal.mp4")
    );
}

#[test]
fn ruta_unica_anade_sufijo() {
    let dir = std::env::temp_dir().join(format!(
        "dux-downloads-unique-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let first = unique_path(&dir, "foto.jpg");
    assert_eq!(first, dir.join("foto.jpg"));
    std::fs::write(&first, b"x").unwrap();
    let second = unique_path(&dir, "foto.jpg");
    assert_eq!(second, dir.join("foto (1).jpg"));
    assert_eq!(part_path_for(&first), dir.join("foto.jpg.part"));
    let _ = std::fs::remove_dir_all(&dir);
}

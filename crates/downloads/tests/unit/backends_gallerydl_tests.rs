use super::*;
use std::path::PathBuf;

#[test]
fn reconoce_dominios_y_rutas_de_galeria() {
    let backend = GalleryDlBackend::new();
    assert!(backend.can_handle("https://imgur.com/gallery/abc123"));
    assert!(backend.can_handle("https://www.instagram.com/p/XYZ/"));
    assert!(backend.can_handle("https://ejemplo.test/albums/vacaciones"));
    assert!(backend.can_handle("https://sub.pixiv.net/artworks/1"));
    assert!(!backend.can_handle("https://ejemplo.test/noticia.html"));
    assert!(!backend.can_handle("https://ejemplo.test/foto.jpg"));
    assert!(!backend.can_handle("https://x.test/master.m3u8"));
    assert!(!backend.can_handle("https://ejemplo.test/pagina?x=1"));
    assert!(!backend.can_handle("ftp://imgur.com/gallery/abc"));
}

#[test]
fn parsea_lineas_de_salida() {
    assert_eq!(
        parse_output_line(r"C:\Descargas\imgur\abc123_1.jpg"),
        GalleryLine::File(PathBuf::from(r"C:\Descargas\imgur\abc123_1.jpg"))
    );
    assert_eq!(
        parse_output_line("/home/user/gallery/pixiv/1_p0.png"),
        GalleryLine::File(PathBuf::from("/home/user/gallery/pixiv/1_p0.png"))
    );
    assert_eq!(
        parse_output_line("# 3/10"),
        GalleryLine::Count {
            done: 3,
            total: Some(10)
        }
    );
    assert_eq!(
        parse_output_line("[imgur][abc123] título de la galería"),
        GalleryLine::Other
    );
    assert_eq!(
        parse_output_line("[download][warning] algo pasó"),
        GalleryLine::Other
    );
    assert_eq!(parse_output_line("texto suelto"), GalleryLine::Other);
    assert_eq!(parse_output_line("   "), GalleryLine::Other);
    assert_eq!(parse_output_line("# sin contador"), GalleryLine::Other);
}

#[test]
fn formats_devuelve_galeria() {
    let backend = GalleryDlBackend::new();
    struct Ctx;
    impl Progress for Ctx {
        fn report(&self, _fraction: Option<f32>, _message: &str) {}
        fn cancel_token(&self) -> dux_contracts::task::CancelToken {
            dux_contracts::task::CancelToken::new()
        }
    }
    let formats = backend
        .formats("https://imgur.com/gallery/abc123", &Ctx)
        .unwrap();
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].id, GALLERY_FORMAT_ID);
    assert_eq!(formats[0].kind, DownloadKind::Images);
    assert_eq!(formats[0].label, "Galería de imágenes");
    assert_eq!(formats[0].extension, "");
}

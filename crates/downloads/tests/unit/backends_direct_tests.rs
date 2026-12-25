use super::*;

#[test]
fn detecta_firmas_binarias() {
    assert_eq!(sniff_bytes(b"%PDF-1.7 ...").unwrap().extension, "pdf");
    assert_eq!(
        sniff_bytes(b"\x89PNG\r\n\x1a\nrest").unwrap().kind,
        DownloadKind::Images
    );
    assert_eq!(
        sniff_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().extension,
        "jpg"
    );
    assert_eq!(sniff_bytes(b"GIF89a...").unwrap().extension, "gif");
    assert_eq!(
        sniff_bytes(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().extension,
        "webp"
    );
    assert_eq!(
        sniff_bytes(b"RIFF\0\0\0\0WAVEfmt ").unwrap().extension,
        "wav"
    );
    let mp4 = b"\0\0\0\x18ftypmp42\0\0\0\0";
    assert_eq!(sniff_bytes(mp4).unwrap().kind, DownloadKind::Video);
    assert_eq!(sniff_bytes(mp4).unwrap().extension, "mp4");
    assert_eq!(sniff_bytes(b"ID3\x04\0\0").unwrap().extension, "mp3");
    assert_eq!(sniff_bytes(b"fLaC\0\0").unwrap().kind, DownloadKind::Audio);
    assert_eq!(sniff_bytes(b"OggS\0\0").unwrap().extension, "ogg");
    assert_eq!(sniff_bytes(b"PK\x03\x04rest").unwrap().extension, "zip");
    assert_eq!(sniff_bytes(&[0x1F, 0x8B, 0x08]).unwrap().extension, "gz");
    assert_eq!(
        sniff_bytes(b"  <!DOCTYPE html><html>").unwrap().extension,
        "html"
    );
    assert_eq!(sniff_bytes(b"hola mundo"), None);
}

#[test]
fn mapea_content_type_a_extension() {
    assert_eq!(extension_from_content_type("application/pdf"), Some("pdf"));
    assert_eq!(
        extension_from_content_type("image/jpeg; charset=binary"),
        Some("jpg")
    );
    assert_eq!(extension_from_content_type("video/mp4"), Some("mp4"));
    assert_eq!(extension_from_content_type("audio/mpeg"), Some("mp3"));
    assert_eq!(extension_from_content_type("application/zip"), Some("zip"));
    assert_eq!(
        extension_from_content_type("application/octet-stream"),
        None
    );
}

#[test]
fn extrae_nombre_de_content_disposition() {
    assert_eq!(
        filename_from_content_disposition("attachment; filename=\"informe final.pdf\""),
        Some("informe final.pdf".into())
    );
    assert_eq!(
        filename_from_content_disposition("attachment; filename=plano.zip"),
        Some("plano.zip".into())
    );
    assert_eq!(
        filename_from_content_disposition(
            "attachment; filename=\"fallback.txt\"; filename*=UTF-8''ni%C3%B1o%20raro%20%2B.txt"
        ),
        Some("niño raro +.txt".into())
    );
    assert_eq!(filename_from_content_disposition("inline"), None);
    assert_eq!(
        filename_from_content_disposition("attachment; filename=\"con;punto.txt\"; size=4"),
        Some("con;punto.txt".into())
    );
}

#[test]
fn elige_nombre_entre_cabecera_url_y_tipo() {
    assert_eq!(
        detect_filename(
            Some("attachment; filename=\"otro.pdf\""),
            "https://x.test/descarga?id=1",
            Some("application/pdf")
        ),
        "otro.pdf"
    );
    assert_eq!(
        detect_filename(None, "https://x.test/fotos/playa.jpg?w=800", None),
        "playa.jpg"
    );
    assert_eq!(
        detect_filename(
            None,
            "https://x.test/descarga/archivo",
            Some("application/pdf")
        ),
        "archivo.pdf"
    );
    assert_eq!(detect_filename(None, "https://x.test/", None), "descarga");
}

#[test]
fn corrige_extension_con_sniffing() {
    let pdf = sniff_bytes(b"%PDF-1.7");
    assert_eq!(apply_sniff("archivo.bin", pdf), "archivo.pdf");
    assert_eq!(apply_sniff("archivo", pdf), "archivo.pdf");
    assert_eq!(apply_sniff("archivo.php", pdf), "archivo.pdf");
    assert_eq!(apply_sniff("archivo.mp4", pdf), "archivo.mp4");
    assert_eq!(apply_sniff("archivo.pdf", None), "archivo.pdf");
}

#[test]
fn interpreta_content_range() {
    assert_eq!(parse_content_range_total("bytes 100-199/1000"), Some(1000));
    assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
    assert_eq!(parse_content_range_total("raro"), None);
}

#[test]
fn nombre_final_desde_parcial() {
    assert_eq!(
        final_name_from_part(Path::new(r"C:\d\video final.mp4.part")),
        "video final.mp4"
    );
}

#[test]
fn formato_directo_y_can_handle() {
    let backend = DirectBackend::new();
    assert!(backend.can_handle("https://x.test/a.zip"));
    assert!(!backend.can_handle("https://x.test/a.m3u8"));
    struct Ctx;
    impl Progress for Ctx {
        fn report(&self, _fraction: Option<f32>, _message: &str) {}
        fn cancel_token(&self) -> dux_contracts::task::CancelToken {
            dux_contracts::task::CancelToken::new()
        }
    }
    let formats = backend
        .formats("https://x.test/video.mp4?x=1", &Ctx)
        .unwrap();
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].id, "direct");
    assert_eq!(formats[0].extension, "mp4");
    assert_eq!(formats[0].kind, DownloadKind::Video);
    assert_eq!(formats[0].label, "Archivo");
}

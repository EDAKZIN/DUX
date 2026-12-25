use super::*;

#[test]
fn formato_con_encadenadores() {
    let format = DownloadFormat::new("137+140", "1080p MP4", "mp4", DownloadKind::Video)
        .with_height(1080)
        .with_bitrate_kbps(4500)
        .with_size_bytes(120_000_000);
    assert_eq!(format.id, "137+140");
    assert_eq!(format.extension, "mp4");
    assert_eq!(format.kind, DownloadKind::Video);
    assert_eq!(format.height, Some(1080));
    assert_eq!(format.bitrate_kbps, Some(4500));
    assert_eq!(format.size_bytes, Some(120_000_000));
}

#[test]
fn error_muestra_su_mensaje_y_convierte() {
    let error = DownloadError::new("sin red");
    assert_eq!(error.to_string(), "sin red");
    let from_str: DownloadError = "fallo".into();
    assert_eq!(from_str, DownloadError("fallo".to_string()));
    let boxed: Box<dyn std::error::Error> = Box::new(error);
    assert_eq!(boxed.to_string(), "sin red");
}

#[test]
fn avance_por_defecto_y_con_mensaje() {
    let progress = DownloadProgress::default();
    assert_eq!(progress.fraction, None);
    assert!(progress.message.is_empty());
    let progress = DownloadProgress::new("iniciando");
    assert_eq!(progress.message, "iniciando");
    assert_eq!(progress.speed_bytes_per_sec, None);
}

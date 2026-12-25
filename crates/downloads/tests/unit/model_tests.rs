use super::*;

#[test]
fn entrada_y_tipo_json_roundtrip() {
    let format = DownloadFormat::new("direct", "Archivo", "zip", DownloadKind::File);
    let entry = DownloadEntry::new(
        DownloadId(7),
        "https://ejemplo.test/a.zip".into(),
        &format,
        PathBuf::from(r"C:\descargas"),
        "direct",
        "a.zip".into(),
    );
    let text = serde_json::to_string(&entry).unwrap();
    let back: DownloadEntry = serde_json::from_str(&text).unwrap();
    assert_eq!(back, entry);
    assert!(text.contains("\"kind\":\"file\""));
    assert!(text.contains("\"state\":\"queued\""));
}

#[test]
fn estados_terminales_y_activos() {
    assert!(DownloadState::Completed.is_terminal());
    assert!(DownloadState::Failed.is_terminal());
    assert!(DownloadState::Cancelled.is_terminal());
    assert!(!DownloadState::Running.is_terminal());
    assert!(DownloadState::Paused.is_active());
    assert!(!DownloadState::Paused.is_terminal());
    assert_eq!(DownloadState::Running.to_string(), "running");
}

#[test]
fn tipo_desconocido_falla() {
    assert_eq!(kind_serde::from_str("video"), Some(DownloadKind::Video));
    assert_eq!(kind_serde::from_str("raro"), None);
    let format = DownloadFormat::new("direct", "Archivo", "bin", DownloadKind::File);
    let entry = DownloadEntry::new(
        DownloadId(1),
        "https://ejemplo.test/a.bin".into(),
        &format,
        PathBuf::from("."),
        "direct",
        "a.bin".into(),
    );
    let mut value = serde_json::to_value(&entry).unwrap();
    assert_eq!(value["kind"], "file");
    value["kind"] = serde_json::json!("raro");
    assert!(serde_json::from_value::<DownloadEntry>(value).is_err());
}

#[test]
fn evento_expone_su_id() {
    assert_eq!(DownloadEvent::Cancelled(DownloadId(3)).id(), DownloadId(3));
}

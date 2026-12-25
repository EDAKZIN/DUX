use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-sidecars-{name}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn resuelve_ejecutables_por_nombre_logico_y_extension() {
    let dir = temp_dir("resolve");
    fs::write(dir.join("ffmpeg.exe"), b"").unwrap();
    fs::write(dir.join("pdfium.dll"), b"").unwrap();

    assert_eq!(resolve_in("ffmpeg", &dir), Some(dir.join("ffmpeg.exe")));
    assert_eq!(resolve_in("ffmpeg.exe", &dir), Some(dir.join("ffmpeg.exe")));
    assert_eq!(resolve_in("pdfium.dll", &dir), Some(dir.join("pdfium.dll")));
    assert_eq!(resolve_in("yt-dlp", &dir), None);
    assert_eq!(resolve_in("pdfium", &dir), None);
}

#[test]
fn encuentra_vendor_bin_en_un_ancestro() {
    let root = temp_dir("ancestro");
    let nested = root.join("target").join("debug");
    fs::create_dir_all(&nested).unwrap();
    let vendor = root.join("vendor").join("bin");
    fs::create_dir_all(&vendor).unwrap();

    assert_eq!(
        find_upwards(&nested, Path::new(DEV_SIDECAR_DIR)),
        Some(vendor)
    );
    assert_eq!(find_upwards(&nested, Path::new("no/existe")), None);
}

#[test]
fn require_falla_con_mensaje_claro_si_no_existe() {
    let error = require("binario-que-no-existe-dux").unwrap_err();
    let message = error.to_string();
    assert!(message.contains("binario-que-no-existe-dux"));
    assert!(message.contains("fetch-deps"));
}

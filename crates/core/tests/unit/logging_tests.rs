use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_file(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-log-{name}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir.join("dux.log")
}

#[test]
fn escribe_lineas_con_nivel() {
    let path = temp_file("escribe");
    let logger = Logger::with_limit(&path, 1024 * 1024);
    logger.log(Level::Info, "hola mundo");
    logger.log(Level::Error, "algo fallo");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("[INFO] hola mundo"));
    assert!(text.contains("[ERROR] algo fallo"));
}

#[test]
fn rota_al_superar_el_limite() {
    let path = temp_file("rota");
    let logger = Logger::with_limit(&path, 64);
    logger.log(
        Level::Info,
        "primera linea bastante larga para superar el limite",
    );
    let old = path.with_file_name("dux.log.old");
    assert!(old.exists(), "deberia existir el log rotado");
    assert!(path.exists(), "deberia existir un log nuevo");
    logger.log(Level::Info, "segunda");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("segunda"));
    assert!(!text.contains("primera"));
}

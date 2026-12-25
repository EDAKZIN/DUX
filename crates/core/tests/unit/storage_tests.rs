use super::*;
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Notes {
    items: Vec<String>,
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-store-{name}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn archivo_ausente_devuelve_none_o_default() {
    let dir = temp_dir("ausente");
    let path = dir.join("notes.json");
    assert!(load::<Notes>(&path).unwrap().is_none());
    let result = load_or_recover::<Notes>(&path);
    assert_eq!(result.status, LoadStatus::Missing);
    assert_eq!(result.data, Notes::default());
}

#[test]
fn guarda_y_carga_roundtrip() {
    let dir = temp_dir("roundtrip");
    let path = dir.join("sub").join("notes.json");
    let notes = Notes {
        items: vec!["uno".into(), "dos".into()],
    };
    save(&path, &notes).unwrap();
    assert!(!dir.join("sub").join("notes.json.tmp").exists());
    let loaded = load::<Notes>(&path).unwrap().unwrap();
    assert_eq!(loaded, notes);
}

#[test]
fn corroto_se_aparta_y_devuelve_default() {
    let dir = temp_dir("corrupto");
    let path = dir.join("notes.json");
    fs::write(&path, "{ esto no es json").unwrap();
    let result = load_or_recover::<Notes>(&path);
    assert_eq!(result.data, Notes::default());
    match &result.status {
        LoadStatus::Recovered { backup, .. } => {
            assert_eq!(backup, &dir.join("notes.json.bad"));
            assert!(backup.exists());
        }
        other => panic!("estado inesperado: {other:?}"),
    }
    assert!(!path.exists());
}

#[test]
fn sobrescribe_un_archivo_existente() {
    let dir = temp_dir("sobrescribe");
    let path = dir.join("notes.json");
    save(
        &path,
        &Notes {
            items: vec!["a".into()],
        },
    )
    .unwrap();
    save(
        &path,
        &Notes {
            items: vec!["b".into()],
        },
    )
    .unwrap();
    assert_eq!(load::<Notes>(&path).unwrap().unwrap().items, vec!["b"]);
}

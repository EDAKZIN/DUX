use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_file(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir()
        .join(format!("dux-extras-{name}-{nanos}"))
        .join("extras.json")
}

#[test]
fn almacen_vacio_si_no_existe_o_esta_corrupto() {
    let path = temp_file("vacio");
    assert_eq!(load_store(&path), ExtrasStore::default());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{ roto").unwrap();
    assert_eq!(load_store(&path), ExtrasStore::default());
}

#[test]
fn guarda_y_carga_accesos_y_recordatorios() {
    let path = temp_file("roundtrip");
    let store = ExtrasStore {
        shortcuts: vec![Shortcut {
            name: "DUX".into(),
            target: "https://example.com".into(),
        }],
        reminders: vec![
            Reminder {
                text: "Tarde".into(),
                deadline_unix: 2000,
            },
            Reminder {
                text: "Pronto".into(),
                deadline_unix: 1000,
            },
        ],
    };
    assert!(save_store(&path, &store));
    let loaded = load_store(&path);
    // Los recordatorios se ordenan por vencimiento.
    assert_eq!(loaded.reminders.len(), 2);
    assert_eq!(loaded.reminders[0].text, "Pronto");
    assert_eq!(loaded.reminders[1].deadline_unix, 2000);
    assert_eq!(loaded.shortcuts, store.shortcuts);
    // Ya no se persiste ningún dato de red.
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("network"));
}

#[test]
fn descarta_entradas_invalidas_y_tolera_campos_ausentes() {
    let path = temp_file("invalid");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"{
            "shortcuts": [
                {"name": "Ok", "target": "notepad"},
                {"name": "", "target": "x"},
                {"name": "Sin destino"}
            ],
            "reminders": [
                {"text": "Valido", "deadline_unix": 500},
                {"text": "Sin fecha"}
            ]
        }"#,
    )
    .unwrap();
    let loaded = load_store(&path);
    assert_eq!(loaded.shortcuts.len(), 1);
    assert_eq!(loaded.shortcuts[0].name, "Ok");
    assert_eq!(loaded.reminders.len(), 1);
    assert_eq!(loaded.reminders[0].text, "Valido");
    // Los campos ausentes en un JSON antiguo usan defaults.
    std::fs::write(&path, "{}").unwrap();
    assert_eq!(load_store(&path), ExtrasStore::default());
}

#[test]
fn extras_json_antiguo_con_red_se_ignora_sin_romper() {
    let path = temp_file("legacy-network");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"{
            "shortcuts": [{"name": "Notas", "target": "notepad.exe"}],
            "reminders": [{"text": "Prueba", "deadline_unix": 999}],
            "network": {
                "local_ip": "192.168.1.5",
                "public_ip": "190.1.2.3",
                "adapter": "Wi-Fi",
                "adapter_kind": "wifi",
                "online": true,
                "fetched_at": 500
            }
        }"#,
    )
    .unwrap();
    let loaded = load_store(&path);
    assert_eq!(loaded.shortcuts.len(), 1);
    assert_eq!(loaded.reminders.len(), 1);
    assert!(save_store(&path, &loaded));
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("network"));
}

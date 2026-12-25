use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-screentime-icons-{name}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn guarda_y_carga_rutas_existentes() {
    let dir = temp_dir("guardar");
    let file = dir.join("screentime_icons.json");
    let real = dir.join("app_real.exe");
    std::fs::write(&real, b"no es un exe real").unwrap();
    let mut icons = AppIcons::default();
    icons.load(&file);
    icons
        .paths
        .insert("app_real".to_string(), real.display().to_string());
    icons.paths.insert(
        "fantasma".to_string(),
        dir.join("no-existe.exe").display().to_string(),
    );
    icons.dirty = true;
    icons.save_if_dirty(&file);
    assert!(file.exists());

    // Al cargar se descartan las rutas que ya no existen en disco.
    let mut reloaded = AppIcons::default();
    reloaded.load(&file);
    assert!(reloaded.paths.contains_key("app_real"));
    assert!(!reloaded.paths.contains_key("fantasma"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn escanea_el_propio_proceso() {
    let exe = std::env::current_exe().expect("ejecutable de pruebas");
    let name = exe
        .file_stem()
        .and_then(|stem| stem.to_str())
        .expect("nombre del ejecutable");
    let key = app_key(name);
    let mut needed = BTreeSet::new();
    needed.insert(key.clone());
    let found = running_process_paths(&needed);
    assert!(
        found.contains_key(&key),
        "deberia encontrar el proceso actual {key}"
    );
    // Un nombre inexistente no devuelve nada.
    let mut none = BTreeSet::new();
    none.insert("app-que-no-existe-dux".to_string());
    assert!(running_process_paths(&none).is_empty());
}

#[test]
fn icono_real_o_none_sin_panico() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut icons = AppIcons::default();
    icons
        .paths
        .insert("propio".to_string(), exe.display().to_string());
    let first = icons.icon("propio").map(<[u8]>::to_vec);
    if let Some(png) = &first {
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
    // La segunda consulta sale de la caché (mismo resultado).
    assert_eq!(icons.icon("propio").map(<[u8]>::to_vec), first);
    // Sin ruta conocida no hay icono.
    assert!(icons.icon("sin_ruta").is_none());
}

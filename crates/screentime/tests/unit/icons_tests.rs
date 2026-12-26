use super::*;
use crate::icon_sources::{
    apps_folder_snapshot, clean_executable_path, compact_name, icon_sources_for_app,
    installed_candidate_names, installed_match_score, match_installed_app, match_installed_name,
    normalize_name,
};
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

fn init_com() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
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
    init_com();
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
    // Sin ruta ni app instalada no hay icono.
    assert!(icons.icon("app_que_no_existe_dux_r19").is_none());
}

#[test]
fn normaliza_nombres_y_alias_de_apps() {
    assert_eq!(normalize_name("Configuración!"), "configuracion");
    assert_eq!(normalize_name("  Bloc de Notas  "), "bloc de notas");
    assert_eq!(normalize_name("Notepad++.exe"), "notepad++");
    assert_eq!(normalize_name("Cámara"), "camara");
    assert_eq!(normalize_name("Símbolo del sistema"), "simbolo del sistema");
    assert_eq!(compact_name("Visual Studio Code"), "visualstudiocode");

    let calculator = icon_sources_for_app("calculator");
    for expected in [
        "calculator",
        "calculadora",
        "calc",
        "calculatorapp",
        "windowscalculator",
    ] {
        assert!(
            calculator.iter().any(|source| source == expected),
            "calculator deberia incluir {expected}: {calculator:?}"
        );
    }
    // La clave puede ser cualquier alias del grupo (por ejemplo en español).
    assert!(
        icon_sources_for_app("calculadora")
            .iter()
            .any(|source| source == "calculator")
    );
    assert!(
        icon_sources_for_app("configuracion")
            .iter()
            .any(|source| source == "settings")
    );
    assert!(
        icon_sources_for_app("msedge")
            .iter()
            .any(|source| source == "microsoft edge")
    );
    assert!(
        icon_sources_for_app("wt")
            .iter()
            .any(|source| source == "windowsterminal")
    );
    assert!(
        icon_sources_for_app("notepad")
            .iter()
            .all(|source| source != "notepad++")
    );
    let unknown = icon_sources_for_app("App-Desconocida");
    assert!(unknown.iter().any(|source| source == "app desconocida"));
    assert!(unknown.iter().any(|source| source == "appdesconocida"));
}

#[test]
fn empareja_apps_instaladas_por_nombre_o_paquete() {
    let installed: Vec<String> = [
        "Calculadora",
        "Configuración",
        "Fotos",
        "Bloc de notas",
        "Notepad++",
        "Google Chrome",
        "Microsoft Edge",
        "Visual Studio Code",
        "Spotify",
        "Explorador de archivos",
        "Terminal",
        "Microsoft Store",
        "Reproductor multimedia",
        "Administrador de tareas",
        "Paint",
        "Herramienta Recortes",
        "Símbolo del sistema",
        "PowerShell",
        "Reloj",
        "Cámara",
        "Word",
        "Excel",
        "PowerPoint",
        "Correo",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();

    for (key, expected) in [
        ("calculator", "Calculadora"),
        ("calc", "Calculadora"),
        ("calculatorapp", "Calculadora"),
        ("settings", "Configuración"),
        ("systemsettings", "Configuración"),
        ("photos", "Fotos"),
        ("notepad", "Bloc de notas"),
        ("notepad++", "Notepad++"),
        ("chrome", "Google Chrome"),
        ("msedge", "Microsoft Edge"),
        ("edge", "Microsoft Edge"),
        ("code", "Visual Studio Code"),
        ("spotify", "Spotify"),
        ("explorer", "Explorador de archivos"),
        ("windowsterminal", "Terminal"),
        ("wt", "Terminal"),
        ("store", "Microsoft Store"),
        ("microsoftstore", "Microsoft Store"),
        ("wmplayer", "Reproductor multimedia"),
        ("taskmgr", "Administrador de tareas"),
        ("mspaint", "Paint"),
        ("snippingtool", "Herramienta Recortes"),
        ("cmd", "Símbolo del sistema"),
        ("powershell", "PowerShell"),
        ("clock", "Reloj"),
        ("camera", "Cámara"),
        ("word", "Word"),
        ("excel", "Excel"),
        ("powerpoint", "PowerPoint"),
        ("mail", "Correo"),
    ] {
        let index = match_installed_name(key, &installed)
            .unwrap_or_else(|| panic!("sin coincidencia para {key}"));
        assert_eq!(installed[index], expected, "clave {key}");
    }
    assert!(match_installed_name("app_que_no_existe_dux", &installed).is_none());

    // Notepad++ no debe ganar a Bloc de notas para la clave notepad, y sí para notepad++.
    assert!(
        installed_match_score("notepad", "Notepad++")
            > installed_match_score("notepad", "Bloc de notas")
    );
    assert_eq!(installed_match_score("notepad++", "Notepad++"), Some(0));

    // Con un nombre visible en otro idioma, el AUMID aporta tokens utiles.
    let candidates =
        installed_candidate_names("Rechner", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate == "windowscalculator")
    );
    assert!(match_installed_name("calculator", &candidates).is_some());
    let path_candidates = installed_candidate_names(
        "Cursor",
        r"C:\Users\x\AppData\Local\Programs\Cursor\Cursor.exe",
    );
    assert!(
        path_candidates
            .iter()
            .any(|candidate| candidate == "cursor")
    );
    assert_eq!(path_candidates.len(), 1);

    // Los enlaces web no aportan tokens de aplicación.
    assert_eq!(
        installed_candidate_names("Git FAQs", "https://gitforwindows.org/faq"),
        vec!["git faqs".to_string(), "gitfaqs".to_string()]
    );
}

#[test]
fn limpia_rutas_del_registro() {
    assert_eq!(
        clean_executable_path(r#""C:\Program Files\App\app.exe" --arg"#),
        r"C:\Program Files\App\app.exe"
    );
    assert_eq!(
        clean_executable_path(r"C:\Program Files\App\app.exe --arg"),
        r"C:\Program Files\App\app.exe"
    );
    assert_eq!(
        clean_executable_path("  C:\\App\\app.exe  "),
        r"C:\App\app.exe"
    );
}

#[test]
fn fallo_no_se_persiste_y_se_reintenta() {
    init_com();
    let dir = temp_dir("reintento");
    let mut icons = AppIcons::default();
    // Un fallo en memoria no se vuelve a intentar dentro de la ventana de reintento.
    let exe = std::env::current_exe().expect("ejecutable de pruebas");
    icons
        .paths
        .insert("propio".to_string(), exe.display().to_string());
    icons.png.insert(
        "propio".to_string(),
        CachedIcon {
            png: None,
            checked: Instant::now(),
        },
    );
    assert!(icons.icon("propio").is_none());

    // Pasada la ventana de reintento se vuelve a resolver.
    icons.png.insert(
        "propio".to_string(),
        CachedIcon {
            png: None,
            checked: Instant::now() - ICON_RETRY - Duration::from_secs(1),
        },
    );
    let png = icons.icon("propio").expect("icono tras reintento");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    // Un escaneo sin resultados no guarda fallos en el archivo de rutas.
    let missing_file = dir.join("screentime_icons.json");
    let mut empty = AppIcons::default();
    empty.scan(&missing_file, ["app_fantasma_dux_r19"]);
    assert!(!missing_file.exists());
    assert!(empty.icon("app_fantasma_dux_r19").is_none());
    assert!(!missing_file.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Diagnóstico de tiempos de los índices (no se ejecuta en las pruebas normales):
/// `cargo test -p dux-screentime diagnostico_tiempos -- --ignored --nocapture`.
#[test]
#[ignore]
fn diagnostico_tiempos_de_indices() {
    init_com();
    let start = Instant::now();
    let ok = ensure_apps_folder_index();
    let snapshot = apps_folder_snapshot();
    println!(
        "AppsFolder ok={ok} entradas={} en {:?}",
        snapshot.as_ref().map_or(0, |entries| entries.len()),
        start.elapsed()
    );
    for key in [
        "explorer",
        "notepad",
        "chrome",
        "spotify",
        "code",
        "calculator",
    ] {
        let start = Instant::now();
        let path = app_paths_path_for(key);
        println!("App Paths {key} -> {path:?} en {:?}", start.elapsed());
    }
    for key in ["code", "spotify", "chrome", "explorer"] {
        let start = Instant::now();
        let path = start_menu_path_for(key);
        println!("Menu Inicio {key} -> {path:?} en {:?}", start.elapsed());
    }
    let start = Instant::now();
    let path = program_index_path_for("cursor");
    println!(
        "Indice programas cursor -> {path:?} en {:?}",
        start.elapsed()
    );
    let start = Instant::now();
    let path = program_index_path_for("discord");
    println!(
        "Indice programas discord -> {path:?} en {:?}",
        start.elapsed()
    );

    // Comparativa antes/despues con una lista de apps de ejemplo (sin leer datos del usuario).
    let sample = [
        "explorer",
        "notepad",
        "chrome",
        "msedge",
        "code",
        "spotify",
        "calculator",
        "settings",
        "photos",
        "windowsterminal",
        "store",
        "taskmgr",
        "discord",
        "steam",
        "winrar",
        "vlc",
        "opera",
        "cursor",
        "obs64",
        "onedrive",
    ];
    let needed: BTreeSet<String> = sample.iter().map(|key| app_key(key)).collect();
    let running = running_process_paths(&needed);
    let mut old_keys = Vec::new();
    for key in sample {
        let normalized = app_key(key);
        if let Some(path) = running.get(&normalized)
            && dux_platform::icons::file_icon_png(Path::new(path), ICON_PIXELS).is_some()
        {
            old_keys.push(key);
        }
    }
    let dir = temp_dir("comparativa");
    let file = dir.join("screentime_icons.json");
    let apps: Vec<(String, u64)> = sample
        .iter()
        .enumerate()
        .map(|(index, key)| (key.to_string(), (sample.len() - index) as u64))
        .collect();
    let mut icons = AppIcons::default();
    icons.scan(&file, apps.iter().map(|(name, _)| name.as_str()));
    let new_keys: Vec<&str> = sample
        .iter()
        .copied()
        .filter(|key| icons.icon(key).is_some())
        .collect();
    let new_only: Vec<&str> = new_keys
        .iter()
        .copied()
        .filter(|key| !old_keys.contains(key))
        .collect();
    println!(
        "antes (solo procesos en ejecucion): {}/{} {old_keys:?}",
        old_keys.len(),
        sample.len()
    );
    println!(
        "despues (nuevas fuentes): {}/{} {new_keys:?}",
        new_keys.len(),
        sample.len()
    );
    println!(
        "resueltas solo con las fuentes nuevas: {}/{} {new_only:?}",
        new_only.len(),
        sample.len()
    );
    drop(icons);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escaneo_real_resuelve_iconos_instalados() {
    init_com();
    let dir = temp_dir("real");
    let file = dir.join("screentime_icons.json");
    let keys = [
        "explorer",
        "notepad",
        "chrome",
        "msedge",
        "code",
        "spotify",
        "calculator",
        "settings",
        "photos",
        "windowsterminal",
        "store",
        "taskmgr",
        "app_que_no_existe_dux_r19",
    ];
    let apps: Vec<(String, u64)> = keys
        .iter()
        .enumerate()
        .map(|(index, key)| (key.to_string(), (keys.len() - index) as u64))
        .collect();
    let mut icons = AppIcons::default();
    let scan_start = Instant::now();
    icons.scan(&file, apps.iter().map(|(name, _)| name.as_str()));
    println!("escaneo inicial en {:?}", scan_start.elapsed());
    let mut resolved = Vec::new();
    for key in keys {
        let started = Instant::now();
        if let Some(png) = icons.icon(key) {
            assert!(
                png.starts_with(b"\x89PNG\r\n\x1a\n"),
                "el icono de {key} debe ser un PNG valido"
            );
            println!(
                "icono {key}: {} bytes en {:?}",
                png.len(),
                started.elapsed()
            );
            resolved.push(key);
        }
    }
    println!("iconos resueltos en este equipo: {resolved:?}");
    if let Some(index) = apps_folder_snapshot() {
        assert!(!index.is_empty());
        for key in [
            "calculator",
            "settings",
            "photos",
            "notepad",
            "windowsterminal",
        ] {
            if let Some(position) = match_installed_app(key, &index) {
                println!("{key} -> {} (indice {position})", index[position].display);
            }
        }
        // En un Windows con Shell debe resolverse al menos algun icono de la lista.
        assert!(
            resolved.len() >= 3,
            "se esperaban iconos reales de apps comunes y solo se resolvio {resolved:?}"
        );
    }
    assert!(!resolved.contains(&"app_que_no_existe_dux_r19"));
    // El archivo de rutas solo contiene apps con ruta real, nunca la clave inexistente.
    if let Ok(Some(saved)) = storage::load::<BTreeMap<String, String>>(&file) {
        assert!(!saved.contains_key("app_que_no_existe_dux_r19"));
        for path in saved.values() {
            assert!(
                Path::new(path).is_file(),
                "ruta guardada inexistente: {path}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

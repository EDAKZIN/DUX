use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_file(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-config-{name}-{nanos}"));
    dir.join("config.toml")
}

#[test]
fn sin_archivo_devuelve_defaults() {
    let path = temp_file("sin-archivo");
    let config = load(&path).unwrap();
    assert_eq!(config, AppConfig::default());
    assert_eq!(config.general.language, "es");
    assert_eq!(config.general.clock_format, ClockFormat::H24);
    assert!(config.island.hide_in_fullscreen);
    assert!(config.island.show_date);
    assert!(config.island.expand_from_notch);
    assert!(config.screentime.enabled);
    assert_eq!(config.downloads.concurrency, 2);
}

#[test]
fn muesca_clicable_se_lee_guarda_y_por_defecto_es_activa() {
    let path = temp_file("muesca");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Sin la clave se usa el valor por defecto (activo).
    fs::write(&path, "[island]\nshow_date = true\n").unwrap();
    assert!(load(&path).unwrap().island.expand_from_notch);

    fs::write(&path, "[island]\nexpand_from_notch = false\n").unwrap();
    let disabled = load(&path).unwrap();
    assert!(!disabled.island.expand_from_notch);
    // El resto de la sección conserva sus valores por defecto.
    assert!(disabled.island.show_clock);
    assert!(disabled.island.hide_in_fullscreen);

    fs::write(&path, "[island]\nexpand_from_notch = true\n").unwrap();
    assert!(load(&path).unwrap().island.expand_from_notch);

    let mut store = ConfigStore::open(&path);
    store.set(disabled.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("island.expand_from_notch"));
    assert!(text.contains("[island]"));
    assert!(text.contains("expand_from_notch = false"));
    assert_eq!(load(&path).unwrap(), disabled);
}

#[test]
fn screentime_se_lee_y_guarda_en_toml() {
    let path = temp_file("screentime");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Sin la sección se usa el valor por defecto (activo).
    fs::write(&path, "[general]\nlanguage = \"es\"\n").unwrap();
    assert!(load(&path).unwrap().screentime.enabled);

    fs::write(&path, "[screentime]\nenabled = false\n").unwrap();
    let disabled = load(&path).unwrap();
    assert!(!disabled.screentime.enabled);

    let mut store = ConfigStore::open(&path);
    store.set(disabled.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("[screentime]\nenabled = false"));
    assert_eq!(load(&path).unwrap(), disabled);
}

#[test]
fn screentime_hidden_apps_por_defecto_vacio_y_toml_antiguo() {
    assert!(AppConfig::default().screentime.hidden_apps.is_empty());
    let path = temp_file("hidden-default");
    assert!(load(&path).unwrap().screentime.hidden_apps.is_empty());

    // Un config.toml anterior (sin hidden_apps) carga con la lista vacía.
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[screentime]\nenabled = false\n").unwrap();
    let old = load(&path).unwrap();
    assert!(!old.screentime.enabled);
    assert!(old.screentime.hidden_apps.is_empty());
}

#[test]
fn screentime_hidden_apps_se_normalizan_y_guardan() {
    assert_eq!(
        normalize_app_key(" C:\\Program Files\\Spotify.EXE "),
        "spotify"
    );
    assert_eq!(normalize_app_key("Discord.exe"), "discord");
    assert_eq!(normalize_app_key("  "), "");
    assert_eq!(
        normalize_hidden_apps(vec![
            "Spotify.EXE".to_string(),
            "C:\\Apps\\Discord.exe".to_string(),
            "spotify".to_string(),
            "".to_string(),
            "  ".to_string(),
            "Code".to_string(),
        ]),
        vec!["code", "discord", "spotify"]
    );

    let path = temp_file("hidden-toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[screentime]\nenabled = true\nhidden_apps = [\"Spotify.EXE\", \"C:\\\\Apps\\\\Discord.exe\", \"spotify\", \"\", \"  \", \"Code\"]\n",
    )
    .unwrap();
    let loaded = load(&path).unwrap();
    assert_eq!(
        loaded.screentime.hidden_apps,
        vec!["code", "discord", "spotify"]
    );

    let mut store = ConfigStore::open(&path);
    store.set(loaded.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("[screentime]"));
    assert!(text.contains("hidden_apps = [\"code\", \"discord\", \"spotify\"]"));
    assert_eq!(load(&path).unwrap(), loaded);

    // Con la lista vacía la clave se omite del TOML y se relee vacía.
    let mut empty = loaded.clone();
    empty.screentime.hidden_apps.clear();
    store.set(empty.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("hidden_apps ="));
    assert_eq!(load(&path).unwrap(), empty);
}

#[test]
fn carga_toml_parcial_con_defaults() {
    let path = temp_file("parcial");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[general]\nlanguage = \"en\"\n[downloads]\nconcurrency = 4\n",
    )
    .unwrap();
    let config = load(&path).unwrap();
    assert_eq!(config.general.language, "en");
    assert!(config.general.show_tray_icon);
    assert_eq!(config.general.clock_format, ClockFormat::H24);
    assert_eq!(config.downloads.concurrency, 4);
    assert_eq!(config.performance.refresh_ms, 1000);
    assert!(config.island.hide_in_fullscreen);
}

#[test]
fn nuevas_opciones_de_isla_y_reloj() {
    let path = temp_file("opciones");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // La clave antigua shrink_on_maximized se ignora sin fallar.
    fs::write(
        &path,
        "[general]\nclock_format = \"12h\"\n[island]\nhide_in_fullscreen = false\nshow_date = false\nshrink_on_maximized = false\n",
    )
    .unwrap();
    let config = load(&path).unwrap();
    assert_eq!(config.general.clock_format, ClockFormat::H12);
    assert!(!config.island.hide_in_fullscreen);
    assert!(!config.island.show_date);

    fs::write(&path, "[general]\nclock_format = \"36h\"\n").unwrap();
    assert!(matches!(load(&path), Err(ConfigError::Parse(_))));
}

#[test]
fn rechaza_valores_fuera_de_rango() {
    let mut config = AppConfig::default();
    config.general.language = "fr".into();
    assert!(matches!(validate(&config), Err(ConfigError::Invalid(_))));

    let mut config = AppConfig::default();
    config.downloads.concurrency = 0;
    assert!(matches!(validate(&config), Err(ConfigError::Invalid(_))));

    let mut config = AppConfig::default();
    config.performance.refresh_ms = 10;
    assert!(matches!(validate(&config), Err(ConfigError::Invalid(_))));
}

#[test]
fn store_conserva_ultima_config_valida() {
    let path = temp_file("reload");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[general]\nlanguage = \"en\"\n").unwrap();
    let mut store = ConfigStore::open(&path);
    assert_eq!(store.current().general.language, "en");

    fs::write(&path, "[general]\nlanguage = \"fr\"\n").unwrap();
    assert!(store.reload().is_err());
    assert_eq!(store.current().general.language, "en");
    assert!(store.last_error().is_some());
}

#[test]
fn extras_por_defecto_y_toml_antiguo() {
    let defaults = AppConfig::default();
    assert!(defaults.extras.weather_enabled);
    assert!(defaults.extras.weather_city.is_empty());
    assert!(defaults.extras.stopwatch_enabled);
    assert!(defaults.extras.shortcuts_enabled);
    assert!(defaults.extras.reminders_enabled);
    assert!(defaults.extras.shutdown_enabled);
    let path = temp_file("extras-old");
    assert_eq!(load(&path).unwrap().extras, defaults.extras);
    // Un config.toml anterior (sin [extras]) carga con todos los widgets activos.
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[general]\nlanguage = \"es\"\n").unwrap();
    let old = load(&path).unwrap();
    assert!(old.extras.weather_enabled);
    assert!(old.extras.weather_city.is_empty());
    assert!(old.extras.stopwatch_enabled);
    assert!(old.extras.shortcuts_enabled);
    assert!(old.extras.reminders_enabled);
    assert!(old.extras.shutdown_enabled);

    // Un [extras] parcial (solo clima) mantiene activos los widgets ausentes.
    fs::write(&path, "[extras]\nweather_enabled = false\n").unwrap();
    let partial = load(&path).unwrap();
    assert!(!partial.extras.weather_enabled);
    assert!(partial.extras.stopwatch_enabled);
    assert!(partial.extras.shortcuts_enabled);
    assert!(partial.extras.reminders_enabled);
    assert!(partial.extras.shutdown_enabled);

    // Una configuración anterior con `network_enabled` se carga sin romper y se ignora.
    fs::write(
        &path,
        "[extras]\nweather_enabled = true\nnetwork_enabled = false\n",
    )
    .unwrap();
    let legacy = load(&path).unwrap();
    assert!(legacy.extras.weather_enabled);
    assert!(legacy.extras.stopwatch_enabled);
}

#[test]
fn extras_se_lee_normaliza_y_guarda() {
    let path = temp_file("extras");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[extras]\nweather_enabled = false\nweather_city = \"  Piura  \"\nnetwork_enabled = false\nstopwatch_enabled = false\nshortcuts_enabled = false\nreminders_enabled = false\nshutdown_enabled = false\n",
    )
    .unwrap();
    let loaded = load(&path).unwrap();
    assert!(!loaded.extras.weather_enabled);
    assert_eq!(loaded.extras.weather_city, "Piura");
    assert!(!loaded.extras.stopwatch_enabled);
    assert!(!loaded.extras.shortcuts_enabled);
    assert!(!loaded.extras.reminders_enabled);
    assert!(!loaded.extras.shutdown_enabled);

    let mut store = ConfigStore::open(&path);
    store.set(loaded.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("extras.weather_enabled"));
    assert!(text.contains("[extras]"));
    assert!(text.contains("weather_enabled = false"));
    assert!(text.contains("weather_city = \"Piura\""));
    assert!(text.contains("shutdown_enabled = false"));
    // La tarjeta de red se eliminó: no se vuelve a escribir en config.toml.
    assert!(!text.contains("network_enabled"));
    assert_eq!(load(&path).unwrap(), loaded);

    // Al guardar, la ciudad se recorta.
    let mut dirty = loaded.clone();
    dirty.extras.weather_city = "  Lima ".into();
    store.set(dirty).unwrap();
    assert_eq!(load(&path).unwrap().extras.weather_city, "Lima");
}

#[test]
fn set_guarda_y_se_puede_releer() {
    let path = temp_file("set");
    let mut store = ConfigStore::open(&path);
    let mut config = store.current().clone();
    config.general.language = "en".into();
    config.general.clock_format = ClockFormat::H12;
    config.island.show_clock = false;
    store.set(config.clone()).unwrap();
    let reopened = ConfigStore::open(&path);
    assert_eq!(reopened.current(), &config);
}

#[test]
fn pestanas_desactivadas_se_normalizan_y_persisten() {
    // Por defecto todas activas y no se escribe la lista vacia.
    let default = AppConfig::default();
    assert!(default.tabs.disabled.is_empty());
    // Claves desconocidas, Inicio, mayusculas, espacios y duplicados se descartan.
    assert_eq!(
        normalize_disabled_tabs(vec![
            " Performance ".into(),
            "home".into(),
            "inventada".into(),
            "performance".into(),
            "MUSIC".into(),
        ]),
        vec!["music".to_string(), "performance".to_string()]
    );
    let path = temp_file("tabs");
    let mut store = ConfigStore::open(&path);
    let mut config = store.current().clone();
    config.tabs.disabled = vec!["extras".into(), "ports".into()];
    store.set(config).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("disabled = ["));
    let loaded = load(&path).unwrap();
    assert_eq!(
        loaded.tabs.disabled,
        vec!["ports".to_string(), "extras".to_string()]
    );
    // Un TOML antiguo sin [tabs] carga con todas activas.
    let old = temp_file("tabs-old");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "[general]\nlanguage = \"es\"\n").unwrap();
    assert!(load(&old).unwrap().tabs.disabled.is_empty());
}

#[test]
fn atajos_por_defecto_desactivados_y_toml_antiguo() {
    let defaults = AppConfig::default();
    assert!(!defaults.hotkeys.global_open);
    assert!(!defaults.hotkeys.arrow_tabs);
    assert_eq!(defaults.hotkeys, HotkeysConfig::default());

    // Un config.toml anterior (sin [hotkeys]) carga con ambos atajos desactivados.
    let path = temp_file("hotkeys-old");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[general]\nlanguage = \"es\"\n").unwrap();
    let old = load(&path).unwrap();
    assert_eq!(old.hotkeys, HotkeysConfig::default());
    assert!(!old.hotkeys.global_open);
    assert!(!old.hotkeys.arrow_tabs);

    // Un [hotkeys] parcial conserva el otro atajo desactivado.
    fs::write(&path, "[hotkeys]\nglobal_open = true\n").unwrap();
    let partial = load(&path).unwrap();
    assert!(partial.hotkeys.global_open);
    assert!(!partial.hotkeys.arrow_tabs);
}

#[test]
fn atajo_global_se_guarda_y_relee() {
    let path = temp_file("hotkeys-roundtrip");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut store = ConfigStore::open(&path);
    let mut config = store.current().clone();
    config.hotkeys.global_open = true;
    store.set(config.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("hotkeys.global_open"));
    assert!(text.contains("hotkeys.arrow_tabs"));
    assert!(text.contains("[hotkeys]"));
    assert!(text.contains("global_open = true"));
    assert!(text.contains("arrow_tabs = false"));
    let loaded = load(&path).unwrap();
    assert_eq!(loaded, config);
    assert!(loaded.hotkeys.global_open);
    assert!(!loaded.hotkeys.arrow_tabs);
}

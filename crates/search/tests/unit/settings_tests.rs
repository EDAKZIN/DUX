use super::*;
use std::sync::{Mutex, OnceLock};

fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let guard = LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _ = dux_core::i18n::set_language("es");
    guard
}

fn provider() -> SettingsProvider {
    SettingsProvider::new(vec![
        SettingEntry::new("idioma", "general.language", "open:general"),
        SettingEntry::new("hora", "general.clock_format", "open:general"),
        SettingEntry::new("tema", "general.theme", "open:appearance"),
        SettingEntry::new("ocultar", "island.hide_in_fullscreen", "open:island"),
    ])
}

#[test]
fn busca_por_texto_traducido_sin_tildes() {
    let _guard = lock();
    // Claves reales de los catálogos actuales.
    let provider = SettingsProvider::new(vec![
        SettingEntry::new("hora", "menu.clock_12h", "toggle:clock"),
        SettingEntry::new("reducir", "menu.shrink_on_maximized", "toggle:shrink"),
        SettingEntry::new("ocultar", "menu.hide_in_fullscreen", "toggle:hide"),
    ]);
    let results = provider.query("formato", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].kind, SearchKind::Setting);
    assert_eq!(results[0].launch, "setting:hora");
    assert_eq!(results[0].id, "setting:hora");
    assert!(!results[0].title.is_empty());

    let results = provider.query("PANTALLA COMPLETA", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].launch, "setting:ocultar");
}

#[test]
fn datos_falsos_puntuan_empieza_por_y_limitan() {
    let _guard = lock();
    let provider = provider();
    // Claves inexistentes: `t` devuelve la propia clave, sirven para probar el ranking.
    let results = provider.query("general", 10);
    assert_eq!(results.len(), 3);
    // `limit` trunca y el orden es por puntuación descendente.
    let top = provider.query("general", 2);
    assert_eq!(top.len(), 2);
    assert!(top[0].score >= top[1].score);
    assert!(provider.query("inexistente", 5).is_empty());
    assert!(provider.query("   ", 5).is_empty());
    assert!(provider.query("general", 0).is_empty());
}

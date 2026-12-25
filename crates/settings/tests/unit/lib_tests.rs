use super::*;

fn bool_field(config: &AppConfig, hit: &str) -> bool {
    match hit {
        TOGGLE_START_WITH_WINDOWS => config.general.start_with_windows,
        TOGGLE_TRAY_ICON => config.general.show_tray_icon,
        TOGGLE_SHOW_CLOCK => config.island.show_clock,
        TOGGLE_SHOW_DATE => config.island.show_date,
        TOGGLE_HIDE_FULLSCREEN => config.island.hide_in_fullscreen,
        TOGGLE_EXPAND_FROM_NOTCH => config.island.expand_from_notch,
        TOGGLE_SCREENTIME => config.screentime.enabled,
        otro => panic!("toggle inesperado: {otro}"),
    }
}

#[test]
fn navegacion_cambia_seccion_y_no_devuelve_config() {
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.section(), Section::General);
    assert_eq!(view.click(NAV_ISLAND), None);
    assert_eq!(view.section(), Section::Island);
    assert_eq!(view.click(NAV_ISLAND), None);
    assert_eq!(view.section(), Section::Island);
    assert_eq!(view.click(NAV_SCREENTIME), None);
    assert_eq!(view.section(), Section::ScreenTime);
    assert_eq!(view.click(NAV_ABOUT), None);
    assert_eq!(view.section(), Section::About);
    assert_eq!(view.click(NAV_GENERAL), None);
    assert_eq!(view.section(), Section::General);
}

#[test]
fn click_desconocido_no_hace_nada() {
    let mut view = SettingsView::new(&AppConfig::default());
    let before = view.clone();
    assert_eq!(view.click("no.existe"), None);
    assert_eq!(view.click(""), None);
    assert_eq!(view.section(), before.section());
    assert_eq!(view.config, before.config);
}

#[test]
fn idioma_devuelve_config_solo_si_cambia() {
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.config.general.language, "es");
    assert_eq!(view.click(LANG_ES), None);
    let next = view.click(LANG_EN).expect("debe cambiar a inglés");
    assert_eq!(next.general.language, "en");
    assert_eq!(view.click(LANG_EN), None);
    let back = view.click(LANG_ES).expect("debe volver a español");
    assert_eq!(back.general.language, "es");
    assert_eq!(back, AppConfig::default());
}

#[test]
fn formato_hora_devuelve_config_solo_si_cambia() {
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(CLOCK_24H), None);
    let next = view.click(CLOCK_12H).expect("debe cambiar a 12h");
    assert_eq!(next.general.clock_format, ClockFormat::H12);
    assert_eq!(view.click(CLOCK_12H), None);
    let back = view.click(CLOCK_24H).expect("debe volver a 24h");
    assert_eq!(back.general.clock_format, ClockFormat::H24);
}

#[test]
fn cada_toggle_alterna_su_opcion() {
    let hits = [
        TOGGLE_START_WITH_WINDOWS,
        TOGGLE_TRAY_ICON,
        TOGGLE_SHOW_CLOCK,
        TOGGLE_SHOW_DATE,
        TOGGLE_HIDE_FULLSCREEN,
        TOGGLE_EXPAND_FROM_NOTCH,
        TOGGLE_SCREENTIME,
    ];
    for hit in hits {
        let default = AppConfig::default();
        let mut view = SettingsView::new(&default);
        let before = bool_field(&default, hit);
        let changed = view.click(hit).expect("el toggle debe devolver config");
        assert_eq!(bool_field(&changed, hit), !before, "toggle {hit}");
        // Solo cambia el campo pulsado.
        for other in hits {
            if other != hit {
                assert_eq!(
                    bool_field(&changed, other),
                    bool_field(&default, other),
                    "el toggle {hit} no debe afectar a {other}"
                );
            }
        }
        let restored = view
            .click(hit)
            .expect("el segundo clic debe devolver config");
        assert_eq!(bool_field(&restored, hit), before);
        assert_eq!(restored, default, "toggle {hit}");
    }
}

#[test]
fn screentime_se_desactiva_y_vuelve_a_activar() {
    let mut view = SettingsView::new(&AppConfig::default());
    assert!(view.config.screentime.enabled);
    let off = view.click(TOGGLE_SCREENTIME).expect("debe desactivarse");
    assert!(!off.screentime.enabled);
    assert_eq!(view.click(TOGGLE_SCREENTIME).unwrap(), AppConfig::default());
    assert!(view.config.screentime.enabled);
}

#[test]
fn set_config_y_seccion_se_conservan() {
    let mut view = SettingsView::new(&AppConfig::default());
    view.click(NAV_ISLAND);
    let mut config = AppConfig::default();
    config.general.language = "en".into();
    config.island.show_clock = false;
    view.set_config(&config);
    assert_eq!(view.section(), Section::Island);
    assert_eq!(view.config, config);
    // Al pulsar el valor ya activo no hay cambio.
    assert_eq!(view.click(LANG_EN), None);
    let mut expected = config.clone();
    expected.island.show_clock = true;
    assert_eq!(view.click(TOGGLE_SHOW_CLOCK).unwrap(), expected);
}

#[test]
fn hover_guarda_y_limpia_la_region() {
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.hover(), None);
    view.set_hover(Some(NAV_ABOUT));
    assert_eq!(view.hover(), Some(NAV_ABOUT));
    assert!(view.hovered(&[NAV_ABOUT]));
    assert!(!view.hovered(&[NAV_GENERAL]));
    view.set_hover(None);
    assert_eq!(view.hover(), None);
    assert!(!view.hovered(&[NAV_ABOUT]));
}

#[test]
fn avisos_largos_se_parten_en_dos_lineas() {
    let measure = |text: &str| text.chars().count() as f32 * 5.0;
    assert_eq!(wrap_lines(&measure, "uno dos", 50.0, 2), vec!["uno dos"]);
    assert_eq!(
        wrap_lines(&measure, "uno dos tres", 50.0, 2),
        vec!["uno dos", "tres"]
    );
    let wrapped = wrap_lines(&measure, "uno dos tres cuatro cinco", 50.0, 2);
    assert_eq!(wrapped.len(), 2);
    assert!(wrapped[1].ends_with('…'));
    assert!(wrap_lines(&measure, "", 50.0, 2).is_empty());
}

#[test]
fn tamano_inicial_es_el_esperado() {
    assert_eq!(SIZE, (820.0, 560.0));
}

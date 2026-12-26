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

fn view_with_apps() -> SettingsView {
    let mut view = SettingsView::new(&AppConfig::default());
    view.set_app_totals(vec![
        ("chrome".into(), 8100),
        ("spotify".into(), 2700),
        ("code".into(), 1800),
    ]);
    view
}

#[test]
fn nombre_y_duracion_amigables() {
    assert_eq!(display_app_name("spotify"), "Spotify");
    assert_eq!(display_app_name("media_player"), "Media Player");
    assert_eq!(
        display_app_name("C:\\Apps\\Google-Chrome.EXE"),
        "Google Chrome"
    );
    assert_eq!(display_app_name("visual studio code"), "Visual Studio Code");
    assert!(!display_app_name("   ").is_empty());
    assert_eq!(format_duration_in(0, false), "0 min");
    assert_eq!(format_duration_in(30, false), "30 s");
    assert_eq!(format_duration_in(45 * 60, false), "45 min");
    assert_eq!(format_duration_in(2 * 3600, false), "2 h");
    assert_eq!(format_duration_in(2 * 3600 + 15 * 60, false), "2 h 15 min");
    assert_eq!(format_duration_in(0, true), "0m");
    assert_eq!(format_duration_in(30, true), "30s");
    assert_eq!(format_duration_in(45 * 60, true), "45m");
    assert_eq!(format_duration_in(2 * 3600 + 15 * 60, true), "2h 15m");
}

#[test]
fn ocultar_app_la_pasa_a_ocultas_y_devuelve_config() {
    let mut view = view_with_apps();
    assert_eq!(view.activity_rows().len(), 3);
    assert_eq!(
        view.click_region(SCREENTIME_HIDE, 1),
        Some({
            let mut expected = AppConfig::default();
            expected.screentime.hidden_apps = vec!["spotify".into()];
            expected
        })
    );
    assert_eq!(view.config.screentime.hidden_apps, vec!["spotify"]);
    let keys: Vec<String> = view.activity_rows().into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, vec!["chrome", "code"]);
    // Un índice fuera de rango o un clic normal no hacen nada.
    assert_eq!(view.click_region(SCREENTIME_HIDE, 99), None);
    assert_eq!(view.click_region(SCREENTIME_SHOW, 9), None);
    assert_eq!(
        view.click(SCREENTIME_HIDE),
        Some({
            let mut expected = AppConfig::default();
            expected.screentime.hidden_apps = vec!["chrome".into(), "spotify".into()];
            expected
        })
    );
    assert_eq!(
        view.config.screentime.hidden_apps,
        vec!["chrome", "spotify"]
    );
    assert_eq!(
        view.activity_rows()
            .into_iter()
            .map(|(k, _)| k)
            .collect::<Vec<_>>(),
        vec!["code"]
    );
}

#[test]
fn mostrar_app_la_quita_de_ocultas() {
    let mut view = view_with_apps();
    view.click_region(SCREENTIME_HIDE, 1).unwrap();
    assert_eq!(view.config.screentime.hidden_apps, vec!["spotify"]);
    assert_eq!(
        view.click_region(SCREENTIME_SHOW, 0),
        Some({
            let mut expected = AppConfig::default();
            expected.screentime.hidden_apps = Vec::new();
            expected
        })
    );
    assert!(view.config.screentime.hidden_apps.is_empty());
    assert_eq!(view.activity_rows().len(), 3);
    assert_eq!(view.click_region(SCREENTIME_SHOW, 0), None);
}

#[test]
fn config_con_apps_ocultas_filtra_actividad_y_lista_las_ocultas() {
    let mut config = AppConfig::default();
    config.screentime.hidden_apps = vec!["chrome".into(), "legacy".into()];
    let mut view = SettingsView::new(&config);
    view.set_app_totals(vec![("chrome".into(), 8100), ("spotify".into(), 2700)]);
    // La app oculta no aparece en actividad; las demás se mantienen en su orden.
    assert_eq!(
        view.activity_rows()
            .into_iter()
            .map(|(k, _)| k)
            .collect::<Vec<_>>(),
        vec!["spotify"]
    );
    // Mostrar una oculta sin historial la quita igualmente de la lista.
    let next = view
        .click_region(SCREENTIME_SHOW, 1)
        .expect("mostrar legacy");
    assert_eq!(next.screentime.hidden_apps, vec!["chrome"]);
    // Ocultar la restante la añade ordenada.
    let next = view.click(SCREENTIME_HIDE).expect("ocultar spotify");
    assert_eq!(next.screentime.hidden_apps, vec!["chrome", "spotify"]);
    assert!(view.activity_rows().is_empty());
}

#[test]
fn rueda_desplaza_la_lista_bajo_el_raton_y_limita_al_maximo() {
    let totals: Vec<(String, u64)> = (0..10)
        .map(|index| (format!("app{index}"), 1000 - index as u64))
        .collect();
    let mut view = SettingsView::new(&AppConfig::default());
    view.set_app_totals(totals);
    view.click(NAV_SCREENTIME);
    // Arriba del todo, rodar hacia arriba no cambia nada.
    assert!(!view.wheel(120));
    assert_eq!(view.scroll_activity, 0.0);
    assert!(view.wheel(-120));
    let after_one = view.scroll_activity;
    assert!(after_one > 0.0);
    // Muchas muescas hacia abajo se limitan al máximo útil.
    assert!(view.wheel(-120 * 100));
    assert_eq!(view.scroll_activity, list_max_scroll(10));
    assert!(!view.wheel(-120));
    // Rodear hacia arriba vuelve a 0.
    assert!(view.wheel(120 * 100));
    assert_eq!(view.scroll_activity, 0.0);

    // Con apps ocultas, la rueda sobre esa lista mueve solo su scroll.
    let mut config = AppConfig::default();
    config.screentime.hidden_apps = (0..10).map(|index| format!("hidden{index}")).collect();
    let mut view = SettingsView::new(&config);
    view.set_app_totals(vec![("app".into(), 10)]);
    view.click(NAV_SCREENTIME);
    view.set_hover(Some(SCREENTIME_HIDDEN_ROW));
    assert!(view.wheel(-120));
    assert!(view.scroll_hidden > 0.0);
    assert_eq!(view.scroll_activity, 0.0);
    // El hover en el botón Mostrar también apunta a la lista de ocultas.
    view.set_hover(None);
    let before = view.scroll_hidden;
    view.set_hover_region(Some((SCREENTIME_SHOW, 0)));
    assert!(view.wheel(-120));
    assert!(view.scroll_hidden >= before);
    // Fuera de la sección Tiempo de pantalla la rueda no hace nada.
    view.click(NAV_GENERAL);
    assert!(!view.wheel(-120));
}

#[test]
fn hover_con_extra_distingue_filas() {
    let mut view = view_with_apps();
    assert!(view.set_hover_region(Some((SCREENTIME_HIDE, 1))));
    assert!(!view.set_hover_region(Some((SCREENTIME_HIDE, 1))));
    assert!(view.set_hover_region(Some((SCREENTIME_HIDE, 2))));
    assert_eq!(view.hover(), Some(SCREENTIME_HIDE));
    assert_eq!(view.hover_extra(), 2);
    assert!(view.hover_is(SCREENTIME_HIDE, 2));
    assert!(!view.hover_is(SCREENTIME_HIDE, 1));
    // Limpiar el hover también limpia el extra.
    view.set_hover(None);
    assert_eq!(view.hover_extra(), 0);
    // set_hover(Some(..)) reinicia el extra a 0.
    view.set_hover_region(Some((SCREENTIME_SHOW, 5)));
    view.set_hover(Some(SCREENTIME_SHOW));
    assert_eq!(view.hover_extra(), 0);
}

#[test]
fn set_app_totals_filtra_vacios_y_ceros_y_ajusta_scroll() {
    let totals: Vec<(String, u64)> = (0..10)
        .map(|index| (format!("app{index}"), 100 + index as u64))
        .collect();
    let mut view = SettingsView::new(&AppConfig::default());
    view.click(NAV_SCREENTIME);
    view.set_app_totals(totals);
    assert!(view.wheel(-120 * 100));
    assert!(view.scroll_activity > 0.0);
    // Al quedar solo dos apps el scroll se recorta a 0 (no cabe desbordamiento).
    view.set_app_totals(vec![
        ("uno".into(), 100),
        ("cero".into(), 0),
        ("   ".into(), 50),
        ("dos".into(), 40),
    ]);
    assert_eq!(view.app_totals.len(), 2);
    assert_eq!(view.app_totals().len(), 2);
    assert_eq!(view.scroll_activity, 0.0);
}

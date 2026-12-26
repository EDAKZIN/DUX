use super::*;

/// Icono real pequeño del propio DUX para las pruebas de render.
const TEST_ICON_PNG: &[u8] = include_bytes!("../../../../resources/dux-32.png");

fn bool_field(config: &AppConfig, hit: &str) -> bool {
    match hit {
        TOGGLE_START_WITH_WINDOWS => config.general.start_with_windows,
        TOGGLE_TRAY_ICON => config.general.show_tray_icon,
        TOGGLE_SHOW_CLOCK => config.island.show_clock,
        TOGGLE_SHOW_DATE => config.island.show_date,
        TOGGLE_HIDE_FULLSCREEN => config.island.hide_in_fullscreen,
        TOGGLE_EXPAND_FROM_NOTCH => config.island.expand_from_notch,
        TOGGLE_GLOBAL_HOTKEY => config.hotkeys.global_open,
        TOGGLE_ARROW_TABS => config.hotkeys.arrow_tabs,
        TOGGLE_SCREENTIME => config.screentime.enabled,
        TOGGLE_WEATHER => config.extras.weather_enabled,
        TOGGLE_STOPWATCH => config.extras.stopwatch_enabled,
        TOGGLE_SHORTCUTS => config.extras.shortcuts_enabled,
        TOGGLE_REMINDERS => config.extras.reminders_enabled,
        TOGGLE_SHUTDOWN => config.extras.shutdown_enabled,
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
    assert_eq!(view.click(NAV_HOTKEYS), None);
    assert_eq!(view.section(), Section::Hotkeys);
    assert_eq!(view.click(NAV_TABS), None);
    assert_eq!(view.section(), Section::Tabs);
    assert_eq!(view.click(NAV_EXTRAS), None);
    assert_eq!(view.section(), Section::Extras);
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
        TOGGLE_GLOBAL_HOTKEY,
        TOGGLE_ARROW_TABS,
        TOGGLE_SCREENTIME,
        TOGGLE_WEATHER,
        TOGGLE_STOPWATCH,
        TOGGLE_SHORTCUTS,
        TOGGLE_REMINDERS,
        TOGGLE_SHUTDOWN,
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
fn seccion_atajos_navega_alterna_y_dibuja() {
    assert_eq!(NAV_HOTKEYS, "nav.hotkeys");
    assert_eq!(TOGGLE_GLOBAL_HOTKEY, "hotkeys.global_open");
    assert_eq!(TOGGLE_ARROW_TABS, "hotkeys.arrow_tabs");
    let mut view = SettingsView::new(&AppConfig::default());
    // Ambos atajos empiezan desactivados.
    assert!(!view.config.hotkeys.global_open);
    assert!(!view.config.hotkeys.arrow_tabs);
    assert_eq!(view.click(NAV_HOTKEYS), None);
    assert_eq!(view.section(), Section::Hotkeys);
    // Cada interruptor alterna solo su opcion y devuelve la config nueva.
    let next = view
        .click(TOGGLE_GLOBAL_HOTKEY)
        .expect("debe activar el atajo global");
    assert!(next.hotkeys.global_open);
    assert!(!next.hotkeys.arrow_tabs);
    let next = view
        .click(TOGGLE_ARROW_TABS)
        .expect("debe activar las flechas");
    assert!(next.hotkeys.global_open);
    assert!(next.hotkeys.arrow_tabs);
    let next = view
        .click(TOGGLE_GLOBAL_HOTKEY)
        .expect("debe desactivar el atajo global");
    assert!(!next.hotkeys.global_open);
    assert!(next.hotkeys.arrow_tabs);
    let next = view
        .click(TOGGLE_ARROW_TABS)
        .expect("debe desactivar las flechas");
    assert_eq!(next, AppConfig::default());

    // Textos de respaldo en español (las claves aún no están en los locales).
    assert_eq!(settings_text("settings.hotkeys"), "Atajos");
    assert_eq!(settings_text("nav.hotkeys"), "Atajos");
    assert_eq!(settings_text("settings.group.hotkeys"), "Teclado");
    assert_eq!(
        settings_hotkeys_fallback("settings.hotkeys.global_open"),
        "Atajo global para abrir DUX"
    );
    assert_eq!(
        settings_hotkeys_fallback("settings.hotkeys.arrow_tabs"),
        "Cambiar de apartado con ← →"
    );
    assert!("← →".contains('←'));
    assert!(settings_text("settings.hotkeys.hint").contains("desactivadas por defecto"));

    // Dibujo con y sin hover en ambos temas y en tamaños reducidos: sin pánico.
    view.set_hover(Some(TOGGLE_ARROW_TABS));
    for theme in [Theme::dark(), Theme::light()] {
        render_settings(&view, &theme);
    }
    for size in [(420.0, 360.0), (320.0, 300.0)] {
        render_settings_size(&view, &Theme::dark(), size);
    }
}

/// Captura manual de Ajustes → Atajos: `cargo test -p dux-settings snapshot_ajustes_atajos -- --ignored`.
#[test]
#[ignore]
fn snapshot_ajustes_atajos() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut view = SettingsView::new(&AppConfig::default());
    let _ = view.click(NAV_HOTKEYS);
    view.set_hover(Some(TOGGLE_GLOBAL_HOTKEY));
    let out_dir =
        std::path::Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-hotkeys-r17");
    std::fs::create_dir_all(out_dir).expect("carpeta de capturas");
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).expect("bitmap");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, &theme, SIZE))
            })
            .expect("dibujo");
        target
            .save_png(&out_dir.join(format!("ajustes-atajos-{name}.png")))
            .expect("guardar png");
    }
}

#[test]
fn seccion_varios_dibuja_sus_interruptores() {
    assert_eq!(TOGGLE_WEATHER, "extras.weather");
    assert_eq!(NAV_EXTRAS, "nav.extras");
    // Ajustes → Varios queda con 5 interruptores (sin la tarjeta de red).
    assert_eq!(EXTRAS_TOGGLES.len(), 5);
    assert_eq!(
        EXTRAS_TOGGLES,
        [
            TOGGLE_WEATHER,
            TOGGLE_STOPWATCH,
            TOGGLE_SHORTCUTS,
            TOGGLE_REMINDERS,
            TOGGLE_SHUTDOWN,
        ]
    );
    assert!(!EXTRAS_TOGGLES.contains(&"extras.network"));
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(NAV_EXTRAS), None);
    assert_eq!(view.section(), Section::Extras);
    // El antiguo interruptor de red ya no existe.
    assert_eq!(view.click("extras.network"), None);
    // Todos los interruptores de Varios están activos por defecto y se alternan.
    for hit in EXTRAS_TOGGLES {
        let mut view = SettingsView::new(&AppConfig::default());
        view.click(NAV_EXTRAS);
        let off = view.click(hit).expect("debe desactivarse");
        assert!(!bool_field(&off, hit), "{hit}");
        assert!(off.extras.weather_city.is_empty());
        assert_eq!(view.click(hit).unwrap(), AppConfig::default(), "{hit}");
    }
    view.set_hover(Some(TOGGLE_WEATHER));
    for theme in [Theme::dark(), Theme::light()] {
        render_settings(&view, &theme);
    }
    for size in [(420.0, 360.0), (320.0, 300.0)] {
        render_settings_size(&view, &Theme::dark(), size);
    }
}

#[test]
fn respaldos_de_varios_usan_etiquetas_claras_sin_hints_ni_red() {
    assert_eq!(
        settings_extras_fallback("settings.extras.weather"),
        "Mostrar el clima"
    );
    assert_eq!(
        settings_extras_fallback("settings.extras.stopwatch"),
        "Mostrar el cronómetro"
    );
    assert_eq!(
        settings_extras_fallback("settings.extras.shortcuts"),
        "Mostrar los accesos directos"
    );
    assert_eq!(
        settings_extras_fallback("settings.extras.reminders"),
        "Mostrar los recordatorios"
    );
    assert_eq!(
        settings_extras_fallback("settings.extras.shutdown"),
        "Mostrar el temporizador de apagado"
    );
    // Los avisos redundantes y la tarjeta de red ya no tienen respaldo.
    for key in [
        "settings.extras.weather.hint",
        "settings.extras.stopwatch.hint",
        "settings.extras.shortcuts.hint",
        "settings.extras.reminders.hint",
        "settings.extras.shutdown.hint",
        "settings.extras.network",
        "settings.extras.network.hint",
    ] {
        assert_eq!(settings_extras_fallback(key), "", "{key}");
    }
}

fn render_settings_size(view: &SettingsView, theme: &Theme, size: (f32, f32)) -> bool {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(size.0 as u32, size.1 as u32) else {
        return false;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return false;
    };
    target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, size))
        })
        .is_ok()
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

#[test]
fn set_app_icons_asocia_por_clave_y_sobrevive_a_set_config() {
    let mut view = view_with_apps();
    let png = TEST_ICON_PNG.to_vec();
    view.set_app_icons(vec![
        ("Chrome.EXE".into(), png.clone()),
        ("   ".into(), png.clone()),
        ("spotify".into(), Vec::new()),
        (r"C:\Apps\Visual Studio Code.exe".into(), png.clone()),
    ]);
    // Claves normalizadas (sin ruta ni .exe, minúsculas); vacías o sin PNG se descartan.
    assert_eq!(view.app_icons.len(), 2);
    assert_eq!(
        view.app_icons.get("chrome").map(Vec::as_slice),
        Some(png.as_slice())
    );
    assert_eq!(
        view.app_icons.get("visual studio code").map(Vec::as_slice),
        Some(png.as_slice())
    );
    assert!(!view.app_icons.contains_key(""));
    assert!(!view.app_icons.contains_key("spotify"));

    // set_config no pierde los iconos.
    let mut config = AppConfig::default();
    config.screentime.hidden_apps = vec!["spotify".into()];
    view.set_config(&config);
    assert_eq!(view.app_icons.len(), 2);
    assert!(view.app_icons.contains_key("chrome"));

    // Una actualización reemplaza el mapa completo.
    let other = vec![1u8, 2, 3, 4];
    view.set_app_icons(vec![("CHROME".into(), other.clone())]);
    assert_eq!(view.app_icons.len(), 1);
    assert_eq!(
        view.app_icons.get("chrome").map(Vec::as_slice),
        Some(other.as_slice())
    );
}

fn render_settings(view: &SettingsView, theme: &Theme) -> bool {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32) else {
        return false;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return false;
    };
    target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, SIZE))
        })
        .is_ok()
}

fn screentime_view_with_icons(with_icons: bool) -> SettingsView {
    let mut config = AppConfig::default();
    config.screentime.hidden_apps = vec!["legacy".into(), "spotify".into()];
    let mut view = SettingsView::new(&config);
    view.set_app_totals(vec![
        ("chrome".into(), 8100),
        ("spotify".into(), 2700),
        ("code".into(), 1800),
        ("explorer".into(), 600),
    ]);
    let _ = view.click(NAV_SCREENTIME);
    if with_icons {
        view.set_app_icons(vec![
            ("chrome".into(), TEST_ICON_PNG.to_vec()),
            ("legacy".into(), TEST_ICON_PNG.to_vec()),
            ("code".into(), b"esto no es un PNG".to_vec()),
        ]);
    }
    view
}

#[test]
fn render_tiempo_de_pantalla_con_y_sin_iconos() {
    // Sin iconos: ficha pastel con inicial; icono corrupto: también cae al respaldo.
    for with_icons in [false, true] {
        let mut view = screentime_view_with_icons(with_icons);
        for theme in [Theme::dark(), Theme::light()] {
            render_settings(&view, &theme);
        }
        // Con desplazamiento y hover en filas no debe fallar.
        view.set_hover_region(Some((SCREENTIME_HIDE, 0)));
        view.wheel(-120);
        render_settings(&view, &Theme::dark());
        view.set_hover_region(Some((SCREENTIME_SHOW, 1)));
        render_settings(&view, &Theme::light());
    }
    // Dimensiones pequeñas: no debe entrar en pánico recortando nombres.
    let view = screentime_view_with_icons(true);
    for size in [(420.0, 360.0), (320.0, 300.0), (200.0, 160.0)] {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Ok(target) = BitmapTarget::new(size.0 as u32, size.1 as u32) else {
            continue;
        };
        let Ok(dwrite) = dwrite_factory() else {
            continue;
        };
        let theme = Theme::dark();
        let _ = target.draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, &theme, size))
        });
    }
}

/// Captura manual de la sección Tiempo de pantalla con iconos:
/// `cargo test -p dux-settings snapshot_tiempo_de_pantalla -- --ignored`.
#[test]
#[ignore]
fn snapshot_tiempo_de_pantalla_con_iconos() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    let mut config = AppConfig::default();
    config.screentime.hidden_apps = vec!["legacy".into(), "code".into(), "spotify".into()];
    let mut view = SettingsView::new(&config);
    view.set_app_totals(vec![
        ("chrome".into(), 8100),
        ("spotify".into(), 2700),
        ("code".into(), 1800),
        ("explorer".into(), 600),
        ("notepad".into(), 300),
    ]);
    // Iconos reales donde exista el ejecutable; el resto, PNG de DUX, inválido o pastel.
    let mut icons = vec![
        ("legacy".into(), TEST_ICON_PNG.to_vec()),
        ("code".into(), b"esto no es un PNG".to_vec()),
    ];
    for (key, path) in [
        (
            "chrome",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ),
        ("explorer", r"C:\Windows\explorer.exe"),
    ] {
        let png = dux_platform::icons::file_icon_png(std::path::Path::new(path), 32)
            .unwrap_or_else(|| TEST_ICON_PNG.to_vec());
        icons.push((key.into(), png));
    }
    if let Some(png) = dux_platform::icons::file_icon_png(
        std::path::Path::new(r"C:\Windows\System32\notepad.exe"),
        32,
    ) {
        icons.push(("notepad".into(), png));
    }
    view.set_app_icons(icons);
    let _ = view.click(NAV_SCREENTIME);
    view.set_hover_region(Some((SCREENTIME_HIDE, 0)));

    let out_dir =
        std::path::Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-ajustes4");
    std::fs::create_dir_all(out_dir).expect("carpeta de capturas");
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).expect("bitmap");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, &theme, SIZE))
            })
            .expect("dibujo");
        target
            .save_png(&out_dir.join(format!("tiempo-pantalla-iconos-{name}.png")))
            .expect("guardar png");
    }
}

/// Captura manual de Ajustes → Varios: `cargo test -p dux-settings snapshot_ajustes_varios -- --ignored`.
#[test]
#[ignore]
fn snapshot_ajustes_varios() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut view = SettingsView::new(&AppConfig::default());
    let _ = view.click(NAV_EXTRAS);
    view.set_hover(Some(TOGGLE_SHORTCUTS));
    let out_dir =
        std::path::Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-extras-r16");
    std::fs::create_dir_all(out_dir).expect("carpeta de capturas");
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).expect("bitmap");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, &theme, SIZE))
            })
            .expect("dibujo");
        target
            .save_png(&out_dir.join(format!("ajustes-varios-{name}.png")))
            .expect("guardar png");
    }
}

#[test]
fn apartados_lista_pestanas_desactivables_y_alterna() {
    // Inicio no se puede desactivar: no aparece en la lista de Apartados.
    assert!(!TAB_ROWS.iter().any(|(key, ..)| *key == "home"));
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(NAV_TABS), None);
    assert_eq!(view.section(), Section::Tabs);
    let index = TAB_ROWS
        .iter()
        .position(|(key, ..)| *key == "performance")
        .expect("rendimiento en la lista") as u64;
    let next = view
        .click_region(TOGGLE_TAB, index)
        .expect("configuracion nueva");
    assert_eq!(next.tabs.disabled, vec!["performance".to_string()]);
    // Desactivar otra se suma y se normaliza; volver a pulsar la quita.
    let music = TAB_ROWS
        .iter()
        .position(|(key, ..)| *key == "music")
        .expect("musica en la lista") as u64;
    let next = view.click_region(TOGGLE_TAB, music).expect("config");
    assert_eq!(
        next.tabs.disabled,
        vec!["music".to_string(), "performance".to_string()]
    );
    let next = view.click_region(TOGGLE_TAB, index).expect("config");
    assert_eq!(next.tabs.disabled, vec!["music".to_string()]);
    // Un indice fuera de rango no hace nada.
    assert!(view.click_region(TOGGLE_TAB, 999).is_none());
}

/// Captura manual de Ajustes → Apartados: `cargo test -p dux-settings snapshot_ajustes_apartados -- --ignored`.
#[test]
#[ignore]
fn snapshot_ajustes_apartados() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut config = AppConfig::default();
    config.tabs.disabled = vec!["music".into(), "performance".into(), "ports".into()];
    let mut view = SettingsView::new(&config);
    let _ = view.click(NAV_TABS);
    let index = TAB_ROWS
        .iter()
        .position(|(key, ..)| *key == "performance")
        .unwrap_or(0) as u64;
    view.set_hover_region(Some((TOGGLE_TAB, index)));
    let out_dir =
        std::path::Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-tabs-r15");
    std::fs::create_dir_all(out_dir).expect("carpeta de capturas");
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).expect("bitmap");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, &theme, SIZE))
            })
            .expect("dibujo");
        target
            .save_png(&out_dir.join(format!("ajustes-apartados-{name}.png")))
            .expect("guardar png");
    }
}

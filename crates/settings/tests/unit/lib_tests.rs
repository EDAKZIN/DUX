use super::*;
use dux_core::config::DEFAULT_OPEN_SHORTCUT;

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
    assert_eq!(view.click(NAV_HOME), None);
    assert_eq!(view.section(), Section::Home);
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

fn render_settings_hits(view: &SettingsView, theme: &Theme) -> Option<dux_ui::HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, SIZE))
        })
        .ok()
}

fn tiene_region(hits: &dux_ui::HitMap, id: &str) -> bool {
    hits.regions().iter().any(|region| region.id == id)
}

#[test]
fn formato_y_validacion_de_atajos() {
    assert_eq!(format_shortcut(DEFAULT_OPEN_SHORTCUT), "Ctrl+Alt+Espacio");
    let combo = |modifiers: u32, vk: u32| HotkeyShortcut { modifiers, vk };
    // Orden: Ctrl, Alt, Mayús, Win; luego la tecla.
    assert_eq!(
        format_shortcut(combo(HOTKEY_MOD_SHIFT | HOTKEY_MOD_CONTROL, 0x4B)),
        "Ctrl+Mayús+K"
    );
    assert_eq!(
        format_shortcut(combo(
            HOTKEY_MOD_WIN | HOTKEY_MOD_ALT | HOTKEY_MOD_SHIFT | HOTKEY_MOD_CONTROL,
            0x70
        )),
        "Ctrl+Alt+Mayús+Win+F1"
    );
    assert_eq!(format_shortcut(combo(HOTKEY_MOD_CONTROL, 0x35)), "Ctrl+5");
    assert_eq!(format_shortcut(combo(HOTKEY_MOD_ALT, 0x7B)), "Alt+F12");
    assert_eq!(format_shortcut(combo(HOTKEY_MOD_CONTROL, 0x09)), "Ctrl+Tab");
    assert_eq!(
        format_shortcut(combo(HOTKEY_MOD_CONTROL, 0x0D)),
        "Ctrl+Intro"
    );
    assert_eq!(format_shortcut(combo(HOTKEY_MOD_ALT, 0x25)), "Alt+←");
    assert_eq!(format_shortcut(combo(HOTKEY_MOD_WIN, 0x24)), "Win+Inicio");
    assert_eq!(format_shortcut(combo(HOTKEY_MOD_WIN, 0x23)), "Win+Fin");
    assert_eq!(
        format_shortcut(combo(HOTKEY_MOD_CONTROL, 0x2E)),
        "Ctrl+Supr"
    );
    // Tecla desconocida: nombre genérico.
    assert_eq!(
        format_shortcut(combo(HOTKEY_MOD_ALT, 0xE9)),
        "Alt+Tecla 233"
    );

    // Validación de la captura: exige modificador + tecla no modificadora.
    assert_eq!(shortcut_from_key(0x4B, KeyMods::default()), None);
    assert_eq!(
        shortcut_from_key(
            0x4B,
            KeyMods {
                shift: true,
                ..KeyMods::default()
            }
        ),
        Some(HotkeyShortcut {
            modifiers: HOTKEY_MOD_SHIFT,
            vk: 0x4B,
        })
    );
    assert_eq!(
        shortcut_from_key(
            0x11,
            KeyMods {
                ctrl: true,
                ..KeyMods::default()
            }
        ),
        None
    );
    assert_eq!(
        shortcut_from_key(
            0,
            KeyMods {
                ctrl: true,
                ..KeyMods::default()
            }
        ),
        None
    );
    assert_eq!(
        shortcut_from_key(
            0x20,
            KeyMods {
                ctrl: true,
                alt: true,
                ..KeyMods::default()
            }
        ),
        Some(DEFAULT_OPEN_SHORTCUT)
    );
    assert_eq!(
        shortcut_from_key(
            0x7B,
            KeyMods {
                win: true,
                shift: true,
                ..KeyMods::default()
            }
        ),
        Some(HotkeyShortcut {
            modifiers: HOTKEY_MOD_SHIFT | HOTKEY_MOD_WIN,
            vk: 0x7B,
        })
    );
}

#[test]
fn atajo_se_captura_cancela_y_restablece() {
    assert_eq!(CHANGE_SHORTCUT, "hotkeys.shortcut.change");
    assert_eq!(RESET_SHORTCUT, "hotkeys.shortcut.reset");
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(NAV_HOTKEYS), None);
    assert_eq!(view.section(), Section::Hotkeys);
    assert!(!view.is_capturing());

    // «Cambiar atajo» entra en modo captura sin tocar la config.
    assert_eq!(view.click(CHANGE_SHORTCUT), None);
    assert!(view.is_capturing());

    // Pulsar solo un modificador se ignora y no sale de la captura.
    let ctrl = KeyMods {
        ctrl: true,
        ..KeyMods::default()
    };
    assert_eq!(view.key(0x11, ctrl), KeyResult::Ignored);
    assert_eq!(view.key(0xA2, ctrl), KeyResult::Ignored);
    assert!(view.is_capturing());
    // Una letra suelta tampoco vale: hace falta al menos un modificador.
    assert_eq!(view.key(0x4B, KeyMods::default()), KeyResult::Ignored);
    assert!(view.is_capturing());

    // Esc cancela y conserva el atajo predeterminado (None).
    assert_eq!(
        view.key(VK_ESCAPE_KEY, KeyMods::default()),
        KeyResult::Changed
    );
    assert!(!view.is_capturing());
    assert_eq!(view.config.hotkeys.global_open_shortcut, None);
    assert_eq!(
        format_shortcut(effective_open_shortcut(&view.config.hotkeys)),
        "Ctrl+Alt+Espacio"
    );

    // Captura de Ctrl+Alt+Mayús+K: devuelve la config nueva con Some(...).
    assert_eq!(view.click(CHANGE_SHORTCUT), None);
    let mods = KeyMods {
        ctrl: true,
        alt: true,
        shift: true,
        win: false,
    };
    let next = match view.key(0x4B, mods) {
        KeyResult::Config(config) => *config,
        other => panic!("se esperaba configuración nueva: {other:?}"),
    };
    assert!(!view.is_capturing());
    let shortcut = HotkeyShortcut {
        modifiers: HOTKEY_MOD_CONTROL | HOTKEY_MOD_ALT | HOTKEY_MOD_SHIFT,
        vk: 0x4B,
    };
    assert_eq!(next.hotkeys.global_open_shortcut, Some(shortcut));
    assert_eq!(view.config.hotkeys.global_open_shortcut, Some(shortcut));
    assert_eq!(format_shortcut(shortcut), "Ctrl+Alt+Mayús+K");
    assert!(
        !next.hotkeys.global_open,
        "capturar no activa el atajo global"
    );
    assert_eq!(next.home, AppConfig::default().home);

    // Restablecer vuelve a None (Ctrl+Alt+Espacio); un segundo clic ya no cambia nada.
    let reset = view
        .click(RESET_SHORTCUT)
        .expect("debe volver al predeterminado");
    assert_eq!(reset.hotkeys.global_open_shortcut, None);
    assert_eq!(view.click(RESET_SHORTCUT), None);

    // Clic en otro control durante la captura la cancela sin cambiar el atajo.
    view.click(CHANGE_SHORTCUT);
    assert!(view.is_capturing());
    assert!(view.click(TOGGLE_ARROW_TABS).is_some());
    assert!(!view.is_capturing());
    assert_eq!(view.config.hotkeys.global_open_shortcut, None);

    // El modo captura solo vive en Atajos: en otra sección las teclas se ignoran.
    view.click(NAV_HOME);
    assert_eq!(
        view.key(0x4B, mods),
        KeyResult::Ignored,
        "fuera de Atajos no se captura"
    );
}

#[test]
fn inicio_toggles_y_dependencias_atenuadas() {
    assert_eq!(NAV_HOME, "nav.home");
    assert_eq!(HOME_TOGGLES.len(), 4);
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(NAV_HOME), None);
    assert_eq!(view.section(), Section::Home);

    // Todos los bloques nacen activos y cada uno alterna solo el suyo.
    for id in HOME_TOGGLES {
        let mut view = SettingsView::new(&AppConfig::default());
        view.click(NAV_HOME);
        assert!(view.home_block_enabled(id), "{id}");
        let off = view.click(id).expect("debe desactivar el bloque");
        match id {
            TOGGLE_HOME_SUMMARY => assert!(!off.home.show_summary),
            TOGGLE_HOME_WEATHER => assert!(!off.home.show_weather),
            TOGGLE_HOME_EVENTS => assert!(!off.home.show_events),
            TOGGLE_HOME_TASKS => assert!(!off.home.show_tasks),
            _ => unreachable!(),
        }
        for other in HOME_TOGGLES.into_iter().filter(|other| *other != id) {
            let field = |config: &AppConfig, id: &str| match id {
                TOGGLE_HOME_SUMMARY => config.home.show_summary,
                TOGGLE_HOME_WEATHER => config.home.show_weather,
                TOGGLE_HOME_EVENTS => config.home.show_events,
                TOGGLE_HOME_TASKS => config.home.show_tasks,
                _ => unreachable!(),
            };
            assert_eq!(
                field(&off, other),
                field(&AppConfig::default(), other),
                "{id}->{other}"
            );
        }
        let restored = view.click(id).expect("debe volver a activarlo");
        assert_eq!(restored, AppConfig::default(), "{id}");
    }

    // Clima depende de Varios: con weather_enabled = false el toggle no cambia nada.
    let mut config = AppConfig::default();
    config.extras.weather_enabled = false;
    let mut view = SettingsView::new(&config);
    view.click(NAV_HOME);
    assert!(!view.home_block_enabled(TOGGLE_HOME_WEATHER));
    assert_eq!(view.click(TOGGLE_HOME_WEATHER), None);
    assert!(view.config.home.show_weather);
    // Los demás siguen disponibles.
    assert!(view.home_block_enabled(TOGGLE_HOME_EVENTS));
    assert!(view.home_block_enabled(TOGGLE_HOME_TASKS));
    assert!(view.click(TOGGLE_HOME_SUMMARY).is_some());

    // Al reactivar Varios, el toggle vuelve a estar disponible.
    let mut enabled = view.config.clone();
    enabled.extras.weather_enabled = true;
    view.set_config(&enabled);
    assert!(view.home_block_enabled(TOGGLE_HOME_WEATHER));
    let next = view.click(TOGGLE_HOME_WEATHER).expect("debe alternar");
    assert!(!next.home.show_weather);

    // Próximos eventos depende de Calendario y Tareas de la pestaña Tareas.
    let mut config = AppConfig::default();
    config.tabs.disabled = vec!["calendar".into(), "running".into()];
    let mut view = SettingsView::new(&config);
    view.click(NAV_HOME);
    assert!(!view.home_block_enabled(TOGGLE_HOME_EVENTS));
    assert!(!view.home_block_enabled(TOGGLE_HOME_TASKS));
    assert_eq!(view.click(TOGGLE_HOME_EVENTS), None);
    assert_eq!(view.click(TOGGLE_HOME_TASKS), None);
    assert!(view.config.home.show_events && view.config.home.show_tasks);
    assert!(view.click(TOGGLE_HOME_SUMMARY).is_some());
    // Con solo Calendario desactivado, Tareas sigue disponible.
    let mut config = AppConfig::default();
    config.tabs.disabled = vec!["calendar".into()];
    let mut view = SettingsView::new(&config);
    view.click(NAV_HOME);
    assert!(!view.home_block_enabled(TOGGLE_HOME_EVENTS));
    assert!(view.home_block_enabled(TOGGLE_HOME_TASKS));
    assert!(view.click(TOGGLE_HOME_TASKS).is_some());
}

#[test]
fn inicio_campo_nombre_escribe_pega_y_limita() {
    assert_eq!(HOME_NAME_FIELD, "home.name");
    let mut view = SettingsView::new(&AppConfig::default());
    view.click(NAV_HOME);
    assert!(!view.name_focused());
    // Escribir sin foco no hace nada.
    assert_eq!(view.char_input('J'), None);

    // Clic en el campo: enfoca y no devuelve config.
    assert_eq!(view.click(HOME_NAME_FIELD), None);
    assert!(view.name_focused());
    let mut last = None;
    for ch in "Juan".chars() {
        last = view.char_input(ch);
    }
    assert_eq!(last.expect("config nueva").home.name, "Juan");
    // Un espacio final no cambia el nombre normalizado, pero sí el texto en edición.
    assert_eq!(view.char_input(' '), None);
    assert_eq!(view.name_field.borrow().edit.text(), "Juan ");
    let next = view.char_input('P').expect("siguiente letra");
    assert_eq!(next.home.name, "Juan P");
    // Un carácter de control se ignora.
    assert_eq!(view.char_input('\n'), None);
    assert_eq!(view.config.home.name, "Juan P");

    // Enter desenfoca y conserva el nombre.
    assert_eq!(
        view.key(VK_ENTER_KEY, KeyMods::default()),
        KeyResult::Changed
    );
    assert!(!view.name_focused());
    let mut config = AppConfig::default();
    config.home.name = "Juan P".into();
    assert_eq!(view.config, config);

    // Pegar (tras seleccionar todo): recorta espacios, colapsa y respeta el límite.
    view.click(HOME_NAME_FIELD);
    let ctrl = KeyMods {
        ctrl: true,
        ..KeyMods::default()
    };
    assert_eq!(view.key(0x41, ctrl), KeyResult::Changed);
    let next = view.paste("  María   López  ").expect("pegar nombre");
    assert_eq!(next.home.name, "María López");
    // Al desenfocar, el campo se sincroniza con el nombre normalizado.
    assert_eq!(
        view.key(VK_ENTER_KEY, KeyMods::default()),
        KeyResult::Changed
    );
    assert_eq!(view.name_field.borrow().edit.text(), "María López");
    view.click(HOME_NAME_FIELD);
    let long = "abcdefghij klmnopqrst uvwxyz 0123456789";
    assert_eq!(view.key(0x41, ctrl), KeyResult::Changed);
    let next = view.paste(long).expect("pegar largo con selección");
    assert_eq!(next.home.name.chars().count(), HOME_NAME_MAX_CHARS);
    assert_eq!(next.home.name, "abcdefghij klmnopqrst uv");
    assert!(!next.home.name.ends_with(' '));
    // Ya en el límite: no entran más caracteres.
    assert_eq!(view.char_input('Z'), None);
    assert_eq!(view.paste("más"), None);

    // Retroceso y Supr editan y devuelven config.
    let before = view.config.home.name.clone();
    let next = match view.key(0x08, KeyMods::default()) {
        KeyResult::Config(config) => *config,
        other => panic!("retroceso debe cambiar el nombre: {other:?}"),
    };
    assert!(next.home.name.len() < before.len());
    // Mover el cursor solo repinta (sin config nueva).
    assert_eq!(view.key(0x25, KeyMods::default()), KeyResult::Changed);
    // Esc desenfoca sin cambiar el nombre.
    assert_eq!(
        view.key(VK_ESCAPE_KEY, KeyMods::default()),
        KeyResult::Changed
    );
    assert!(!view.name_focused());

    // set_config externo actualiza el campo si no está enfocado, pero no mientras se escribe.
    let mut external = AppConfig::default();
    external.home.name = "Ana".into();
    view.set_config(&external);
    assert_eq!(view.name_field.borrow().edit.text(), "Ana");
    view.click(HOME_NAME_FIELD);
    view.char_input('s');
    assert_eq!(view.config.home.name, "Anas");
    external.home.name = "Otra".into();
    view.set_config(&external);
    assert_eq!(view.config.home.name, "Otra");
    assert_eq!(view.name_field.borrow().edit.text(), "Anas");
    // Clic en otro control: desenfoca y sincroniza con el nombre guardado.
    view.click(TOGGLE_HOME_SUMMARY);
    assert!(!view.name_focused());
    assert_eq!(view.name_field.borrow().edit.text(), "Otra");
    assert_eq!(view.config.home.name, "Otra");
}

#[test]
fn inicio_y_atajos_dibujan_con_regiones_y_estados() {
    // Inicio con todo activo: los 4 toggles, el campo de nombre y sus regiones.
    let mut view = SettingsView::new(&AppConfig::default());
    view.click(NAV_HOME);
    let Some(hits) = render_settings_hits(&view, &Theme::dark()) else {
        return;
    };
    assert!(tiene_region(&hits, HOME_NAME_FIELD));
    for id in HOME_TOGGLES {
        assert!(tiene_region(&hits, id), "toggle {id} activo");
    }
    // Textos de respaldo en español.
    assert_eq!(settings_text("nav.home"), "Inicio");
    assert_eq!(settings_text("settings.home"), "Inicio");
    assert_eq!(
        settings_text("settings.home.summary"),
        "Resumen del sistema"
    );
    assert_eq!(settings_text("settings.home.weather"), "Clima");
    assert_eq!(settings_text("settings.home.events"), "Próximos eventos");
    assert_eq!(settings_text("settings.home.tasks"), "Tareas");
    assert_eq!(
        settings_home_fallback("settings.home.weather.locked"),
        "Actívalo en Varios."
    );
    assert_eq!(
        settings_home_fallback("settings.home.events.locked"),
        "Activa Calendario en Apartados."
    );
    assert_eq!(
        settings_home_fallback("settings.home.tasks.locked"),
        "Activa Tareas en Apartados."
    );

    // Con dependencias desactivadas: sus toggles no registran región (no son clicables);
    // el resto sí. Se comprueba en ambos temas y con hover sobre uno deshabilitado.
    let mut config = AppConfig::default();
    config.extras.weather_enabled = false;
    config.tabs.disabled = vec!["calendar".into(), "running".into()];
    config.home.name = "Juan".into();
    let mut view = SettingsView::new(&config);
    view.click(NAV_HOME);
    view.set_hover(Some(TOGGLE_HOME_WEATHER));
    for theme in [Theme::dark(), Theme::light()] {
        let Some(hits) = render_settings_hits(&view, &theme) else {
            return;
        };
        assert!(tiene_region(&hits, HOME_NAME_FIELD));
        assert!(tiene_region(&hits, TOGGLE_HOME_SUMMARY));
        assert!(!tiene_region(&hits, TOGGLE_HOME_WEATHER));
        assert!(!tiene_region(&hits, TOGGLE_HOME_EVENTS));
        assert!(!tiene_region(&hits, TOGGLE_HOME_TASKS));
    }
    // Al reactivar las dependencias vuelven a aparecer.
    view.set_config(&AppConfig::default());
    let Some(hits) = render_settings_hits(&view, &Theme::dark()) else {
        return;
    };
    for id in HOME_TOGGLES {
        assert!(tiene_region(&hits, id), "toggle {id} reactivado");
    }

    // Atajos: botón Cambiar siempre; Restablecer solo con atajo personalizado.
    let mut view = SettingsView::new(&AppConfig::default());
    view.click(NAV_HOTKEYS);
    let Some(hits) = render_settings_hits(&view, &Theme::dark()) else {
        return;
    };
    assert!(tiene_region(&hits, CHANGE_SHORTCUT));
    assert!(!tiene_region(&hits, RESET_SHORTCUT));
    view.click(CHANGE_SHORTCUT);
    assert!(view.is_capturing());
    let Some(hits) = render_settings_hits(&view, &Theme::light()) else {
        return;
    };
    assert!(tiene_region(&hits, CHANGE_SHORTCUT));
    let mods = KeyMods {
        ctrl: true,
        shift: true,
        ..KeyMods::default()
    };
    assert!(matches!(view.key(0x4B, mods), KeyResult::Config(_)));
    let Some(hits) = render_settings_hits(&view, &Theme::dark()) else {
        return;
    };
    assert!(tiene_region(&hits, RESET_SHORTCUT));

    // Tamaños reducidos: sin pánico en ninguna de las dos secciones nuevas.
    for size in [(420.0, 360.0), (320.0, 300.0)] {
        view.click(NAV_HOME);
        let _ = render_settings_size(&view, &Theme::dark(), size);
        view.click(NAV_HOTKEYS);
        let _ = render_settings_size(&view, &Theme::light(), size);
    }
}

/// Capturas manuales de Ajustes → Inicio y Atajos (r22):
/// `cargo test -p dux-settings capturas_ajustes_r22 -- --ignored`.
#[test]
#[ignore = "genera capturas en capturas-ajustes-r22/"]
fn capturas_ajustes_r22() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let out_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-ajustes-r22");
    std::fs::create_dir_all(&out_dir).expect("carpeta de capturas");
    let dwrite = dwrite_factory().expect("dwrite");
    let guardar = |view: &SettingsView, theme: &Theme, name: &str| {
        let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).expect("bitmap");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, SIZE))
            })
            .expect("dibujo");
        target.save_png(&out_dir.join(name)).expect("guardar png");
    };
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Atajos: atajo predeterminado y modo captura.
        let mut view = SettingsView::new(&AppConfig::default());
        view.click(NAV_HOTKEYS);
        view.set_hover(Some(CHANGE_SHORTCUT));
        guardar(&view, &theme, &format!("ajustes-atajos-{name}.png"));
        view.click(CHANGE_SHORTCUT);
        guardar(&view, &theme, &format!("ajustes-atajos-captura-{name}.png"));
        // Atajo personalizado activo (Ctrl+Mayús+K) para ver Restablecer habilitado.
        let mods = KeyMods {
            ctrl: true,
            shift: true,
            ..KeyMods::default()
        };
        view.key(0x4B, mods);
        view.config.hotkeys.global_open = true;
        view.set_hover(Some(RESET_SHORTCUT));
        guardar(
            &view,
            &theme,
            &format!("ajustes-atajos-personalizado-{name}.png"),
        );

        // Inicio con todos los bloques activos y nombre.
        let mut config = AppConfig::default();
        config.home.name = "Juan".into();
        let mut view = SettingsView::new(&config);
        view.click(NAV_HOME);
        guardar(&view, &theme, &format!("ajustes-inicio-{name}.png"));
        view.set_hover(Some(TOGGLE_HOME_SUMMARY));
        guardar(&view, &theme, &format!("ajustes-inicio-hover-{name}.png"));

        // Inicio con dependencias deshabilitadas: Clima, Próximos eventos y Tareas atenuados.
        let mut config = AppConfig::default();
        config.home.name = "Juan".into();
        config.home.show_events = false;
        config.extras.weather_enabled = false;
        config.tabs.disabled = vec!["calendar".into(), "running".into()];
        let mut view = SettingsView::new(&config);
        view.click(NAV_HOME);
        view.set_hover(Some(TOGGLE_HOME_WEATHER));
        guardar(
            &view,
            &theme,
            &format!("ajustes-inicio-dependencias-{name}.png"),
        );
        // Campo de nombre enfocado (cursor visible).
        let mut view = SettingsView::new(&AppConfig::default());
        view.click(NAV_HOME);
        view.click(HOME_NAME_FIELD);
        view.char_input('J');
        view.char_input('u');
        view.char_input('a');
        view.char_input('n');
        guardar(&view, &theme, &format!("ajustes-inicio-nombre-{name}.png"));
    }
}

#[test]
fn hover_animado_entra_sale_y_se_apaga_al_terminar() {
    use std::time::{Duration, Instant};
    let mut view = SettingsView::new(&AppConfig::default());
    // Sin animaciones el cambio es inmediato (capturas y tests existentes).
    assert!(!view.motion_enabled());
    assert!(view.set_hover_region(Some((TOGGLE_SHOW_DATE, 0))));
    assert_eq!(view.hover_level_of(TOGGLE_SHOW_DATE, 0), 1.0);
    assert!(!view.tick(Instant::now()));

    view.set_hover_region(None);
    view.set_motion(true);
    let t0 = Instant::now();
    assert!(view.set_hover_region_at(Some((TOGGLE_SHOW_DATE, 0)), t0));
    assert_eq!(view.hover_level_of(TOGGLE_SHOW_DATE, 0), 0.0);
    let mid_time = t0 + Duration::from_millis(HOVER_MS as u64 / 2);
    assert!(view.tick(mid_time));
    let mid = view.hover_level_of(TOGGLE_SHOW_DATE, 0);
    assert!(mid > 0.0 && mid < 1.0, "nivel intermedio {mid}");
    let end = t0 + Duration::from_millis(HOVER_MS as u64);
    assert!(
        !view.tick(end),
        "la animación debe terminar y soltar el tick"
    );
    assert_eq!(view.hover_level_of(TOGGLE_SHOW_DATE, 0), 1.0);
    // Al salir se desvanece desde 1 hasta 0 en vez de cortar.
    assert!(view.set_hover_region_at(None, end));
    assert_eq!(view.hover_level_of(TOGGLE_SHOW_DATE, 0), 1.0);
    assert!(view.tick(end + Duration::from_millis(HOVER_MS as u64 / 2)));
    let out = view.hover_level_of(TOGGLE_SHOW_DATE, 0);
    assert!(out > 0.0 && out < 1.0, "salida intermedia {out}");
    let off = end + Duration::from_millis(HOVER_MS as u64);
    assert!(!view.tick(off));
    assert_eq!(view.hover_level_of(TOGGLE_SHOW_DATE, 0), 0.0);
    assert!(!view.tick(off + Duration::from_millis(32)));
    // Desactivar animaciones asienta el estado al instante.
    view.set_hover_region_at(Some((NAV_ABOUT, 0)), off);
    view.set_motion(false);
    assert_eq!(view.hover_level_of(NAV_ABOUT, 0), 1.0);
    assert!(!view.tick(off + Duration::from_millis(100)));
}

#[test]
fn cambio_de_seccion_anima_y_converge_al_estado_final() {
    use std::time::{Duration, Instant};
    let mut view = SettingsView::new(&AppConfig::default());
    view.set_motion(true);
    let t0 = Instant::now();
    assert!(view.click_at(NAV_ISLAND, t0).is_none());
    assert_eq!(view.section(), Section::Island);
    assert_eq!(view.section_from, Some(Section::General));
    assert_eq!(view.section_mix, 0.0);
    let mid = t0 + Duration::from_millis(CONTENT_MS as u64 / 2);
    assert!(view.tick(mid));
    assert!(view.section_mix > 0.0 && view.section_mix < 1.0);
    let end = t0 + Duration::from_millis(CONTENT_MS as u64);
    assert!(!view.tick(end));
    assert_eq!(view.section_from, None);
    assert_eq!(view.section_mix, 1.0);
    // Pulsar la sección ya activa no reinicia la animación.
    view.click_at(NAV_ISLAND, end);
    assert_eq!(view.section_from, None);
    // Sin animaciones el cambio de sección es directo.
    view.set_motion(false);
    view.click(NAV_GENERAL);
    assert_eq!(view.section(), Section::General);
    assert_eq!(view.section_from, None);
}

#[test]
fn rueda_suave_converge_y_detiene_el_tick() {
    use std::time::{Duration, Instant};
    let totals: Vec<(String, u64)> = (0..10)
        .map(|index| (format!("app{index}"), 1000 - index as u64))
        .collect();
    let mut view = SettingsView::new(&AppConfig::default());
    view.set_motion(true);
    view.set_app_totals(totals);
    let t0 = Instant::now();
    view.click_at(NAV_SCREENTIME, t0);
    let t_settled = t0 + Duration::from_millis(CONTENT_MS as u64 + 16);
    assert!(!view.tick(t_settled));
    view.set_hover_region_at(Some((SCREENTIME_ACTIVITY_ROW, 0)), t_settled);
    let t1 = t_settled + Duration::from_millis(HOVER_MS as u64);
    assert!(!view.tick(t1));
    assert!(view.wheel_at(-120, t1));
    let target = view.scroll_activity_target;
    assert!(target > 0.0);
    // La rueda mueve el objetivo; el desplazamiento dibujado aún no ha saltado.
    assert_eq!(view.scroll_activity, 0.0);
    let mut now = t1;
    let mut ticks = 0;
    let first = view.tick(now + Duration::from_millis(16));
    assert!(first);
    assert!(view.scroll_activity > 0.0 && view.scroll_activity < target);
    loop {
        now += Duration::from_millis(16);
        ticks += 1;
        assert!(ticks < 200, "el scroll suave no converge");
        if !view.tick(now) {
            break;
        }
    }
    assert_eq!(view.scroll_activity, target);
    assert_eq!(
        view.scroll_activity,
        list_max_scroll(10).min(LIST_ROWS_PER_NOTCH * LIST_ROW_H)
    );
    // Ya asentado: nuevos ticks no reactivan nada.
    assert!(!view.tick(now + Duration::from_millis(16)));
    assert_eq!(view.scroll_activity, target);
    // La rueda hacia arriba también converge a 0.
    let t2 = now + Duration::from_millis(32);
    assert!(view.wheel_at(120 * 100, t2));
    let mut now = t2;
    for _ in 0..200 {
        now += Duration::from_millis(16);
        if !view.tick(now) {
            break;
        }
    }
    assert_eq!(view.scroll_activity, 0.0);
    assert_eq!(view.scroll_activity_target, 0.0);
}

/// Medida manual del coste por fotograma de Ajustes en debug (BitmapTarget):
/// `cargo test -p dux-settings coste_de_pintado_r23 -- --ignored --nocapture`.
#[test]
#[ignore = "mide milisegundos por fotograma en debug"]
fn coste_de_pintado_r23() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::time::Instant;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 1.5_f32;
    let width = (SIZE.0 * scale).round() as u32;
    let height = (SIZE.1 * scale).round() as u32;
    let theme = Theme::dark();
    let mut view = SettingsView::new(&AppConfig::default());
    view.set_app_totals(
        (0..10)
            .map(|index| (format!("app{index}"), 1000 - index as u64 * 40))
            .collect(),
    );
    // General (controles) y Tiempo de pantalla (lista larga).
    for (nombre, section) in [("general", NAV_GENERAL), ("screentime", NAV_SCREENTIME)] {
        view.click(section);
        let target = BitmapTarget::new(width, height).expect("bitmap");
        let frames = 60;
        let start = Instant::now();
        for _ in 0..frames {
            target
                .draw(|rt| {
                    dux_ui::paint_target(rt, &dwrite, scale, |painter| {
                        view.draw(painter, &theme, SIZE)
                    })
                })
                .expect("dibujo");
        }
        eprintln!(
            "ajustes {nombre} 820x560@1.5x: {:.3} ms/frame ({frames} frames)",
            start.elapsed().as_secs_f64() * 1000.0 / frames as f64
        );
    }
}

/// Capturas manuales de las animaciones de Ajustes (r23):
/// `cargo test -p dux-settings capturas_r23_ajustes_motion -- --ignored`.
#[test]
#[ignore = "genera capturas de Ajustes en capturas-fluidez-r23/"]
fn capturas_r23_ajustes_motion() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::path::Path;
    use std::time::{Duration, Instant};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-fluidez-r23");
    std::fs::create_dir_all(&dir).expect("crear carpeta de capturas");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 1.5_f32;
    let width = (SIZE.0 * scale).round() as u32;
    let height = (SIZE.1 * scale).round() as u32;
    let totals: Vec<(String, u64)> = (0..10)
        .map(|index| (format!("app{index}"), 1000 - index as u64 * 40))
        .collect();
    let guardar = |view: &SettingsView, theme: &Theme, name: &str| {
        let target = BitmapTarget::new(width, height).expect("bitmap");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, scale, |painter| {
                    view.draw(painter, theme, SIZE)
                })
            })
            .expect("dibujo");
        target.save_png(&dir.join(name)).expect("guardar PNG");
    };
    for (modo, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Transición de sección General → Isla al 50 % y al 100 %.
        let mut view = SettingsView::new(&AppConfig::default());
        view.set_motion(true);
        let t0 = Instant::now();
        view.click_at(NAV_ISLAND, t0);
        view.tick(t0 + Duration::from_millis(CONTENT_MS as u64 / 4));
        guardar(&view, &theme, &format!("ajustes-seccion-25-{modo}.png"));
        view.tick(t0 + Duration::from_millis(CONTENT_MS as u64 / 2));
        guardar(&view, &theme, &format!("ajustes-seccion-50-{modo}.png"));
        view.tick(t0 + Duration::from_millis(CONTENT_MS as u64));
        // Hover animado de una fila al 50 % y terminado.
        let t1 = Instant::now();
        view.set_hover_region_at(Some((TOGGLE_SHOW_DATE, 0)), t1);
        view.tick(t1 + Duration::from_millis(HOVER_MS as u64 / 2));
        guardar(&view, &theme, &format!("ajustes-hover-50-{modo}.png"));
        view.tick(t1 + Duration::from_millis(HOVER_MS as u64));
        guardar(&view, &theme, &format!("ajustes-hover-100-{modo}.png"));
        // Scroll suave de la lista de actividad a mitad de recorrido.
        let mut view = SettingsView::new(&AppConfig::default());
        view.set_motion(true);
        view.set_app_totals(totals.clone());
        let t0 = Instant::now();
        view.click_at(NAV_SCREENTIME, t0);
        view.tick(t0 + Duration::from_millis(CONTENT_MS as u64 + 16));
        let t1 = Instant::now();
        view.set_hover_region_at(Some((SCREENTIME_ACTIVITY_ROW, 0)), t1);
        view.wheel_at(-120 * 2, t1);
        view.tick(t1 + Duration::from_millis(70));
        guardar(&view, &theme, &format!("ajustes-scroll-50-{modo}.png"));
    }
}

#[test]
fn acerca_de_enlaza_al_repositorio_y_a_los_terceros() {
    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(NAV_ABOUT), None);
    assert_eq!(view.section(), Section::About);
    assert!(!view.licenses_open);
    assert_eq!(view.take_link(), None);

    // El botón GitHub abre el repositorio del proyecto sin tocar la configuración.
    assert_eq!(view.click(ABOUT_GITHUB), None);
    assert_eq!(view.take_link(), Some("https://github.com/EDAKZIN/DUX"));
    assert_eq!(view.take_link(), None);

    // Las licencias de terceros no están en la portada: se abren en una vista opcional.
    assert_eq!(view.click(ABOUT_LICENSES), None);
    assert!(view.licenses_open);
    for (index, item) in THIRD_PARTY.iter().enumerate() {
        assert!(!item.name.is_empty(), "nombre vacío en {index}");
        assert!(!item.version.is_empty(), "versión vacía en {}", item.name);
        assert!(!item.license.is_empty(), "licencia vacía en {}", item.name);
        assert!(
            item.url.starts_with("https://"),
            "URL no segura en {}",
            item.name
        );
        assert_eq!(view.click_region(ABOUT_THIRD_PARTY, index as u64), None);
        assert_eq!(view.take_link(), Some(item.url));
    }
    assert_eq!(view.take_link(), None);
    assert_eq!(
        view.click_region(ABOUT_THIRD_PARTY, THIRD_PARTY.len() as u64),
        None
    );
    assert_eq!(view.take_link(), None);

    // Enlace a los avisos completos y vuelta a la portada.
    assert_eq!(view.click(ABOUT_NOTICES), None);
    assert_eq!(
        view.take_link(),
        Some("https://github.com/EDAKZIN/DUX/blob/main/resources/THIRD_PARTY.md")
    );
    assert_eq!(view.click(ABOUT_BACK), None);
    assert!(!view.licenses_open);

    // Esc cierra la vista de licencias; cambiar de sección también la cierra.
    assert_eq!(view.click(ABOUT_LICENSES), None);
    assert!(view.licenses_open);
    assert_eq!(
        view.key(VK_ESCAPE_KEY, KeyMods::default()),
        KeyResult::Changed
    );
    assert!(!view.licenses_open);
    assert_eq!(
        view.key(VK_ESCAPE_KEY, KeyMods::default()),
        KeyResult::Ignored
    );
    assert_eq!(view.click(ABOUT_LICENSES), None);
    assert_eq!(view.click(NAV_GENERAL), None);
    assert!(!view.licenses_open);

    // FFmpeg es LGPL (sin GPL) y gallery-dl es la única GPL del paquete.
    let ffmpeg = THIRD_PARTY
        .iter()
        .find(|item| item.name.starts_with("FFmpeg"))
        .expect("FFmpeg");
    assert_eq!(ffmpeg.license, "LGPL-3.0");
    let gpl: Vec<&str> = THIRD_PARTY
        .iter()
        .filter(|item| item.license.contains("GPL") && item.license != "LGPL-3.0")
        .map(|item| item.name)
        .collect();
    assert_eq!(gpl, ["gallery-dl"]);
    let gallery = THIRD_PARTY
        .iter()
        .find(|item| item.name == "gallery-dl")
        .expect("gallery-dl");
    assert_eq!(gallery.license, "GPL-2.0");
}

#[test]
fn acerca_de_dibuja_enlaces_y_terceros_sin_solapes() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let draw = |view: &SettingsView, theme: &Theme| -> dux_ui::HitMap {
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, SIZE))
            })
            .expect("dibujo")
    };
    let check_layout = |hits: &dux_ui::HitMap, expected: &[(&'static str, u64)]| {
        let ids: Vec<(&'static str, u64)> = hits
            .regions()
            .iter()
            .map(|region| (region.id, region.extra))
            .collect();
        for want in expected {
            assert!(ids.contains(want), "falta {want:?} en {ids:?}");
        }
        // Una sola región por id/extra: la fila y su botón comparten id y se solapan a propósito.
        let mut seen: Vec<(&'static str, u64)> = Vec::new();
        let mut rects: Vec<Rect> = Vec::new();
        for region in hits.regions() {
            let key = (region.id, region.extra);
            if expected.contains(&key) && !seen.contains(&key) {
                seen.push(key);
                rects.push(region.rect);
            }
        }
        rects.sort_by(|a, b| a.y.total_cmp(&b.y));
        for rect in &rects {
            assert!(
                rect.x >= 0.0
                    && rect.y >= 0.0
                    && rect.x + rect.w <= SIZE.0 + 0.01
                    && rect.y + rect.h <= SIZE.1 + 0.01,
                "región fuera de la ventana: {rect:?}"
            );
        }
        for pair in rects.windows(2) {
            assert!(
                pair[0].y + pair[0].h <= pair[1].y + 0.01,
                "regiones solapadas: {:?} y {:?}",
                pair[0],
                pair[1]
            );
        }
    };

    let mut view = SettingsView::new(&AppConfig::default());
    let _ = view.click(NAV_ABOUT);
    for theme in [Theme::dark(), Theme::light()] {
        // Portada: botón de GitHub y fila que abre las licencias de terceros.
        let hits = draw(&view, &theme);
        let ids: Vec<&'static str> = hits.regions().iter().map(|region| region.id).collect();
        assert!(
            ids.contains(&ABOUT_GITHUB) && ids.contains(&ABOUT_LICENSES),
            "{ids:?}"
        );
        assert!(
            !ids.contains(&ABOUT_THIRD_PARTY) && !ids.contains(&ABOUT_BACK),
            "{ids:?}"
        );
        check_layout(&hits, &[(ABOUT_GITHUB, 0), (ABOUT_LICENSES, 0)]);

        // Vista opcional de licencias: volver, filas de terceros y avisos completos.
        let _ = view.click(ABOUT_LICENSES);
        let hits = draw(&view, &theme);
        let ids: Vec<&'static str> = hits.regions().iter().map(|region| region.id).collect();
        assert!(
            !ids.contains(&ABOUT_GITHUB) && !ids.contains(&ABOUT_LICENSES),
            "{ids:?}"
        );
        let mut expected = vec![(ABOUT_BACK, 0), (ABOUT_NOTICES, 0)];
        for index in 0..THIRD_PARTY.len() as u64 {
            expected.push((ABOUT_THIRD_PARTY, index));
        }
        check_layout(&hits, &expected);
        let _ = view.click(ABOUT_BACK);
    }
}

/// Captura manual de Ajustes → Acerca de (portada y licencias, oscuro y claro)
/// en `DUX_SHOTS` o en la carpeta temporal.
#[test]
#[ignore]
fn snapshot_ajustes_about() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let out_dir = std::env::var_os("DUX_SHOTS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("dux-settings-about"));
    std::fs::create_dir_all(&out_dir).expect("carpeta de capturas");
    let mut view = SettingsView::new(&AppConfig::default());
    let _ = view.click(NAV_ABOUT);
    let scale = 2.0;
    let save = |view: &SettingsView, theme: &Theme, file: &str| {
        let target = BitmapTarget::new(
            (SIZE.0 * scale).round() as u32,
            (SIZE.1 * scale).round() as u32,
        )
        .expect("bitmap");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, scale, |painter| {
                    view.draw(painter, theme, SIZE)
                })
            })
            .expect("dibujo");
        target.save_png(&out_dir.join(file)).expect("guardar png");
    };
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        save(&view, &theme, &format!("ajustes-about-{name}.png"));
        let _ = view.click(ABOUT_LICENSES);
        save(
            &view,
            &theme,
            &format!("ajustes-about-licencias-{name}.png"),
        );
        let _ = view.click(ABOUT_BACK);
    }
}

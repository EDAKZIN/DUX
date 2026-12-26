use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::Duration;

const CANVAS: (f32, f32) = (628.0, 324.0);
const CANVAS_SHORT: (f32, f32) = (628.0, 294.0);

fn temp_data(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir()
        .join(format!("dux-extras-panel-{name}-{nanos}"))
        .join("weather.json")
}

fn all_off() -> ExtrasConfig {
    ExtrasConfig {
        weather_enabled: false,
        weather_city: String::new(),
        stopwatch_enabled: false,
        shortcuts_enabled: false,
        reminders_enabled: false,
        shutdown_enabled: false,
    }
}

fn only(which: &str) -> ExtrasConfig {
    let mut config = all_off();
    match which {
        "weather" => config.weather_enabled = true,
        "stopwatch" => config.stopwatch_enabled = true,
        "shortcuts" => config.shortcuts_enabled = true,
        "reminders" => config.reminders_enabled = true,
        "shutdown" => config.shutdown_enabled = true,
        "all" => {
            config.weather_enabled = true;
            config.stopwatch_enabled = true;
            config.shortcuts_enabled = true;
            config.reminders_enabled = true;
            config.shutdown_enabled = true;
        }
        _ => panic!("widget desconocido: {which}"),
    }
    config
}

fn sample_weather(city: &str, fetched_at: i64) -> WeatherData {
    WeatherData {
        city: city.to_string(),
        temp_c: 23.4,
        feels_like_c: 24.1,
        humidity: 62.0,
        wind_kmh: 14.2,
        code: 2,
        daily: vec![
            DailyForecast {
                date: "2026-12-26".into(),
                code: 2,
                max_c: 26.0,
                min_c: 17.0,
            },
            DailyForecast {
                date: "2026-12-27".into(),
                code: 61,
                max_c: 24.0,
                min_c: 16.0,
            },
            DailyForecast {
                date: "2026-12-28".into(),
                code: 3,
                max_c: 22.0,
                min_c: 15.0,
            },
            DailyForecast {
                date: "2026-12-29".into(),
                code: 0,
                max_c: 25.0,
                min_c: 16.0,
            },
        ],
        fetched_at,
        manual: None,
    }
}

fn render(panel: &mut ExtrasPanel, theme: &Theme, size: (f32, f32)) -> Option<dux_ui::HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(size.0.round() as u32, size.1.round() as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                painter.clear(theme.window);
                panel.draw_embedded(painter, theme, size)
            })
        })
        .ok()
}

fn hit_rect(panel: &ExtrasPanel, id: &str, extra: u64) -> Option<Rect> {
    panel
        .hits
        .iter()
        .rev()
        .find(|region| region.id == id && region.extra == extra)
        .map(|region| region.rect)
}

fn hit_center(panel: &ExtrasPanel, id: &str, extra: u64) -> (f32, f32) {
    let rect = hit_rect(panel, id, extra).unwrap_or_else(|| panic!("región {id} extra {extra}"));
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn click_region(panel: &mut ExtrasPanel, id: &str, extra: u64) {
    let (x, y) = hit_center(panel, id, extra);
    panel.click(x, y);
}

fn wait_for<F: Fn(&ExtrasPanel) -> bool>(panel: &mut ExtrasPanel, ready: F) -> bool {
    for _ in 0..200 {
        panel.tick();
        if ready(panel) {
            return true;
        }
        sleep(Duration::from_millis(5));
    }
    false
}

fn counting_weather_fetcher(
    panel: &mut ExtrasPanel,
    cities: Arc<Mutex<Vec<String>>>,
    calls: Arc<AtomicUsize>,
) {
    panel.set_weather_fetcher(move |city| {
        calls.fetch_add(1, Ordering::SeqCst);
        cities.lock().unwrap().push(city.to_string());
        let name = if city.trim().is_empty() {
            "Ciudad Auto"
        } else {
            city.trim()
        };
        Ok(sample_weather(name, now_unix()))
    });
}

#[test]
fn sin_widgets_activos_muestra_estado_vacio_con_boton_de_ajustes() {
    let path = temp_data("empty");
    let mut panel = ExtrasPanel::new(path.clone(), all_off());
    for theme in [Theme::dark(), Theme::light()] {
        assert!(render(&mut panel, &theme, CANVAS).is_some());
        let btn = hit_rect(&panel, OPEN_SETTINGS, 0).expect("botón Abrir ajustes");
        assert!(btn.w > 80.0 && btn.h >= 30.0);
    }
    // Solo hay una región clicable: el botón "Abrir ajustes".
    assert_eq!(panel.hits.len(), 1);
    assert_eq!(panel.hits[0].id, OPEN_SETTINGS);
    // Hover real sobre el botón.
    let (bx, by) = hit_center(&panel, OPEN_SETTINGS, 0);
    assert!(panel.mouse_move(bx, by));
    assert_eq!(panel.hover, Some((OPEN_SETTINGS, 0)));
    // El clic devuelve la acción de abrir Ajustes en la sección Varios.
    let action = panel.click(bx, by);
    assert_eq!(
        action,
        Some(PanelAction::Open("settings:extras".to_string()))
    );
    assert_eq!(panel.hover, None);
    assert!(!panel.wants_ticks());
    assert_eq!(panel.tick_interval_ms(), None);
    assert_eq!(panel.background_tick_interval_ms(), None);
    assert!(!panel.wheel(-120));
    assert!(!panel.key(0x28, false, false));
    panel.tick();
    assert!(!path.exists());
    assert_eq!(panel.take_alerts(), Vec::<String>::new());
}

#[test]
fn clima_desactivado_no_muestra_ni_consulta() {
    let path = temp_data("weather-off");
    let mut panel = ExtrasPanel::new(path.clone(), all_off());
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    panel.set_weather_fetcher(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(sample_weather("No", now_unix()))
    });
    // Con el clima desactivado, refrescar o tickear no consulta ni escribe caché.
    panel.refresh_weather();
    panel.tick();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(panel.weather_data().is_none());
    assert!(!path.exists());
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, WEATHER_REFRESH, 0).is_none());
    assert!(!panel.wants_ticks());

    // Al activarlo se descarga en hilo y se muestra el widget.
    panel.set_weather_enabled(true);
    assert!(wait_for(&mut panel, |p| p.weather_data().is_some()));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(path.exists());
    assert!(!panel.wants_ticks());
    render(&mut panel, &Theme::light(), CANVAS);
    assert!(hit_rect(&panel, WEATHER_REFRESH, 0).is_some());
    // Desactivarlo de nuevo oculta el widget y cancela el estado de carga.
    panel.set_weather_enabled(false);
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, WEATHER_REFRESH, 0).is_none());
}

#[test]
fn clima_usa_cache_fresca_sin_red_y_actualizar_fuerza() {
    let path = temp_data("weather-cache");
    let cached = sample_weather("Caché", now_unix());
    assert!(save_cache(&path, &cached));
    let mut panel = ExtrasPanel::new(path.clone(), only("weather"));
    // La caché fresca se muestra sin lanzar descarga.
    assert!(panel.weather_data().is_some());
    assert!(!panel.weather.loading);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    panel.set_weather_fetcher(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(sample_weather("Nueva", now_unix()))
    });
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, WEATHER_REFRESH, 0);
    assert!(panel.wants_ticks());
    assert!(wait_for(&mut panel, |p| !p.weather.loading
        && p.weather_data().is_some_and(|d| d.city == "Nueva")));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn clima_sin_red_con_cache_muestra_aviso_y_sin_cache_error() {
    let path = temp_data("weather-offline");
    // Caché caducada + descarga fallida: datos antiguos con aviso offline.
    let old = sample_weather("Vieja", now_unix() - 3 * 3600);
    assert!(save_cache(&path, &old));
    let mut panel = ExtrasPanel::new(path.clone(), all_off());
    panel.set_weather_fetcher(|_| Err("sin conexión".into()));
    panel.set_weather_enabled(true);
    assert!(wait_for(&mut panel, |p| !p.weather.loading));
    assert!(panel.weather.offline);
    assert!(panel.weather.error.is_none());
    assert_eq!(panel.weather_data().unwrap().city, "Vieja");
    render(&mut panel, &Theme::dark(), CANVAS);
    // Sin caché ni red: estado de error con Reintentar (misma región de refresco).
    let path2 = temp_data("weather-error");
    let mut panel2 = ExtrasPanel::new(path2, all_off());
    panel2.set_weather_fetcher(|_| Err("sin conexión".into()));
    panel2.set_weather_enabled(true);
    assert!(wait_for(&mut panel2, |p| !p.weather.loading
        && p.weather.error.is_some()));
    assert!(panel2.weather_data().is_none());
    assert!(render(&mut panel2, &Theme::light(), CANVAS).is_some());
    assert!(hit_rect(&panel2, WEATHER_REFRESH, 0).is_some());
    // Reintentar con el mismo fetcher fallido vuelve a mostrar el error.
    click_region(&mut panel2, WEATHER_REFRESH, 0);
    assert!(wait_for(&mut panel2, |p| !p.weather.loading
        && p.weather.error.is_some()));
}

#[test]
fn ciudad_manual_no_usa_deteccion_por_ip_y_emite_cambio() {
    let path = temp_data("city-manual");
    let mut config = only("weather");
    config.weather_city = "Madrid".into();
    let mut panel = ExtrasPanel::new(path.clone(), config.clone());
    // Se sustituye el fetcher tras crear: se espera a que termine la descarga real si la hubo.
    let cities = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    counting_weather_fetcher(&mut panel, Arc::clone(&cities), Arc::clone(&calls));
    // Cancelar la descarga inicial (si seguía en curso) y relanzar con el fetcher falso.
    panel.stop_weather();
    panel.weather.data = None;
    panel.ensure_weather(false);
    assert!(wait_for(&mut panel, |p| p.weather_data().is_some()));
    assert_eq!(cities.lock().unwrap().as_slice(), ["Madrid"]);
    assert_eq!(panel.weather_data().unwrap().city, "Madrid");
    assert_eq!(panel.weather_data().unwrap().manual, Some(true));
    // La ciudad manual no emite cambio de configuración por sí sola.
    assert!(panel.take_config_change().is_none());

    // Editar la ciudad desde el widget: abre campo, escribe con teclado y guarda con Enter.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, WEATHER_CITY_EDIT, 0);
    assert!(panel.is_typing());
    assert_eq!(panel.focus, Focus::City);
    assert_eq!(panel.city_field.as_ref().unwrap().edit.text(), "Madrid");
    assert!(panel.key(0x41, true, false), "Ctrl+A selecciona todo");
    assert!(panel.char_input('L'));
    assert!(panel.char_input('i'));
    assert!(panel.char_input('m'));
    assert!(panel.char_input('a'));
    assert!(panel.key(0x0D, false, false), "Enter guarda");
    assert!(!panel.is_typing());
    assert_eq!(panel.weather_city(), "Lima");
    let change = panel.take_config_change().expect("cambio de config");
    assert_eq!(change.weather_city, "Lima");
    assert!(change.weather_enabled);
    assert!(panel.take_config_change().is_none());
    assert!(wait_for(&mut panel, |p| p
        .weather_data()
        .is_some_and(|d| d.city == "Lima")));
    assert_eq!(cities.lock().unwrap().last().unwrap(), "Lima");

    // Botón Automática: limpia la ciudad manual, emite "" y vuelve a detectar por IP (city vacía).
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, WEATHER_CITY_AUTO, 0);
    let change = panel.take_config_change().expect("cambio a automática");
    assert_eq!(change.weather_city, "");
    assert!(wait_for(&mut panel, |p| p
        .weather_data()
        .is_some_and(|d| d.city == "Ciudad Auto")));
    assert_eq!(cities.lock().unwrap().last().unwrap(), "");
    assert_eq!(panel.weather_data().unwrap().manual, Some(false));
}

#[test]
fn ciudad_manual_inicial_no_se_sobrescribe_con_la_detectada() {
    let path = temp_data("city-keep");
    // Simula un arranque con ciudad manual en config y caché de otra ciudad.
    let cached = sample_weather("Otra", now_unix());
    assert!(save_cache(&path, &cached));
    let mut config = only("weather");
    config.weather_city = "Piura".into();
    let mut panel = ExtrasPanel::new(path.clone(), config);
    // La caché de "Otra" no sirve para "Piura": no se muestra.
    panel.stop_weather();
    assert!(panel.weather_data().is_none());
    let cities = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    counting_weather_fetcher(&mut panel, Arc::clone(&cities), Arc::clone(&calls));
    panel.ensure_weather(false);
    assert!(wait_for(&mut panel, |p| p.weather_data().is_some()));
    assert_eq!(cities.lock().unwrap().as_slice(), ["Piura"]);
    assert_eq!(panel.weather_city(), "Piura");
    // Sin interacción del usuario, la config del panel sigue con la ciudad manual.
    assert!(panel.take_config_change().is_none());
    assert_eq!(panel.config().weather_city, "Piura");
    // La caché guarda la ciudad manual y su marca.
    let saved = load_cache(&path).unwrap();
    assert_eq!(saved.city, "Piura");
    assert_eq!(saved.manual, Some(true));
}

#[test]
fn edicion_ciudad_cancelar_y_atajo_escape() {
    let path = temp_data("city-cancel");
    let mut config = only("weather");
    config.weather_city = "Quito".into();
    let mut panel = ExtrasPanel::new(path, config);
    panel.stop_weather();
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, WEATHER_CITY_EDIT, 0);
    assert!(panel.is_typing());
    assert!(panel.key(0x41, true, false));
    assert!(panel.paste("Bogotá"));
    assert_eq!(panel.city_field.as_ref().unwrap().edit.text(), "Bogotá");
    assert!(panel.key(0x1B, false, false), "Escape cancela");
    assert!(!panel.is_typing());
    assert_eq!(panel.weather_city(), "Quito");
    assert!(panel.take_config_change().is_none());
    // Copiar el texto seleccionado del campo.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, WEATHER_CITY_EDIT, 0);
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("Quito"));
    assert!(panel.key(0x1B, false, false));
}

#[test]
fn toggles_de_widgets_ocultan_y_gestionan_el_trabajo() {
    let path = temp_data("toggles");
    let mut panel = ExtrasPanel::new(path, all_off());
    // Activar cada widget de uno en uno y renderizar.
    panel.set_stopwatch_enabled(true);
    panel.stopwatch_mut().start();
    assert!(panel.wants_ticks());
    panel.set_shortcuts_enabled(true);
    panel.set_reminders_enabled(true);
    panel.set_shutdown_enabled(true);
    panel.set_weather_fetcher(|_| Ok(sample_weather("Toggle", now_unix())));
    panel.set_weather_enabled(true);
    // Nada de esto debe provocar pánico.
    for theme in [Theme::dark(), Theme::light()] {
        for size in [CANVAS, CANVAS_SHORT] {
            render(&mut panel, &theme, size);
        }
    }
    // Desactivar cronómetro lo pausa y deja de pedir ticks por él.
    panel.set_stopwatch_enabled(false);
    assert!(!panel.stopwatch().is_running());
    assert!(!panel.stopwatch_enabled());
    // Desactivar una descarga en curso la cancela.
    panel.weather.loading = true;
    panel.weather.rx = None;
    panel.set_weather_enabled(false);
    assert!(!panel.weather.loading);
    assert!(!panel.weather_enabled());
    assert!(panel.config().shortcuts_enabled);
    assert!(!panel.config().stopwatch_enabled);
}

#[test]
fn scroll_con_rueda_teclas_y_clics_desplazados() {
    let path = temp_data("scroll");
    let mut panel = ExtrasPanel::new(path, only("all"));
    panel.stop_weather();
    panel.weather.data = Some(sample_weather("Scroll", now_unix()));
    panel.weather.loading = false;
    panel.weather.offline = false;
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(
        panel.content_height > CANVAS.1,
        "todo no cabe: {}",
        panel.content_height
    );
    assert_eq!(panel.scroll, 0.0);
    assert!(panel.wheel(-120));
    assert!(panel.scroll > 0.0);
    let after = panel.scroll;
    assert!(panel.wheel(120));
    assert!(panel.scroll < after);
    // Teclado: Fin va al final, Inicio al principio, flechas y RePág/AvPág se mueven.
    assert!(panel.key(0x23, false, false));
    assert!((panel.scroll - (panel.content_height - CANVAS.1)).abs() < 0.01);
    assert!(panel.key(0x24, false, false));
    assert_eq!(panel.scroll, 0.0);
    assert!(panel.key(0x22, false, false));
    assert!(panel.scroll > 0.0);
    assert!(panel.key(0x21, false, false));
    assert_eq!(panel.scroll, 0.0);
    assert!(panel.key(0x28, false, false));
    assert!(panel.scroll > 0.0);

    // Bajar hasta el final y pulsar un botón visible (Añadir acceso) sin confundirlo con scroll.
    render(&mut panel, &Theme::dark(), CANVAS);
    panel.scroll_to(panel.max_scroll());
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, SHORTCUTS_ADD, 0).is_some());
    click_region(&mut panel, SHORTCUTS_ADD, 0);
    assert!(panel.shortcut_form.is_some());
    assert!(panel.is_typing());
}

#[test]
fn rueda_sobre_vueltas_desplaza_solo_las_vueltas() {
    let path = temp_data("laps-scroll");
    let mut panel = ExtrasPanel::new(path, only("stopwatch"));
    panel.stopwatch_mut().start();
    sleep(Duration::from_millis(5));
    for _ in 0..12 {
        panel.stopwatch_mut().lap();
        sleep(Duration::from_millis(1));
    }
    panel.stopwatch_mut().pause();
    render(&mut panel, &Theme::dark(), CANVAS);
    let area = hit_rect(&panel, STOPWATCH_LAPS, 0).expect("lista de vueltas");
    assert!(panel.mouse_move(area.x + area.w / 2.0, area.y + area.h / 2.0));
    let panel_scroll = panel.scroll;
    assert!(panel.wheel(-120));
    assert!(panel.stopwatch_scroll > 0.0);
    assert_eq!(panel.scroll, panel_scroll);
    assert!(panel.wheel(120));
    assert_eq!(panel.stopwatch_scroll, 0.0);
}

#[test]
fn cronometro_botones_y_ticks() {
    let path = temp_data("stopwatch");
    let mut panel = ExtrasPanel::new(path, only("stopwatch"));
    assert!(!panel.wants_ticks());
    render(&mut panel, &Theme::dark(), CANVAS);
    // Reiniciar y Vuelta deshabilitados al inicio: sin región.
    assert!(hit_rect(&panel, STOPWATCH_RESET, 0).is_none());
    assert!(hit_rect(&panel, STOPWATCH_LAP, 0).is_none());
    click_region(&mut panel, STOPWATCH_TOGGLE, 0);
    assert!(panel.stopwatch().is_running());
    assert!(panel.wants_ticks());
    assert_eq!(panel.tick_interval_ms(), Some(40));
    sleep(Duration::from_millis(20));
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, STOPWATCH_LAP, 0).is_some());
    assert!(hit_rect(&panel, STOPWATCH_RESET, 0).is_some());
    click_region(&mut panel, STOPWATCH_LAP, 0);
    assert_eq!(panel.stopwatch().laps().len(), 1);
    sleep(Duration::from_millis(20));
    click_region(&mut panel, STOPWATCH_LAP, 0);
    assert_eq!(panel.stopwatch().laps().len(), 2);
    let laps = panel.stopwatch().laps().to_vec();
    assert!(laps[1].total_ms > laps[0].total_ms);
    assert_eq!(laps[1].split_ms, laps[1].total_ms - laps[0].total_ms);
    render(&mut panel, &Theme::light(), CANVAS);
    assert!(panel.stopwatch_height() > 200.0);
    // Pausar y reanudar; reiniciar borra vueltas y tiempo.
    click_region(&mut panel, STOPWATCH_TOGGLE, 0);
    assert!(!panel.stopwatch().is_running());
    assert!(!panel.wants_ticks());
    click_region(&mut panel, STOPWATCH_TOGGLE, 0);
    assert!(panel.stopwatch().is_running());
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, STOPWATCH_RESET, 0);
    assert_eq!(panel.stopwatch().elapsed_ms(), 0);
    assert!(panel.stopwatch().laps().is_empty());
    assert!(!panel.stopwatch().is_running());
    assert!(!panel.wants_ticks());
}

#[test]
fn accesos_directos_altas_edicion_eliminacion_apertura_y_persistencia() {
    let path = temp_data("shortcuts");
    let mut panel = ExtrasPanel::new(path.clone(), only("shortcuts"));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&opened);
    panel.set_shortcut_launcher(move |target| {
        log.lock().unwrap().push(target.to_string());
        true
    });
    render(&mut panel, &Theme::dark(), CANVAS);
    // Estado vacío con botón Añadir.
    assert!(hit_rect(&panel, SHORTCUTS_ADD, 0).is_some());
    assert!(panel.shortcuts().is_empty());
    click_region(&mut panel, SHORTCUTS_ADD, 0);
    assert!(panel.is_typing());
    assert_eq!(panel.focus, Focus::ShortcutName);
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, SHORTCUTS_NAME_FIELD, 0).is_some());
    assert!(hit_rect(&panel, SHORTCUTS_TARGET_FIELD, 0).is_some());
    assert!(hit_rect(&panel, SHORTCUTS_SAVE, 0).is_some());
    assert!(hit_rect(&panel, SHORTCUTS_CANCEL, 0).is_some());
    // Guardar con campos vacíos no crea nada y mantiene el formulario.
    click_region(&mut panel, SHORTCUTS_SAVE, 0);
    assert!(panel.shortcuts().is_empty());
    assert!(panel.shortcut_form.is_some());

    // Alta con teclado: nombre, Tab, destino, Enter guarda.
    click_region(&mut panel, SHORTCUTS_NAME_FIELD, 0);
    assert_eq!(panel.focus, Focus::ShortcutName);
    assert!(panel.paste("DUX Web"));
    assert!(panel.key(0x09, false, false));
    assert_eq!(panel.focus, Focus::ShortcutTarget);
    assert!(panel.paste("https://example.com"));
    // Copiar la selección del campo enfocado.
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("https://example.com"));
    assert!(panel.key(0x0D, false, false), "Enter guarda");
    assert!(!panel.is_typing());
    assert_eq!(panel.shortcuts().len(), 1);
    assert_eq!(panel.shortcuts()[0].name, "DUX Web");
    assert_eq!(panel.shortcuts()[0].target, "https://example.com");
    assert!(panel.extras_path().exists());

    // Abrir con el lanzador inyectado.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHORTCUTS_OPEN, 0);
    assert_eq!(opened.lock().unwrap().as_slice(), ["https://example.com"]);

    // Editar: cambiar nombre y destino.
    click_region(&mut panel, SHORTCUTS_EDIT, 0);
    assert!(panel.is_typing());
    assert!(panel.key(0x41, true, false));
    assert!(panel.paste("Calculadora"));
    assert!(panel.key(0x09, false, false));
    assert!(panel.key(0x41, true, false));
    assert!(panel.paste("calc.exe"));
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHORTCUTS_SAVE, 0);
    assert_eq!(panel.shortcuts().len(), 1);
    assert_eq!(panel.shortcuts()[0].name, "Calculadora");
    assert_eq!(panel.shortcuts()[0].target, "calc.exe");

    // Cancelar una edición no cambia nada.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHORTCUTS_EDIT, 0);
    assert!(panel.char_input('X'));
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHORTCUTS_CANCEL, 0);
    assert!(!panel.is_typing());
    assert_eq!(panel.shortcuts()[0].name, "Calculadora");

    // Un segundo acceso y persistencia al reabrir.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHORTCUTS_ADD, 0);
    assert!(panel.paste("Notas"));
    assert!(panel.key(0x09, false, false));
    assert!(panel.paste("notepad.exe"));
    assert!(panel.key(0x0D, false, false));
    assert_eq!(panel.shortcuts().len(), 2);
    let reopened = ExtrasPanel::new(path.clone(), only("shortcuts"));
    assert_eq!(reopened.shortcuts().len(), 2);
    assert_eq!(reopened.shortcuts()[1].target, "notepad.exe");

    // Eliminar el primero.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHORTCUTS_DELETE, 0);
    assert_eq!(panel.shortcuts().len(), 1);
    assert_eq!(panel.shortcuts()[0].name, "Notas");
    let reopened = ExtrasPanel::new(path, only("shortcuts"));
    assert_eq!(reopened.shortcuts().len(), 1);
    assert_eq!(reopened.shortcuts()[0].name, "Notas");
}

#[test]
fn recordatorios_crear_vencer_alertas_cancelar_y_persistencia() {
    let path = temp_data("reminders");
    let mut panel = ExtrasPanel::new(path.clone(), only("reminders"));
    render(&mut panel, &Theme::dark(), CANVAS);
    // Campo de texto opcional + preset 10 min + Crear.
    click_region(&mut panel, REMINDERS_TEXT_FIELD, 0);
    assert_eq!(panel.focus, Focus::ReminderText);
    assert!(panel.is_typing());
    assert!(panel.paste("Sacar la ropa"));
    // Escape quita el foco del campo sin borrar el texto.
    assert!(panel.key(0x1B, false, false));
    assert!(!panel.is_typing());
    assert_eq!(panel.reminder_text.edit.text(), "Sacar la ropa");
    click_region(&mut panel, REMINDERS_PRESET, 10);
    assert_eq!(panel.reminder_selected_secs, 600);
    assert!(!panel.is_typing());
    render(&mut panel, &Theme::dark(), CANVAS);
    let before = now_unix();
    click_region(&mut panel, REMINDERS_ADD, 0);
    let after = now_unix();
    assert_eq!(panel.reminders().len(), 1);
    assert_eq!(panel.reminders()[0].text, "Sacar la ropa");
    let deadline = panel.reminders()[0].deadline_unix;
    assert!(deadline >= before + 600 && deadline <= after + 600);
    assert!(panel.wants_ticks());
    assert_eq!(panel.tick_interval_ms(), Some(1000));
    assert!(panel.reminder_text.edit.is_empty());
    // Persistencia entre aperturas.
    let reopened = ExtrasPanel::new(path.clone(), only("reminders"));
    assert_eq!(reopened.reminders(), panel.reminders());

    // Cancelar el recordatorio desde la lista.
    render(&mut panel, &Theme::light(), CANVAS);
    click_region(&mut panel, REMINDERS_CANCEL, 0);
    assert!(panel.reminders().is_empty());
    assert!(!panel.wants_ticks());
    let reopened = ExtrasPanel::new(path.clone(), only("reminders"));
    assert!(reopened.reminders().is_empty());

    // Ajuste ±5 min y texto vacío usa el texto por defecto.
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, REMINDERS_ADJUST, 300_i64 as u64);
    assert_eq!(panel.reminder_selected_secs, 900);
    click_region(&mut panel, REMINDERS_ADJUST, (-(300_i64)) as u64);
    assert_eq!(panel.reminder_selected_secs, 600);
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, REMINDERS_ADD, 0);
    assert_eq!(panel.reminders().len(), 1);
    assert_eq!(panel.reminders()[0].text, "Recordatorio rápido");

    // Vencimiento: se quita de activos, se guarda la alerta y suena el aviso.
    panel.reminders[0].deadline_unix = now_unix() - 1;
    panel.tick();
    assert!(panel.reminders().is_empty());
    assert_eq!(
        panel.take_alerts(),
        vec!["Recordatorio: Recordatorio rápido".to_string()]
    );
    assert!(panel.take_alerts().is_empty());
    assert_eq!(
        panel.alert_banner(),
        Some("Recordatorio: Recordatorio rápido")
    );
    assert!(panel.extras_path().exists());
    let reopened = ExtrasPanel::new(path.clone(), only("reminders"));
    assert!(reopened.reminders().is_empty());

    // Banner con botón Descartar.
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, REMINDERS_DISMISS, 0).is_some());
    click_region(&mut panel, REMINDERS_DISMISS, 0);
    assert!(panel.alert_banner().is_none());
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, REMINDERS_DISMISS, 0).is_none());

    // Varios recordatorios: el más antiguo se avisa primero y el banner muestra el último.
    panel.reminders.push(Reminder {
        text: "Uno".into(),
        deadline_unix: now_unix() - 10,
    });
    panel.reminders.push(Reminder {
        text: "Dos".into(),
        deadline_unix: now_unix() - 5,
    });
    panel.tick();
    assert_eq!(
        panel.take_alerts(),
        vec![
            "Recordatorio: Uno".to_string(),
            "Recordatorio: Dos".to_string()
        ]
    );
    assert_eq!(panel.alert_banner(), Some("Recordatorio: Dos"));
}

/// Ejecutor de apagado falso que siempre acierta (nunca apaga el equipo real).
struct NoopRunner;

impl crate::shutdown::ShutdownRunner for NoopRunner {
    fn run(&self, _args: &[&str]) -> std::result::Result<(), String> {
        Ok(())
    }
}

#[test]
fn intervalo_de_fondo_segun_el_estado() {
    let path = temp_data("bg-interval");
    let mut panel = ExtrasPanel::new(path, all_off());
    assert_eq!(panel.background_tick_interval_ms(), None);
    // Cronómetro en marcha: 40 ms.
    panel.set_stopwatch_enabled(true);
    panel.stopwatch_mut().start();
    assert_eq!(panel.background_tick_interval_ms(), Some(40));
    assert_eq!(panel.tick_interval_ms(), Some(40));
    assert!(panel.wants_ticks());
    // Cronómetro en pausa: no necesita ticks.
    panel.stopwatch_mut().pause();
    assert_eq!(panel.background_tick_interval_ms(), None);
    // Clima cargando: 250 ms.
    panel.set_weather_fetcher(|_| {
        sleep(Duration::from_millis(120));
        Ok(sample_weather("Lenta", now_unix()))
    });
    panel.set_weather_enabled(true);
    assert!(panel.weather.loading);
    assert_eq!(panel.background_tick_interval_ms(), Some(250));
    // Con el cronómetro en marcha manda la cadencia rápida.
    panel.stopwatch_mut().start();
    assert_eq!(panel.background_tick_interval_ms(), Some(40));
    panel.stopwatch_mut().pause();
    assert!(wait_for(&mut panel, |p| !p.weather.loading));
    assert_eq!(panel.background_tick_interval_ms(), None);
    // Recordatorio activo: 1000 ms; al vencer deja de pedir ticks.
    panel.set_reminders_enabled(true);
    panel.reminders.push(Reminder {
        text: "Pronto".into(),
        deadline_unix: now_unix() + 300,
    });
    assert_eq!(panel.background_tick_interval_ms(), Some(1000));
    let deadline = panel.reminders[0].deadline_unix;
    panel.tick_at(deadline + 1);
    assert_eq!(panel.background_tick_interval_ms(), None);
    // Cuenta atrás de apagado activa: 1000 ms; al llegar a cero pasa a "Apagando…".
    panel.set_shutdown_enabled(true);
    panel.set_shutdown_runner(Arc::new(NoopRunner));
    panel.shutdown_mut().set_selected(60);
    panel.shutdown_mut().arm(60, now_unix()).unwrap();
    assert_eq!(panel.background_tick_interval_ms(), Some(1000));
    assert_eq!(panel.tick_interval_ms(), Some(1000));
    let deadline = panel.shutdown().active().unwrap().deadline_unix;
    panel.tick_at(deadline + 1);
    assert!(panel.shutdown().is_firing());
    assert_eq!(panel.background_tick_interval_ms(), None);
    assert!(!panel.wants_ticks());
}

#[test]
fn recordatorio_vencido_al_cargar_dispara_en_el_primer_tick_sin_dibujar() {
    let path = temp_data("reminder-load");
    let (_, _, extras_path) = resolve_paths(&path);
    assert!(save_store(
        &extras_path,
        &ExtrasStore {
            shortcuts: Vec::new(),
            reminders: vec![Reminder {
                text: "Vencido".into(),
                deadline_unix: now_unix() - 5,
            }],
        }
    ));
    let mut panel = ExtrasPanel::new(path, only("reminders"));
    // Nunca se dibuja el panel: el primer tick vence el recordatorio y genera el aviso.
    assert_eq!(panel.reminders().len(), 1);
    assert!(panel.take_alerts().is_empty());
    assert!(!panel.take_alert_sound());
    panel.tick();
    assert!(panel.reminders().is_empty());
    assert_eq!(
        panel.take_alerts(),
        vec!["Recordatorio: Vencido".to_string()]
    );
    assert_eq!(panel.alert_banner(), Some("Recordatorio: Vencido"));
    assert!(panel.take_alert_sound());
    assert!(!panel.take_alert_sound());
    // La baja queda persistida: al reabrir no vuelve a sonar.
    let mut reopened = ExtrasPanel::new(panel.weather_path().to_path_buf(), only("reminders"));
    assert!(reopened.reminders().is_empty());
    reopened.tick();
    assert!(reopened.take_alerts().is_empty());
    assert!(!reopened.take_alert_sound());
}

#[test]
fn recordatorio_vencido_se_entrega_con_tick_sin_haber_dibujado() {
    let path = temp_data("reminder-no-draw");
    let mut panel = ExtrasPanel::new(path, only("reminders"));
    panel.reminders.push(Reminder {
        text: "Sin dibujar".into(),
        deadline_unix: now_unix() - 1,
    });
    // Tampoco se mueve el puntero ni se cambia el hover.
    panel.hover = Some(("extras.reminders.add", 0));
    panel.tick();
    assert_eq!(
        panel.take_alerts(),
        vec!["Recordatorio: Sin dibujar".to_string()]
    );
    assert!(panel.take_alert_sound());
    assert!(panel.reminders().is_empty());
    assert_eq!(panel.hover, Some(("extras.reminders.add", 0)));
}

#[test]
fn cronometro_sigue_corriendo_entre_ticks_sin_dibujar() {
    let path = temp_data("stopwatch-bg");
    let mut panel = ExtrasPanel::new(path, only("stopwatch"));
    assert_eq!(panel.background_tick_interval_ms(), None);
    panel.stopwatch_mut().start();
    assert_eq!(panel.background_tick_interval_ms(), Some(40));
    let first = panel.stopwatch().elapsed_ms();
    sleep(Duration::from_millis(25));
    panel.tick();
    let second = panel.stopwatch().elapsed_ms();
    assert!(second > first, "el cronómetro sigue avanzando sin dibujar");
    assert!(panel.stopwatch().is_running());
    assert_eq!(panel.background_tick_interval_ms(), Some(40));
    sleep(Duration::from_millis(12));
    panel.tick();
    assert!(panel.stopwatch().elapsed_ms() > second);
    assert!(panel.stopwatch().is_running());
}

#[test]
fn apagado_avanza_con_tick_sin_dibujar() {
    let path = temp_data("shutdown-bg");
    let mut panel = ExtrasPanel::new(path, only("shutdown"));
    panel.set_shutdown_runner(Arc::new(NoopRunner));
    panel.shutdown_mut().set_selected(60);
    panel.shutdown_mut().arm(60, now_unix()).unwrap();
    let deadline = panel.shutdown().active().unwrap().deadline_unix;
    panel.tick_at(deadline - 10);
    assert!(panel.shutdown().is_active());
    assert!(!panel.shutdown().is_firing());
    panel.tick_at(deadline + 1);
    assert!(panel.shutdown().is_firing());
    assert!(!panel.shutdown().wants_ticks());
}

#[test]
fn temporizador_regiones_presets_inicio_cancelar_y_error() {
    use crate::shutdown::{MAX_SECS, ShutdownRunner};
    struct Runner {
        calls: Mutex<Vec<Vec<String>>>,
        fail: Mutex<bool>,
    }
    impl ShutdownRunner for Runner {
        fn run(&self, args: &[&str]) -> std::result::Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push(args.iter().map(|arg| arg.to_string()).collect());
            if *self.fail.lock().unwrap() {
                Err("fallo simulado".into())
            } else {
                Ok(())
            }
        }
    }
    let path = temp_data("shutdown");
    let mut panel = ExtrasPanel::new(path, only("shutdown"));
    let runner = Arc::new(Runner {
        calls: Mutex::new(Vec::new()),
        fail: Mutex::new(false),
    });
    panel.set_shutdown_runner(runner.clone());
    render(&mut panel, &Theme::dark(), CANVAS);
    // Presets visibles y clic en 1 h.
    assert!(hit_rect(&panel, SHUTDOWN_PRESET, 15).is_some());
    click_region(&mut panel, SHUTDOWN_PRESET, 60);
    assert_eq!(panel.shutdown().selected_secs(), 3600);
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHUTDOWN_ADJUST, 300);
    assert_eq!(panel.shutdown().selected_secs(), 3900);
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHUTDOWN_ADJUST, (-(300_i64)) as u64);
    assert_eq!(panel.shutdown().selected_secs(), 3600);

    // Error al programar: no guarda vencimiento y muestra error (la tarjeta crece).
    *runner.fail.lock().unwrap() = true;
    render(&mut panel, &Theme::dark(), CANVAS);
    let height_before = panel.shutdown_height();
    click_region(&mut panel, SHUTDOWN_START, 0);
    assert!(!panel.shutdown().is_active());
    assert!(panel.shutdown().last_error().is_some());
    assert!(panel.shutdown_height() > height_before);
    assert!(runner.calls.lock().unwrap()[0].contains(&"/s".to_string()));
    assert!(render(&mut panel, &Theme::dark(), CANVAS).is_some());
    assert!(render(&mut panel, &Theme::light(), CANVAS).is_some());

    // Programar con éxito: el error se limpia y aparece Cancelar.
    *runner.fail.lock().unwrap() = false;
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHUTDOWN_START, 0);
    assert!(panel.shutdown().is_active());
    assert!(panel.shutdown().last_error().is_none());
    assert!(panel.wants_ticks());
    assert_eq!(panel.tick_interval_ms(), Some(1000));
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, SHUTDOWN_CANCEL, 0).is_some());
    assert!(hit_rect(&panel, SHUTDOWN_START, 0).is_none());
    assert!(hit_rect(&panel, SHUTDOWN_PRESET, 15).is_none());
    click_region(&mut panel, SHUTDOWN_CANCEL, 0);
    assert!(!panel.shutdown().is_active());
    assert_eq!(
        runner.calls.lock().unwrap().last().unwrap(),
        &vec!["/a".to_string()]
    );

    // Límite superior alcanzado: el botón + no registra región.
    panel.shutdown_mut().set_selected(MAX_SECS);
    render(&mut panel, &Theme::dark(), CANVAS);
    assert!(hit_rect(&panel, SHUTDOWN_ADJUST, 300).is_none());
    assert!(hit_rect(&panel, SHUTDOWN_ADJUST, (-(300_i64)) as u64).is_some());

    // Vencimiento mostrado como "Apagando…": sin botón cancelar ni ticks.
    panel.shutdown_mut().set_selected(60);
    render(&mut panel, &Theme::dark(), CANVAS);
    click_region(&mut panel, SHUTDOWN_START, 0);
    if let Some(active) = panel.shutdown().active() {
        panel.shutdown_mut().tick(active.deadline_unix + 1);
    }
    assert!(panel.shutdown().is_firing());
    assert!(!panel.wants_ticks());
    assert!(render(&mut panel, &Theme::dark(), CANVAS).is_some());
    assert!(hit_rect(&panel, SHUTDOWN_CANCEL, 0).is_none());
}

#[test]
fn render_estados_clima_y_temporizador_sin_panico() {
    let path = temp_data("render");
    let mut panel = ExtrasPanel::new(path, all_off());
    panel.set_weather_fetcher(|_| Err("sin red".into()));
    panel.set_weather_enabled(true);
    panel.stop_weather();
    panel.set_shutdown_enabled(true);
    for (size, _label) in [(CANVAS, "normal"), (CANVAS_SHORT, "corto")] {
        for theme in [Theme::dark(), Theme::light()] {
            // Clima cargando sin datos.
            panel.weather = WeatherState {
                loading: true,
                phase: 0.4,
                ..WeatherState::default()
            };
            assert!(render(&mut panel, &theme, size).is_some());
            // Clima con error.
            panel.weather = WeatherState {
                error: Some("sin conexión".into()),
                ..WeatherState::default()
            };
            assert!(render(&mut panel, &theme, size).is_some());
            // Clima con datos para cada condición WMO (incluidas desconocidas).
            for code in [
                0_u8, 1, 2, 3, 45, 48, 51, 55, 61, 66, 71, 77, 80, 82, 85, 95, 99, 250,
            ] {
                let mut data = sample_weather("Ciudad", now_unix());
                data.code = code;
                for day in &mut data.daily {
                    day.code = code;
                }
                panel.weather = WeatherState {
                    data: Some(data),
                    ..WeatherState::default()
                };
                assert!(render(&mut panel, &theme, size).is_some());
            }
            // Datos con aviso offline y datos cargando.
            panel.weather = WeatherState {
                data: Some(sample_weather("Vieja", now_unix() - 3600)),
                offline: true,
                ..WeatherState::default()
            };
            assert!(render(&mut panel, &theme, size).is_some());
            panel.weather.loading = true;
            assert!(render(&mut panel, &theme, size).is_some());
            // Clima sin pronóstico.
            let mut bare = sample_weather("Sin días", now_unix());
            bare.daily.clear();
            bare.temp_c = f64::NAN;
            bare.feels_like_c = f64::INFINITY;
            bare.humidity = f64::NAN;
            bare.wind_kmh = f64::NAN;
            panel.weather = WeatherState {
                data: Some(bare),
                ..WeatherState::default()
            };
            assert!(render(&mut panel, &theme, size).is_some());
            // Clima en edición de ciudad.
            panel.weather = WeatherState {
                data: Some(sample_weather("Edit", now_unix())),
                ..WeatherState::default()
            };
            panel.begin_city_edit();
            assert!(render(&mut panel, &theme, size).is_some());
            panel.cancel_city_edit();
        }
    }
}

#[test]
fn render_cronometro_recordatorios_y_accesos_en_varios_tamanos() {
    let path = temp_data("render-cards");
    let mut panel = ExtrasPanel::new(path, all_off());
    panel.set_weather_fetcher(|_| Err("sin red".into()));
    panel.apply_config(&only("all"));
    panel.stop_weather();
    panel.weather.data = Some(sample_weather("Todo", now_unix()));
    panel.stopwatch_mut().start();
    sleep(Duration::from_millis(5));
    panel.stopwatch_mut().lap();
    panel.stopwatch_mut().pause();
    panel.reminders.push(Reminder {
        text: "Prueba".into(),
        deadline_unix: now_unix() + 600,
    });
    panel.alert_banner = Some("Recordatorio: Prueba".into());
    panel.shortcuts.push(Shortcut {
        name: "Ejemplo".into(),
        target: "https://example.com".into(),
    });
    panel.open_shortcut_form(None);
    panel.lap_scroll_test_hook();
    for size in [CANVAS, CANVAS_SHORT, (460.0, 280.0), (700.0, 324.0)] {
        for theme in [Theme::dark(), Theme::light()] {
            assert!(render(&mut panel, &theme, size).is_some(), "{size:?}");
        }
    }
    // Scroll al final y repintar.
    panel.scroll_to(panel.max_scroll());
    for theme in [Theme::dark(), Theme::light()] {
        assert!(render(&mut panel, &theme, CANVAS).is_some());
    }
    // Tamaños degenerados: no entra en pánico.
    for size in [(0.0, 0.0), (80.0, 60.0), (628.0, 0.0)] {
        render(&mut panel, &Theme::dark(), size);
    }
}

impl ExtrasPanel {
    fn lap_scroll_test_hook(&mut self) {
        // Fuerza el scroll de vueltas a un valor válido tras pintar.
        self.stopwatch_scroll = 0.0;
    }
}

#[test]
fn mouse_move_resalta_controles_y_se_limpia() {
    let path = temp_data("hover");
    let mut panel = ExtrasPanel::new(path, only("shutdown"));
    render(&mut panel, &Theme::dark(), CANVAS);
    let rect = hit_rect(&panel, SHUTDOWN_START, 0).unwrap();
    assert!(panel.mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    assert_eq!(panel.hover, Some((SHUTDOWN_START, 0)));
    assert!(!panel.mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    assert!(panel.mouse_move(2.0, 2.0));
    assert_eq!(panel.hover, None);
    // Clic: la región de clic coincide con la del HitMap del pintor.
    let map = render(&mut panel, &Theme::dark(), CANVAS).unwrap();
    let region = map
        .hit_region(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        .expect("región en HitMap");
    assert_eq!(region.id, SHUTDOWN_START);
}

#[test]
fn teclado_sin_foco_no_consume_teclas_ajenas() {
    let path = temp_data("keys");
    let mut panel = ExtrasPanel::new(path, all_off());
    assert!(!panel.is_typing());
    assert!(!panel.key(0x41, false, false));
    assert!(!panel.char_input('a'));
    assert!(!panel.paste("nada"));
    assert!(panel.copy().is_none());
    assert!(!panel.wheel(120));
    panel.set_blink(false);
    panel.set_blink(true);
    // draw() (modo ventana) limpia el fondo y dibuja sin pánico.
    for theme in [Theme::dark(), Theme::light()] {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use dux_ui::paint_target;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Ok(target) = BitmapTarget::new(CANVAS.0 as u32, CANVAS.1 as u32) else {
            continue;
        };
        let Ok(dwrite) = dwrite_factory() else {
            continue;
        };
        let _ = target.draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                panel.draw(painter, &theme, CANVAS)
            })
        });
    }
    assert!(render(&mut panel, &Theme::dark(), CANVAS).is_some());
}

/// Capturas manuales en `capturas-extras-r16/`:
/// `cargo test -p dux-utilities captura_extras -- --ignored`.
#[test]
#[ignore = "genera capturas PNG en capturas-extras-r16"]
fn captura_extras() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use dux_ui::pill::{Shape, ShellView, TabId, draw_shell};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let out_dir = PathBuf::from(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-extras-r16");
    std::fs::create_dir_all(&out_dir).expect("crear carpeta de capturas");

    let save =
        |name: &str, theme: &Theme, size: (f32, f32), panel: &mut ExtrasPanel, island: bool| {
            let scale = 2.0_f32;
            let target = BitmapTarget::new(
                (size.0 * scale).round() as u32,
                (size.1 * scale).round() as u32,
            )
            .expect("bitmap");
            let dwrite = dwrite_factory().expect("DirectWrite");
            target
                .draw(|rt| {
                    paint_target(rt, &dwrite, scale, |painter| {
                        painter.clear(theme.window);
                        if island {
                            let shape = Shape::for_tab(TabId::Extras);
                            let mut shell = ShellView::new(TabId::Extras);
                            shell.title = "Varios";
                            shell.title_anim = 1.0;
                            let accent = theme.with_accent(TabId::Extras.accent(theme.is_light));
                            let area = draw_shell(painter, &accent, shape, &shell)?;
                            if area.w > 0.0 && area.h > 0.0 {
                                painter.push_clip(area);
                                let result = painter.with_translate(area.x, area.y, |painter| {
                                    panel.draw_embedded(painter, &accent, (area.w, area.h))
                                });
                                painter.pop_clip();
                                result?;
                            }
                            Ok(())
                        } else {
                            panel.draw_embedded(painter, theme, size)
                        }
                    })
                })
                .expect("dibujo de captura");
            target.save_png(&out_dir.join(name)).expect("guardar PNG");
        };

    let demo_data = |city: &str, code: u8| -> WeatherData {
        let mut data = sample_weather(city, now_unix());
        data.code = code;
        data.daily = vec![
            DailyForecast {
                date: "2026-12-26".into(),
                code,
                max_c: 26.0,
                min_c: 17.0,
            },
            DailyForecast {
                date: "2026-12-27".into(),
                code: 61,
                max_c: 24.0,
                min_c: 16.0,
            },
            DailyForecast {
                date: "2026-12-28".into(),
                code: 3,
                max_c: 22.0,
                min_c: 15.0,
            },
            DailyForecast {
                date: "2026-12-29".into(),
                code: 0,
                max_c: 25.0,
                min_c: 16.0,
            },
        ];
        data
    };

    let island = (660.0, 398.0);
    let island_short = (660.0, 368.0);
    // Las capturas nunca ejecutan `shutdown.exe` real: ejecutor falso que siempre acierta.
    struct CaptureRunner;
    impl crate::shutdown::ShutdownRunner for CaptureRunner {
        fn run(&self, _args: &[&str]) -> std::result::Result<(), String> {
            Ok(())
        }
    }
    let base_panel = |name: &str, config: ExtrasConfig| -> ExtrasPanel {
        let path = temp_data(name);
        let mut panel = ExtrasPanel::new(path, all_off());
        panel.set_shutdown_runner(Arc::new(CaptureRunner));
        panel.set_weather_fetcher(|_| Err("sin red".into()));
        panel.apply_config(&config);
        panel.stop_weather();
        panel
    };

    // 1) Varios con clima + apagado inactivo y resto (oscuro y claro, isla completa).
    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        for (size, tag) in [(island, ""), (island_short, "-compacto")] {
            let mut panel = base_panel(&format!("captura-base-{suffix}{tag}"), only("all"));
            panel.weather.data = Some(demo_data("Piura", 2));
            panel.shortcuts.push(Shortcut {
                name: "DUX Web".into(),
                target: "https://example.com".into(),
            });
            panel.reminders.push(Reminder {
                text: "Sacar la ropa".into(),
                deadline_unix: now_unix() + 900,
            });
            panel.stopwatch_mut().start();
            sleep(Duration::from_millis(12));
            panel.stopwatch_mut().pause();
            let file = format!("varios{tag}-{suffix}.png");
            save(&file, &theme, size, &mut panel, true);
            // Mismas dos capturas con datos de clima variados para la primera tarjeta.
            if tag.is_empty() {
                panel.weather.data = Some(demo_data("Madrid", 2));
                save(
                    &format!("varios-clima-activo-{suffix}.png"),
                    &theme,
                    size,
                    &mut panel,
                    true,
                );
            }
        }
    }

    // 2) Temporizador activo (cuenta atrás) con clima.
    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let mut panel = base_panel(&format!("captura-shutdown-{suffix}"), only("all"));
        panel.weather.data = Some(demo_data("Piura", 61));
        panel.shutdown_mut().set_selected(3900);
        let _ = panel.shutdown_mut().arm(3900, now_unix());
        panel.shutdown_mut().tick(now_unix() + 1200);
        // Desplaza hasta la tarjeta del temporizador (clima 154 + huecos).
        render(&mut panel, &theme, (628.0, 324.0));
        panel.scroll_to(180.0);
        save(
            &format!("varios-temporizador-{suffix}.png"),
            &theme,
            island,
            &mut panel,
            true,
        );
    }

    // 3) Sin clima: solo el resto de widgets visibles (empezando por apagado).
    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let mut config = only("all");
        config.weather_enabled = false;
        let mut panel = base_panel(&format!("captura-sin-clima-{suffix}"), config);
        save(
            &format!("varios-sin-clima-{suffix}.png"),
            &theme,
            island,
            &mut panel,
            true,
        );
    }

    // 4) Clima en edición de ciudad manual y clima con error.
    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let mut config = only("all");
        config.weather_city = "Madrid".into();
        let mut panel = base_panel(&format!("captura-city-{suffix}"), config);
        panel.weather.data = Some(demo_data("Madrid", 3));
        panel.begin_city_edit();
        if let Some(field) = &mut panel.city_field {
            field.edit.set_text("Piura");
        }
        save(
            &format!("varios-ciudad-editar-{suffix}.png"),
            &theme,
            island,
            &mut panel,
            true,
        );
        panel.cancel_city_edit();
        panel.weather = WeatherState::default();
        panel.weather.error = Some("sin conexión".into());
        save(
            &format!("varios-clima-error-{suffix}.png"),
            &theme,
            island,
            &mut panel,
            true,
        );
    }

    // 5) Sin ningún widget activo.
    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let mut panel = base_panel(&format!("captura-empty-{suffix}"), all_off());
        save(
            &format!("varios-sin-widgets-{suffix}.png"),
            &theme,
            island,
            &mut panel,
            true,
        );
    }

    // 6) Scroll abajo del todo con todos los widgets.
    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let mut panel = base_panel(&format!("captura-bottom-{suffix}"), only("all"));
        panel.weather.data = Some(demo_data("Piura", 80));
        panel.shortcuts.push(Shortcut {
            name: "DUX Web".into(),
            target: "https://example.com".into(),
        });
        panel.shortcuts.push(Shortcut {
            name: "Calculadora".into(),
            target: "calc.exe".into(),
        });
        panel.reminders.push(Reminder {
            text: "Sacar la ropa".into(),
            deadline_unix: now_unix() + 900,
        });
        panel.alert_banner = Some("Recordatorio: Sacar la ropa".into());
        panel.stopwatch_mut().start();
        sleep(Duration::from_millis(15));
        for _ in 0..4 {
            panel.stopwatch_mut().lap();
            sleep(Duration::from_millis(8));
        }
        panel.stopwatch_mut().pause();
        render(&mut panel, &theme, (628.0, 324.0));
        panel.scroll_to(panel.max_scroll());
        save(
            &format!("varios-scroll-abajo-{suffix}.png"),
            &theme,
            island,
            &mut panel,
            true,
        );
        save(
            &format!("varios-panel-scroll-abajo-{suffix}.png"),
            &theme,
            (628.0, 324.0),
            &mut panel,
            false,
        );
    }
}

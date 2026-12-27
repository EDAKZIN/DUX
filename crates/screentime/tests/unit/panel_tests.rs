use super::*;
use crate::sampler::{Sample, Sampler};
use crate::tracker::{DEFAULT_IDLE_THRESHOLD_SECS, Tracker};

fn day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("fecha valida")
}

struct IdleSampler;

impl Sampler for IdleSampler {
    fn sample(&self) -> Sample {
        Sample {
            app: None,
            idle_secs: 0,
            background: Vec::new(),
            display_required: false,
        }
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-screentime-panel-{name}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn test_service(name: &str, enabled: bool) -> (Arc<ScreenTimeService>, std::path::PathBuf) {
    let dir = temp_dir(name);
    let service = Arc::new(ScreenTimeService::with_sampler(
        dir.join("screentime.json"),
        enabled,
        Box::new(IdleSampler),
        Duration::from_millis(50),
        Duration::from_millis(50),
    ));
    (service, dir)
}

/// Pinta el panel en un bitmap Direct2D y devuelve las regiones registradas.
fn render_hits(
    panel: &mut ScreenTimePanel,
    theme: &Theme,
    size: (f32, f32),
    embedded: bool,
) -> Option<Vec<Region>> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(size.0 as u32, size.1 as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    let hits = target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                if embedded {
                    panel.draw_embedded(painter, theme, size)
                } else {
                    panel.draw(painter, theme, size)
                }
            })
        })
        .ok()?;
    Some(hits.regions().to_vec())
}

fn apps_fixture(count: usize) -> Vec<AppUsage> {
    (0..count)
        .map(|index| {
            let key = match index {
                0 => "chrome".to_string(),
                1 => "spotify".to_string(),
                2 => "code".to_string(),
                3 => "explorer".to_string(),
                _ => format!("app{index:02}"),
            };
            AppUsage {
                app: key,
                front_secs: 4000u64.saturating_sub(index as u64 * 55).max(5),
                background_secs: 0,
            }
        })
        .collect()
}

fn set_synthetic_view(panel: &mut ScreenTimePanel, apps: Vec<AppUsage>, idle: u64) {
    let front_total: u64 = apps
        .iter()
        .map(|app| app.front_secs)
        .fold(0, u64::saturating_add);
    panel.view = DayView {
        total_secs: front_total.saturating_sub(front_total / 4),
        idle_secs: idle,
        apps,
    };
    panel.last_refresh = Some(Instant::now());
}

#[test]
fn vista_ordenada_con_todas_las_apps() {
    let today = day(2026, 12, 24);
    let yesterday = day(2026, 12, 23);
    let mut tracker = Tracker::new(yesterday, true);
    let at_yesterday = yesterday.and_hms_opt(18, 0, 0).expect("hora valida");
    tracker.record(
        at_yesterday,
        Some("chrome.exe"),
        &[],
        120,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.record(
        at_yesterday,
        Some("Code.EXE"),
        &[],
        300,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.record(
        at_yesterday,
        Some("chrome"),
        &[],
        30,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // Inactivo: no suma a ninguna app.
    tracker.record(
        at_yesterday,
        Some("chrome"),
        &[],
        45,
        120,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.roll_to(today);
    let at_today = today.and_hms_opt(10, 0, 0).expect("hora valida");
    for index in 0..12u64 {
        let app = format!("app{index:02}");
        tracker.record(
            at_today,
            Some(&app),
            &[],
            10 + index,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
    }
    tracker.record(
        at_today,
        Some("chrome"),
        &[],
        500,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // App de fondo: suma en el mismo intervalo que el primer plano.
    tracker.record(
        at_today,
        Some("code"),
        &["spotify.exe".to_string()],
        20,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );

    let today_view = DayView::from_summary(tracker.summary(today).as_ref());
    assert_eq!(
        today_view.apps.len(),
        15,
        "se conservan todas las apps del dia (12 appXX + chrome + code + spotify)"
    );
    let by_name = |app: &str| {
        today_view
            .apps
            .iter()
            .find(|item| item.app == app)
            .expect("app en la vista")
    };
    // El primer plano va primero y las apps solo de fondo quedan al final.
    assert_eq!(
        today_view.apps[0],
        AppUsage {
            app: "chrome".to_string(),
            front_secs: 500,
            background_secs: 0,
        }
    );
    assert_eq!(today_view.apps[1].app, "app11");
    assert_eq!(today_view.apps[1].front_secs, 21);
    assert_eq!(today_view.apps[2].app, "app10");
    assert_eq!(today_view.apps[3].app, "code");
    assert_eq!(today_view.apps[4].app, "app09");
    assert_eq!(today_view.apps[13].app, "app00");
    assert_eq!(today_view.apps[14].app, "spotify");
    assert_eq!(
        by_name("code"),
        &AppUsage {
            app: "code".to_string(),
            front_secs: 20,
            background_secs: 0,
        }
    );
    assert_eq!(
        by_name("spotify"),
        &AppUsage {
            app: "spotify".to_string(),
            front_secs: 0,
            background_secs: 20,
        }
    );
    assert_eq!(today_view.total_secs, 706, "reloj activo: 500 + 186 + 20");
    assert_eq!(
        today_view.front_total_secs(),
        706,
        "el primer plano suma el reloj activo"
    );
    assert_eq!(
        today_view.background_total_secs(),
        20,
        "solo Spotify tuvo tiempo en segundo plano"
    );
    assert_eq!(today_view.idle_secs, 0);
    assert!(!today_view.is_empty());
    assert_eq!(today_view.max_secs(), 500);

    let yesterday_view = DayView::from_summary(tracker.summary(yesterday).as_ref());
    assert_eq!(
        yesterday_view.apps,
        vec![
            AppUsage {
                app: "code".to_string(),
                front_secs: 300,
                background_secs: 0,
            },
            AppUsage {
                app: "chrome".to_string(),
                front_secs: 150,
                background_secs: 0,
            },
        ]
    );
    assert_eq!(yesterday_view.total_secs, 450);
    assert_eq!(yesterday_view.idle_secs, 45);
    assert_eq!(yesterday_view.background_total_secs(), 0);

    // Un día sin datos deja la vista vacía.
    let empty_view = DayView::from_summary(tracker.summary(day(2026, 12, 20)).as_ref());
    assert!(empty_view.is_empty());
    assert!(empty_view.apps.is_empty());
    assert_eq!(empty_view.max_secs(), 0);
    assert_eq!(empty_view.front_total_secs(), 0);
    assert_eq!(empty_view.background_total_secs(), 0);
}

#[test]
fn texto_de_segundo_plano() {
    assert!(background_extra(0).is_empty());
    let text = background_extra(900);
    assert!(text.starts_with('+'), "empieza por +: {text}");
    assert!(text.contains("15"), "incluye la duracion: {text}");
    assert!(
        text.contains("segundo plano") || text.contains("background"),
        "explica que es segundo plano: {text}"
    );
}

#[test]
fn dibuja_primer_y_segundo_plano_sin_solapes() {
    let (service, dir) = test_service("fondo-fila", true);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    let apps = vec![
        AppUsage {
            app: "chrome".to_string(),
            front_secs: 3600,
            background_secs: 0,
        },
        AppUsage {
            app: "spotify".to_string(),
            front_secs: 900,
            background_secs: 2700,
        },
        AppUsage {
            app: "discord".to_string(),
            front_secs: 300,
            background_secs: 600,
        },
        // App que solo estuvo en segundo plano: cifra atenuada y linea de fondo.
        AppUsage {
            app: "telegram".to_string(),
            front_secs: 0,
            background_secs: 1800,
        },
    ];
    set_synthetic_view(&mut panel, apps, 420);
    for theme in [Theme::dark(), Theme::light()] {
        for (size, embedded) in [((528.0, 244.0), true), ((820.0, 620.0), false)] {
            let regions = render_hits(&mut panel, &theme, size, embedded);
            assert!(
                regions.is_some(),
                "el dibujo con apps de fondo no debe fallar ({embedded})"
            );
        }
    }
    // Las apps solo de fondo van al final y la de mayor primer plano abre la lista.
    assert_eq!(panel.view().apps[0].app, "chrome");
    assert_eq!(panel.view().apps[3].app, "telegram");
    assert_eq!(panel.view().front_total_secs(), 4800);
    assert_eq!(panel.view().background_total_secs(), 5100);

    drop(panel);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn fechas_etiquetas_y_nombres() {
    let today = day(2026, 12, 24);
    assert_eq!(day_date(today, 0), today);
    assert_eq!(day_date(today, 1), day(2026, 12, 23));
    assert_eq!(day_date(today, 6), day(2026, 12, 18));
    assert_eq!(day_date(today, 99), day(2026, 12, 18));
    assert_eq!(day_date(day(2026, 1, 2), 2), day(2025, 12, 31));
    assert_eq!(day_label(today, 0), tr("screentime.today", "Hoy"));
    assert_eq!(day_label(today, 1), "23/12");
    assert_eq!(day_label(today, 6), "18/12");
    assert_eq!(day_label(day(2026, 1, 2), 2), "31/12");

    // Chips con día de la semana abreviado y subtítulo con la fecha del día.
    assert_eq!(day_chip_label(today, 0), tr("screentime.today", "Hoy"));
    let yesterday_chip = day_chip_label(today, 1);
    assert!(yesterday_chip.ends_with(" 23"), "{yesterday_chip}");
    let subtitle_today = day_subtitle(today, 0);
    assert!(subtitle_today.starts_with(&tr("screentime.today", "Hoy")));
    assert!(subtitle_today.ends_with(" 24 dic"), "{subtitle_today}");
    assert!(day_subtitle(today, 1).ends_with(" 23 dic"));
    // Cambio de año: el subtítulo de un día de otro año incluye el año.
    let new_year = day(2026, 1, 2);
    assert!(day_subtitle(new_year, 2).ends_with(" 2025"));

    assert_eq!(display_app_name("chrome"), "Google Chrome");
    assert_eq!(display_app_name("spotify"), "Spotify");
    assert_eq!(display_app_name("code"), "Visual Studio Code");
    assert_eq!(display_app_name("appdesconocida"), "Appdesconocida");
    assert_eq!(display_app_name("Çedilla"), "Çedilla");
    assert_eq!(
        display_app_name("microsoft.zunemusic"),
        tr("screentime.app.media_player", "Reproductor multimedia")
    );
    // Apps de la Tienda (UWP): nombre visible a partir del proceso real.
    assert_eq!(
        display_app_name("calculatorapp"),
        tr("screentime.app.calculator", "Calculadora")
    );
    assert_eq!(
        display_app_name("systemsettings"),
        tr("screentime.app.settings", "Configuración")
    );
    assert_eq!(
        display_app_name("photos"),
        tr("screentime.app.photos", "Fotos")
    );
    assert_eq!(display_app_name("winstore.app"), "Microsoft Store");
    assert_eq!(
        display_app_name("  "),
        tr("screentime.unknown_app", "Desconocida")
    );
}

#[test]
fn fraccion_de_barra_y_porcentajes() {
    assert_eq!(bar_fraction(0, 0), 0.0);
    assert_eq!(bar_fraction(60, 0), 0.0);
    assert_eq!(bar_fraction(60, 120), 0.5);
    assert_eq!(bar_fraction(120, 120), 1.0);
    assert_eq!(bar_fraction(200, 120), 1.0);

    assert_eq!(app_percent(0, 100), 0);
    assert_eq!(app_percent(50, 0), 0);
    assert_eq!(app_percent(50, 100), 50);
    assert_eq!(app_percent(1, 3), 33);
    assert_eq!(app_percent(2, 3), 67);
    assert_eq!(app_percent(100, 100), 100);
    assert_eq!(app_percent(150, 100), 100);
    assert_eq!(format_percent(50, 100), "50%");
    assert_eq!(format_percent(1, 1000), "<1%");
    assert_eq!(format_percent(0, 100), "0%");
    assert_eq!(format_percent(10, 0), "0%");
}

#[test]
fn formato_de_duraciones_es_y_en() {
    assert_eq!(format_duration_in(0, false), "0 min");
    assert_eq!(format_duration_in(0, true), "0m");
    assert_eq!(format_duration_in(30, false), "30 s");
    assert_eq!(format_duration_in(30, true), "30s");
    assert_eq!(format_duration_in(60, false), "1 min");
    assert_eq!(format_duration_in(60, true), "1m");
    assert_eq!(format_duration_in(2700, false), "45 min");
    assert_eq!(format_duration_in(2700, true), "45m");
    assert_eq!(format_duration_in(3600, false), "1 h");
    assert_eq!(format_duration_in(3600, true), "1h");
    assert_eq!(format_duration_in(3900, false), "1 h 5 min");
    assert_eq!(format_duration_in(3900, true), "1h 5m");
    assert_eq!(format_duration_in(8100, false), "2 h 15 min");
    assert_eq!(format_duration_in(8100, true), "2h 15m");
    assert_eq!(format_duration_in(12240, false), "3 h 24 min");
    assert_eq!(format_duration_in(12240, true), "3h 24m");
}

#[test]
fn paleta_por_ranking_rota_por_aplicacion() {
    let dark = Theme::dark();
    let light = Theme::light();
    for index in 0..APP_COLORS_DARK.len() {
        assert_eq!(app_color(index, &dark), APP_COLORS_DARK[index]);
        assert_eq!(app_color(index, &light), APP_COLORS_LIGHT[index]);
        assert_ne!(APP_COLORS_DARK[index], APP_COLORS_LIGHT[index]);
    }
    assert_eq!(app_color(10, &dark), APP_COLORS_DARK[0]);
    assert_eq!(app_color(12, &light), APP_COLORS_LIGHT[2]);
    // El top 10 del día recibe diez colores distintos para las barras y la pila.
    let mut top: Vec<Rgba> = (0..APP_COLORS_DARK.len())
        .map(|index| app_color(index, &dark))
        .collect();
    top.sort_by_key(|color| (color.0, color.1, color.2));
    top.dedup();
    assert_eq!(top.len(), APP_COLORS_DARK.len());
}

#[test]
fn dibujo_embebido_y_ventana_registran_chips() {
    let (service, dir) = test_service("dibujo", true);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    set_synthetic_view(&mut panel, apps_fixture(30), 1800);

    let dark = Theme::dark();
    let embedded = render_hits(&mut panel, &dark, (528.0, 244.0), true);
    if let Some(regions) = embedded {
        let days: Vec<u64> = regions
            .iter()
            .filter(|region| region.id == DAY)
            .map(|region| region.extra)
            .collect();
        assert_eq!(days, (0..u64::from(DAYS)).collect::<Vec<_>>());
        // El clic en el chip de ayer selecciona ese día.
        let chip = regions
            .iter()
            .find(|region| region.id == DAY && region.extra == 1)
            .expect("chip de ayer");
        let cx = chip.rect.x + chip.rect.w / 2.0;
        let cy = chip.rect.y + chip.rect.h / 2.0;
        assert_eq!(panel.click(cx, cy), None);
        assert_eq!(panel.selected_offset(), 1);

        let window = render_hits(&mut panel, &dark, (820.0, 620.0), false);
        let regions = window.expect("ventana dibujada");
        assert_eq!(
            regions.iter().filter(|region| region.id == DAY).count(),
            DAYS as usize
        );
        // Tema claro: también dibuja sin error.
        let light = Theme::light();
        panel.select_day(0);
        assert!(render_hits(&mut panel, &light, (528.0, 244.0), true).is_some());
    }

    drop(panel);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lista_con_scroll_rueda_y_barra() {
    let (service, dir) = test_service("scroll", true);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    set_synthetic_view(&mut panel, apps_fixture(40), 900);
    let dark = Theme::dark();

    let Some(regions) = render_hits(&mut panel, &dark, (528.0, 244.0), true) else {
        drop(panel);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    };
    let max = panel.scroll_max();
    assert!(max > 0.0, "con 40 apps debe haber desbordamiento");
    assert_eq!(panel.scroll_offset(), 0.0);
    assert_eq!(panel.scroll_fraction(), 0.0);

    // Rueda hacia abajo: baja tres filas y devuelve true.
    assert!(panel.wheel(-120));
    assert!(panel.scroll_offset() > 0.0);
    assert!(panel.scroll_offset() < max);
    let after_one = panel.scroll_offset();
    assert!(panel.scroll_fraction() > 0.0 && panel.scroll_fraction() < 1.0);
    assert!(panel.wheel(-120));
    assert!(panel.scroll_offset() > after_one);

    // Bajar más allá del final se limita al máximo; luego ya no cambia.
    assert!(panel.wheel(-100_000));
    assert_eq!(panel.scroll_offset(), max);
    assert_eq!(panel.scroll_fraction(), 1.0);
    assert!(!panel.wheel(-120));
    assert_eq!(panel.scroll_offset(), max);

    // Subir hasta arriba: se limita a 0 y luego no cambia.
    assert!(panel.wheel(100_000));
    assert_eq!(panel.scroll_offset(), 0.0);
    assert!(!panel.wheel(120));
    assert!(!panel.wheel(0));

    // Teclado: flecha abajo y Fin/Inicio también desplazan la lista.
    assert!(panel.key(0x28, false, false));
    assert!(panel.scroll_offset() > 0.0);
    assert!(panel.key(0x23, false, false));
    assert_eq!(panel.scroll_offset(), max);
    assert!(!panel.key(0x23, false, false));
    assert!(panel.key(0x24, false, false));
    assert_eq!(panel.scroll_offset(), 0.0);
    assert!(!panel.key(0x41, false, false));

    // Al cambiar de día el scroll vuelve al principio.
    assert!(panel.wheel(-120));
    let chip = regions
        .iter()
        .find(|region| region.id == DAY && region.extra == 2)
        .expect("chip de hace dos dias");
    let _ = panel.click(chip.rect.x + 2.0, chip.rect.y + 2.0);
    assert_eq!(panel.selected_offset(), 2);
    assert_eq!(panel.scroll_offset(), 0.0);

    // Con pocas apps no hay scroll, la rueda no consume el evento y la fracción es 0.
    set_synthetic_view(&mut panel, apps_fixture(2), 0);
    let _ = render_hits(&mut panel, &dark, (528.0, 244.0), true);
    assert_eq!(panel.scroll_max(), 0.0);
    assert_eq!(panel.scroll_fraction(), 0.0);
    assert!(!panel.wheel(-120));

    // En ventana el desbordamiento también funciona.
    set_synthetic_view(&mut panel, apps_fixture(30), 600);
    let _ = render_hits(&mut panel, &dark, (820.0, 620.0), false);
    assert!(panel.scroll_max() > 0.0);
    assert!(panel.wheel(-120));
    assert!(panel.scroll_offset() > 0.0);

    drop(panel);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn hover_de_chips_y_filas() {
    let (service, dir) = test_service("hover", true);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    set_synthetic_view(&mut panel, apps_fixture(20), 0);
    let dark = Theme::dark();
    let Some(regions) = render_hits(&mut panel, &dark, (528.0, 244.0), true) else {
        drop(panel);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    };
    let chip = regions
        .iter()
        .find(|region| region.id == DAY && region.extra == 3)
        .expect("chip");
    panel.mouse_move(chip.rect.x + 4.0, chip.rect.y + 4.0);
    assert_eq!(panel.hover_day, Some(3));
    assert_eq!(panel.hover_row, None);
    // Fuera de chips y de la lista no hay hover.
    panel.mouse_move(2.0, 2.0);
    assert_eq!(panel.hover_day, None);
    assert_eq!(panel.hover_row, None);
    // En la primera fila visible el hover apunta al índice 0.
    let rows = panel.layout.rows;
    panel.mouse_move(rows.x + 40.0, rows.y + 4.0);
    assert_eq!(panel.hover_day, None);
    assert_eq!(panel.hover_row, Some(0));
    // Tras bajar una página, el hover bajo el mismo punto apunta a otra fila.
    assert!(panel.wheel(-120));
    assert_eq!(panel.hover_row, None);
    panel.mouse_move(rows.x + 40.0, rows.y + 4.0);
    assert!(panel.hover_row.is_some_and(|index| index > 0));

    drop(panel);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn estados_vacio_y_desactivado() {
    let (service, dir) = test_service("estados", true);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    set_synthetic_view(&mut panel, Vec::new(), 0);
    let dark = Theme::dark();
    let regions =
        render_hits(&mut panel, &dark, (528.0, 244.0), true).expect("estado vacio dibujado");
    // El estado vacío conserva los chips para poder cambiar de día.
    assert_eq!(
        regions.iter().filter(|region| region.id == DAY).count(),
        DAYS as usize
    );
    assert!(!panel.wheel(-120));

    // Día anterior sin actividad: también vacío y con chips.
    panel.select_day(1);
    assert!(panel.view().is_empty());
    assert!(render_hits(&mut panel, &dark, (528.0, 244.0), true).is_some());

    // Servicio desactivado: aviso sin chips ni acciones.
    let (off_service, off_dir) = test_service("desactivado", false);
    let mut off_panel = ScreenTimePanel::new(Arc::clone(&off_service));
    assert!(!off_panel.service().is_enabled());
    let regions = render_hits(&mut off_panel, &dark, (528.0, 244.0), true)
        .expect("estado desactivado dibujado");
    assert!(regions.is_empty());
    assert!(!off_panel.wheel(-120));
    assert!(!off_panel.key(0x28, false, false));
    assert_eq!(off_panel.click(20.0, 20.0), None);
    assert!(render_hits(&mut off_panel, &dark, (820.0, 620.0), false).is_some());

    drop(panel);
    drop(off_panel);
    drop(off_service);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&off_dir).unwrap();
}

#[test]
fn panel_comparte_y_devuelve_el_servicio() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ScreenTimeService>();

    let (service, dir) = test_service("servicio", true);
    assert_eq!(Arc::strong_count(&service), 1);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    assert_eq!(Arc::strong_count(&service), 2);
    assert_eq!(panel.selected_offset(), 0);
    assert!(panel.view().is_empty());
    panel.select_day(99);
    assert_eq!(panel.selected_offset(), DAYS - 1);
    panel.select_day(0);
    assert!(panel.wants_ticks());
    assert!(!panel.is_typing());
    panel.tick();
    assert!(!panel.key(0x41, false, false));
    assert!(!panel.char_input('a'));
    assert!(!panel.wheel(-120));
    assert!(!panel.paste("x"));
    assert_eq!(panel.copy(), None);
    assert_eq!(panel.click(5.0, 5.0), None);
    assert_eq!(panel.scroll_offset(), 0.0);
    assert_eq!(panel.scroll_max(), 0.0);
    assert_eq!(panel.scroll_fraction(), 0.0);
    let returned = panel.into_service();
    assert_eq!(Arc::strong_count(&service), 2);
    drop(returned);
    assert_eq!(Arc::strong_count(&service), 1);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Genera capturas del panel con iconos reales y una hoja de contactos en
/// `capturas-screentime-r19/`:
/// `cargo test -p dux-screentime snapshot_iconos_tiempo_pantalla -- --ignored --nocapture`.
#[test]
#[ignore]
fn snapshot_iconos_tiempo_pantalla() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // Spotify y Edge encabezan la lista para que la captura embebida muestre la línea de
    // segundo plano junto a la cifra y la barra de primer plano.
    let keys = [
        "spotify",
        "msedge",
        "explorer",
        "notepad",
        "chrome",
        "code",
        "calculator",
        "settings",
        "photos",
        "windowsterminal",
        "store",
        "taskmgr",
    ];
    // Spotify y Edge reproducen audio en segundo plano: la fila enseña la línea de fondo.
    let apps: Vec<AppUsage> = keys
        .iter()
        .enumerate()
        .map(|(index, key)| {
            let background_secs = match *key {
                "spotify" => 900,
                "msedge" => 600,
                _ => 0,
            };
            AppUsage {
                app: (*key).to_string(),
                front_secs: 3600u64.saturating_sub(index as u64 * 240).max(120),
                background_secs,
            }
        })
        .collect();
    let (service, dir) = test_service("snapshot-iconos", true);
    let mut panel = ScreenTimePanel::new(Arc::clone(&service));
    set_synthetic_view(&mut panel, apps, 600);
    let icons_file = panel.icons_file();
    panel.icons.scan(
        &icons_file,
        panel.view.apps.iter().map(|item| item.app.as_str()),
    );

    let out_dir = std::path::Path::new(
        r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-screentime-r19",
    );
    std::fs::create_dir_all(out_dir).expect("carpeta de capturas");
    let dwrite = dwrite_factory().expect("dwrite");

    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let embedded = BitmapTarget::new(528, 244).expect("bitmap");
        embedded
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    // En la isla el panel va sobre el vidrio del overlay; se pinta un fondo
                    // equivalente para que la captura sea legible.
                    painter.clear(theme.window);
                    panel.draw_embedded(painter, &theme, (528.0, 244.0))
                })
            })
            .expect("dibujo embebido");
        embedded
            .save_png(&out_dir.join(format!("panel-embebido-{name}.png")))
            .expect("guardar png");

        let window = BitmapTarget::new(820, 620).expect("bitmap");
        window
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    panel.draw(painter, &theme, (820.0, 620.0))
                })
            })
            .expect("dibujo ventana");
        window
            .save_png(&out_dir.join(format!("panel-ventana-{name}.png")))
            .expect("guardar png");
    }

    let cols = 4usize;
    let rows = keys.len().div_ceil(cols);
    let cell_w = 170.0f32;
    let cell_h = 120.0f32;
    let (width, height) = (cols as f32 * cell_w, rows as f32 * cell_h + 20.0);
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        let target = BitmapTarget::new(width as u32, height as u32).expect("bitmap");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(Rect::new(0.0, 0.0, width, height), 0.0, theme.window)?;
                    for (index, key) in keys.iter().enumerate() {
                        let col = index % cols;
                        let row = index / cols;
                        let x = col as f32 * cell_w;
                        let y = 14.0 + row as f32 * cell_h;
                        let icon_rect = Rect::new(x + (cell_w - 56.0) / 2.0, y, 56.0, 56.0);
                        let png = panel.icons.icon(key);
                        let bytes = png.map_or(0, |bytes| bytes.len());
                        let drawn =
                            png.is_some_and(|bytes| painter.image(icon_rect, 14.0, bytes).is_ok());
                        if !drawn {
                            painter.rounded_rect(icon_rect, 14.0, theme.accent_soft)?;
                            let initial = key
                                .chars()
                                .next()
                                .map(|ch| ch.to_uppercase().collect::<String>())
                                .unwrap_or_default();
                            painter.text(
                                &initial,
                                icon_rect,
                                TextStyle::new(26.0, 700, theme.accent, Align::Center),
                            )?;
                        }
                        painter.text(
                            key,
                            Rect::new(x, y + 64.0, cell_w, 18.0),
                            TextStyle::new(12.0, 600, theme.text, Align::Center),
                        )?;
                        painter.text(
                            &format!("{bytes} B"),
                            Rect::new(x, y + 82.0, cell_w, 16.0),
                            TextStyle::new(10.0, 400, theme.muted, Align::Center),
                        )?;
                    }
                    Ok(())
                })
            })
            .expect("dibujo hoja de contactos");
        target
            .save_png(&out_dir.join(format!("hoja-contactos-{name}.png")))
            .expect("guardar png");
    }

    drop(panel);
    drop(service);
    let _ = std::fs::remove_dir_all(&dir);
}

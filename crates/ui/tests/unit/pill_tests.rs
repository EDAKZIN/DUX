use super::*;
use crate::{HitMap, Region};

#[test]
fn formas_base() {
    assert_eq!(Shape::COLLAPSED.width, 150.0);
    assert_eq!(Shape::COLLAPSED.height, 38.0);
    assert_eq!(Shape::COLLAPSED.corner_radius(), 19.0);
    assert_eq!(Shape::SLIM.width, 96.0);
    assert_eq!(Shape::SLIM.height, 32.0);
    assert_eq!(Shape::SLIM.corner_radius(), 16.0);
    assert_eq!(Shape::NOTCH.width, 84.0);
    assert_eq!(Shape::NOTCH.height, 10.0);
    assert_eq!(Shape::NOTCH.radius, 6.0);
    // El radio efectivo se limita a media altura (5).
    assert_eq!(Shape::NOTCH.corner_radius(), 5.0);
    assert_eq!(Shape::EXPANDED.width, 380.0);
    assert_eq!(Shape::EXPANDED.height, 250.0);
    assert_eq!(Shape::EXPANDED.corner_radius(), 28.0);
}

#[test]
fn cota_maxima_cubre_todas_las_formas() {
    for tab in TABS {
        let shape = Shape::for_tab(*tab);
        assert!(
            shape.width <= MAX_WIDTH_DIP && shape.height <= MAX_HEIGHT_DIP,
            "{tab:?} excede la cota: {}x{}",
            shape.width,
            shape.height
        );
    }
    for shape in [Shape::COLLAPSED, Shape::EXPANDED, Shape::SLIM, Shape::NOTCH] {
        assert!(shape.width <= MAX_WIDTH_DIP && shape.height <= MAX_HEIGHT_DIP);
    }
}

#[test]
fn shape_for_tab_usa_la_tabla_y_minimos() {
    let esperados = [
        (TabId::Home, 460.0, 312.0),
        (TabId::Running, 480.0, 298.0),
        (TabId::Tools, 680.0, 398.0),
        (TabId::Notes, 620.0, 338.0),
        (TabId::Calendar, 700.0, 398.0),
        (TabId::Search, 560.0, 318.0),
        (TabId::Music, 600.0, 278.0),
        (TabId::Performance, 660.0, 398.0),
        (TabId::Downloads, 660.0, 378.0),
        (TabId::ScreenTime, 560.0, 318.0),
        (TabId::Ports, 640.0, 358.0),
        (TabId::Extras, 660.0, 398.0),
    ];
    for (tab, width, height) in esperados {
        assert_eq!(tab.size(), (width, height), "{tab:?}");
        let shape = Shape::for_tab(tab);
        assert_eq!(shape.width, width.max(460.0), "{tab:?}");
        assert_eq!(shape.height, height.max(MIN_TAB_HEIGHT), "{tab:?}");
        assert_eq!(shape.radius, 28.0, "{tab:?}");
        assert_eq!(shape.corner_radius(), 28.0, "{tab:?}");
        assert!(shape.width >= 460.0 && shape.height >= MIN_TAB_HEIGHT);
    }
}

#[test]
fn tabs_completas_con_glifo_y_acento() {
    assert_eq!(TABS.len(), 12);
    let mut unicos = std::collections::HashSet::new();
    let mut glifos = std::collections::HashSet::new();
    let mut acentos = std::collections::HashSet::new();
    for tab in TABS {
        assert!(unicos.insert(*tab));
        let glyph = tab.glyph();
        assert_eq!(glyph.chars().count(), 1, "{tab:?}");
        assert!(
            glyph
                .chars()
                .all(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch))
        );
        assert!(glifos.insert(glyph), "glifo repetido en {tab:?}");
        assert_ne!(tab.accent(false), tab.accent(true), "{tab:?}");
        assert_eq!(tab.accent(false).3, 255);
        assert!(acentos.insert(tab.accent_kind()));
        assert_eq!(
            tab.accent(false),
            crate::accents::module_accent(tab.accent_kind(), false)
        );
    }
    // Ajustes no es pestaña de la fila.
    assert!(!acentos.contains(&ModuleAccent::Settings));
    assert_eq!(Tab::Home.tab_id(), TabId::Home);
    assert_eq!(Tab::Tasks.tab_id(), TabId::Running);
}

#[test]
fn fila_de_pestanas_cabe_entre_margenes_y_botones() {
    let count = TABS.len() as f32;
    for tab in TABS {
        let shape = Shape::for_tab(*tab);
        let (start, step) = tab_row(shape.width, TABS.len());
        // El paso coincide con la fórmula del informe.
        let esperado = ((shape.width - SIDE_LEFT - SIDE_RIGHT) / count).min(32.0);
        assert!((step - esperado).abs() < 0.001);
        // Con 12 pestañas la isla mínima de 460 DIP deja ~27,3 DIP por celda: la caja
        // de 24 cabe con margen sin tocar la siguiente.
        assert!(step >= TAB_BOX_W + 1.0, "{tab:?}: paso {step}");
        // Las cajas de 24 de cada celda no pisan el botón de ajustes (único a la derecha).
        let settings_x = shape.width - 14.0 - 32.0;
        let last = start + step * (count - 1.0);
        let box_right = last + (step - step.min(TAB_BOX_W)) / 2.0 + step.min(TAB_BOX_W);
        assert!(
            box_right <= settings_x,
            "{tab:?}: {box_right} > {settings_x}"
        );
        assert!(start >= 44.0 - 0.001);
    }
    // Fila de 34 DIP desde y = 24, con la caja y el punto dentro de la celda.
    const {
        assert!(TITLE_Y + TITLE_H <= ROW_Y);
        assert!(ROW_Y + ROW_H < CONTENT_Y);
        assert!(TAB_DOT_Y + TAB_DOT <= ROW_Y + ROW_H);
        assert!(TAB_BOX_Y + TAB_BOX_H <= ROW_Y + ROW_H);
    }
}

#[test]
fn area_de_contenido() {
    assert_eq!(CONTENT_X, 16.0);
    assert_eq!(CONTENT_Y, 64.0);
    let home = content_area(Shape::for_tab(TabId::Home));
    assert_eq!(home, Rect::new(16.0, 64.0, 428.0, 238.0));
    let music = content_area(Shape::for_tab(TabId::Music));
    assert_eq!(music, Rect::new(16.0, 64.0, 568.0, 204.0));
    let cal = content_area(Shape::for_tab(TabId::Calendar));
    assert_eq!(cal, Rect::new(16.0, 64.0, 668.0, 324.0));
    let tiny = content_area(Shape::new(20.0, 40.0, 10.0));
    assert_eq!(tiny.w, 0.0);
    assert_eq!(tiny.h, 0.0);
}

#[test]
fn titulo_animado_y_sin_region() {
    assert_eq!(title_alpha(0.0), 0);
    assert_eq!(title_alpha(0.5), 128);
    assert_eq!(title_alpha(1.0), 255);
    assert_eq!(title_alpha(-2.0), 0);
    assert_eq!(title_alpha(3.0), 255);
    assert_eq!(title_alpha(f32::NAN), 255);
    let final_rect = title_rect(460.0, 1.0);
    assert_eq!(final_rect, Rect::new(16.0, 4.0, 428.0, 18.0));
    let inicio = title_rect(460.0, 0.0);
    assert_eq!(inicio.y, 7.0);
    assert!(inicio.y > final_rect.y);
    assert_eq!(title_rect(460.0, 0.5).y, 5.5);
    // El título queda por encima de las pestañas y del contenido.
    assert!(final_rect.y + final_rect.h <= ROW_Y);
    const {
        assert!(ROW_Y + ROW_H <= CONTENT_Y);
    }
}

#[test]
fn hit_test_de_pestanas_y_botones() {
    // Filas de la cabecera tal como las usa draw_shell.
    let shape = Shape::for_tab(TabId::Tools);
    let (start, step) = tab_row(shape.width, TABS.len());
    for (index, _) in TABS.iter().enumerate() {
        let left = start + step * index as f32;
        let center = left + step / 2.0;
        assert!(center >= SIDE_LEFT && center <= shape.width - SIDE_RIGHT);
    }
    // Un solo botón a la derecha (Ajustes): la isla se cierra con clic fuera o Escape.
    let settings = Rect::new(shape.width - 14.0 - 32.0, 24.0, 32.0, 32.0);
    assert!(settings.x >= 0.0);
    assert!(settings.x + settings.w <= shape.width - 14.0 + 0.001);
    let last = start + step * (TABS.len() - 1) as f32;
    let box_right = last + (step - step.min(TAB_BOX_W)) / 2.0 + step.min(TAB_BOX_W);
    assert!(box_right <= settings.x);
}

#[test]
fn shell_view_nueva() {
    let view = ShellView::new(TabId::Music);
    assert_eq!(view.active, TabId::Music);
    assert_eq!(view.hover, None);
    assert_eq!(view.title, "");
    assert_eq!(view.title_anim, 1.0);
    assert_eq!(view.tabs, TABS);
}

#[test]
fn pestanas_visibles_quitan_las_desactivadas_menos_inicio() {
    let todas = visible_tabs(&[]);
    assert_eq!(todas, TABS);
    let disabled = vec![
        "performance".to_string(),
        "music".to_string(),
        "home".to_string(),
    ];
    let visibles = visible_tabs(&disabled);
    assert_eq!(visibles.len(), TABS.len() - 2);
    assert!(visibles.contains(&TabId::Home));
    assert!(!visibles.contains(&TabId::Performance));
    assert!(!visibles.contains(&TabId::Music));
    // Se conserva el orden canónico de TABS.
    let esperado: Vec<TabId> = TABS
        .iter()
        .copied()
        .filter(|tab| !matches!(tab, TabId::Performance | TabId::Music))
        .collect();
    assert_eq!(visibles, esperado);
    // Cada pestaña tiene una clave estable y única.
    let mut keys = std::collections::HashSet::new();
    for tab in TABS {
        assert!(keys.insert(tab.key()), "clave repetida en {tab:?}");
    }
}

#[test]
fn lerp_interpola_y_limita() {
    let mid = Shape::lerp(Shape::COLLAPSED, Shape::EXPANDED, 0.5);
    assert_eq!(mid.width, 265.0);
    assert_eq!(mid.height, 144.0);
    assert_eq!(mid.radius, 23.5);
    assert_eq!(
        Shape::lerp(Shape::SLIM, Shape::COLLAPSED, -1.0),
        Shape::SLIM
    );
    assert_eq!(
        Shape::lerp(Shape::SLIM, Shape::COLLAPSED, 2.0),
        Shape::COLLAPSED
    );
}

#[test]
fn porcentaje_legible_y_redondeado() {
    assert_eq!(percent_label(0.0), "0%");
    assert_eq!(percent_label(0.456), "46%");
    assert_eq!(percent_label(1.0), "100%");
    assert_eq!(percent_label(1.7), "100%");
    assert_eq!(percent_label(-0.2), "0%");
    assert_eq!(percent_label(f32::NAN), "0%");
}

#[test]
fn mensaje_vacio_se_ignora() {
    let task = TaskItem {
        id: 1,
        title: "Convertir".into(),
        fraction: Some(0.5),
        message: Some("Mitad".into()),
    };
    assert_eq!(task_message(&task), Some("Mitad"));
    let task = TaskItem {
        message: Some(String::new()),
        ..task
    };
    assert_eq!(task_message(&task), None);
    let task = TaskItem {
        message: None,
        ..task
    };
    assert_eq!(task_message(&task), None);
}

#[test]
fn barra_inferior_respeta_las_esquinas() {
    let bar = bottom_bar_rect(Shape::COLLAPSED, 2.0);
    assert_eq!(bar.y, 36.0);
    assert_eq!(bar.h, 2.0);
    assert!((bar.x - 10.51).abs() < 0.02);
    assert!((bar.w - 128.97).abs() < 0.04);

    let slim = bottom_bar_rect(Shape::SLIM, 2.0);
    assert_eq!(slim.y, 30.0);
    assert!((slim.x - 8.25).abs() < 0.02);
    assert!((slim.w - 79.49).abs() < 0.04);

    let tiny = bottom_bar_rect(Shape::SLIM, 40.0);
    assert_eq!(tiny.h, 32.0);
    assert!(tiny.x.abs() < 0.001);
    assert!((tiny.w - 96.0).abs() < 0.001);
}

#[test]
fn muesca_se_extiende_arriba_y_redondea_solo_abajo() {
    let (outer, inner, inner_radius) = notch_rects(Shape::NOTCH);
    assert_eq!(outer, Rect::new(0.0, -5.0, 84.0, 15.0));
    assert_eq!(inner.x, 0.8);
    assert_eq!(inner.y, -6.0);
    assert_eq!(inner.w, 82.4);
    assert_eq!(inner.y + inner.h, 9.2);
    assert!((inner_radius - 4.2).abs() < 0.001);
    // El borde inferior queda a 0.8 DIP del fondo de la muesca.
    assert!((outer.y + outer.h - (inner.y + inner.h) - 0.8).abs() < 0.001);
    // La barra inferior cabe dentro de las esquinas redondeadas.
    let bar = bottom_bar_rect(Shape::NOTCH, 2.0);
    assert_eq!(bar.y, 8.0);
    assert_eq!(bar.h, 2.0);
    assert!(bar.x > 0.0 && bar.x + bar.w < 84.0);
}

#[test]
fn forma_slim_se_detecta() {
    assert!(is_slim(Shape::SLIM));
    assert!(!is_slim(Shape::COLLAPSED));
    assert!(!is_slim(Shape::EXPANDED));
    assert!(!is_slim(Shape::for_tab(TabId::Home)));
}

#[test]
fn la_barra_cerrada_usa_el_progreso_suavizado_si_lo_hay() {
    let task = TaskItem {
        id: 7,
        title: "Tarea".into(),
        fraction: Some(0.2),
        message: None,
    };
    let texts = textos();
    let mut view = vista(texts, std::slice::from_ref(&task), &[], None, &[], &[], 0.0);
    view.clock = "12:00";
    view.date = "";
    view.phase = 0.0;
    view.bar_progress = Some(0.55);
    assert_eq!(bar_fraction(&view, &task), Some(0.55));
    view.bar_progress = None;
    assert_eq!(bar_fraction(&view, &task), Some(0.2));
    let unknown = TaskItem {
        id: 8,
        title: "Sin avance".into(),
        fraction: None,
        message: None,
    };
    assert_eq!(bar_fraction(&view, &unknown), None);
}

fn textos<'a>() -> Texts<'a> {
    Texts {
        home: "Inicio",
        tasks: "Tareas",
        no_tasks: "No hay tareas en curso",
        all_done_hint: "Nada pendiente ahora mismo",
        view_tasks: "Ver tareas",
        cancel_all: "Cancelar todas",
        active_tasks: "2 tareas activas",
        running_now: "2 en curso",
        recent: "Recientes",
        clear: "Limpiar",
        all_done: "Todo al día",
        go_search: "Buscar",
        go_tools: "Herramientas",
        summary: "Resumen del sistema",
        events: "Próximos eventos",
        no_events: "Sin eventos próximos",
        running_hint: "Las descargas y conversiones aparecen aquí mientras se ejecutan",
        empty_title: "Sin bloques en Inicio",
        empty_hint: "Actívalos en Ajustes.",
        open_settings: "Abrir Ajustes",
    }
}

#[allow(clippy::too_many_arguments)]
fn vista<'a>(
    texts: Texts<'a>,
    tasks: &'a [TaskItem],
    summary: &'a [SummaryTile],
    weather: Option<&'a WeatherItem>,
    events: &'a [EventItem],
    recent: &'a [RecentItem],
    running_scroll: f32,
) -> View<'a> {
    View {
        clock: "16:37",
        date: "vie 26 dic",
        tab: Tab::Home,
        tasks,
        toast: None,
        phase: 0.4,
        bar_progress: None,
        texts,
        greeting: "Buenas tardes",
        long_date: "viernes, 26 de diciembre",
        summary,
        weather,
        events,
        recent,
        running_scroll,
        show_summary: true,
        show_weather: true,
        show_events: true,
        show_tasks: true,
    }
}

fn tiles_ejemplo() -> Vec<SummaryTile> {
    vec![
        SummaryTile {
            label: "CPU".into(),
            value: TileValue::Percent {
                text: "24%".into(),
                fraction: Some(0.24),
                note: None,
                missing: false,
            },
        },
        SummaryTile {
            label: "Memoria".into(),
            value: TileValue::Percent {
                text: "63%".into(),
                fraction: Some(0.63),
                note: Some("10.1 GB / 16 GB".into()),
                missing: false,
            },
        },
        SummaryTile {
            label: "Disco".into(),
            value: TileValue::Percent {
                text: "41%".into(),
                fraction: Some(0.41),
                note: None,
                missing: false,
            },
        },
        SummaryTile {
            label: "Red".into(),
            value: TileValue::Net {
                down: Some("1.2 MB/s".into()),
                up: Some("512 KB/s".into()),
            },
        },
        SummaryTile {
            label: "GPU".into(),
            value: TileValue::Percent {
                text: "18%".into(),
                fraction: Some(0.18),
                note: None,
                missing: false,
            },
        },
    ]
}

fn tiles_sin_datos() -> Vec<SummaryTile> {
    vec![
        SummaryTile {
            label: "CPU".into(),
            value: TileValue::Percent {
                text: "—".into(),
                fraction: None,
                note: None,
                missing: true,
            },
        },
        SummaryTile {
            label: "Memoria".into(),
            value: TileValue::Percent {
                text: "—".into(),
                fraction: None,
                note: None,
                missing: true,
            },
        },
        SummaryTile {
            label: "Disco".into(),
            value: TileValue::Rate {
                text: "—".into(),
                missing: true,
            },
        },
        SummaryTile {
            label: "Red".into(),
            value: TileValue::Net {
                down: None,
                up: None,
            },
        },
        SummaryTile {
            label: "GPU".into(),
            value: TileValue::Percent {
                text: "—".into(),
                fraction: None,
                note: None,
                missing: true,
            },
        },
    ]
}

fn clima_ejemplo() -> WeatherItem {
    WeatherItem {
        temp: "23°".into(),
        city: "Piura".into(),
        condition: "Despejado".into(),
    }
}

fn eventos_ejemplo() -> Vec<EventItem> {
    vec![
        EventItem {
            title: "Reunión de equipo".into(),
            when: "Hoy 18:00".into(),
        },
        EventItem {
            title: "Cita con el dentista".into(),
            when: "Mañana 09:30".into(),
        },
    ]
}

fn recientes_ejemplo() -> Vec<RecentItem> {
    vec![
        RecentItem {
            id: 14,
            title: "Comprimir PDF".into(),
            status: RecentStatus::Finished,
            time: "16:32".into(),
            detail: Some("Listo: contrato.pdf".into()),
        },
        RecentItem {
            id: 13,
            title: "Descargar música".into(),
            status: RecentStatus::Failed,
            time: "16:20".into(),
            detail: Some("Sin conexión con el servidor".into()),
        },
        RecentItem {
            id: 12,
            title: "Unir vídeos".into(),
            status: RecentStatus::Cancelled,
            time: "16:05".into(),
            detail: Some("Cancelada".into()),
        },
    ]
}

fn tareas_ejemplo() -> Vec<TaskItem> {
    vec![
        TaskItem {
            id: 1,
            title: "Convertir vídeo".into(),
            fraction: Some(0.62),
            message: Some("Procesando".into()),
        },
        TaskItem {
            id: 2,
            title: "Descargar música".into(),
            fraction: None,
            message: Some("Buscando formatos".into()),
        },
    ]
}

fn regiones(hits: &HitMap, id: &str) -> Vec<Region> {
    hits.regions()
        .iter()
        .filter(|region| region.id == id)
        .copied()
        .collect()
}

fn pintar(theme: &Theme, shape: Shape, content: Content, view: &View<'_>) -> Option<HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().ok()?;
    let width = shape.width.round() as u32;
    let height = shape.height.round() as u32;
    let target = BitmapTarget::new(width, height).ok()?;
    target
        .draw(|render_target| {
            crate::paint_target(render_target, &dwrite, 1.0, |painter| {
                draw(painter, theme, shape, content, view)
            })
        })
        .ok()
}

fn pintar_home(theme: &Theme, size: (f32, f32), view: &View<'_>) -> Option<HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().ok()?;
    let target = BitmapTarget::new(size.0.round() as u32, size.1.round() as u32).ok()?;
    target
        .draw(|render_target| {
            crate::paint_target(render_target, &dwrite, 1.0, |painter| {
                draw_home(painter, theme, size, view)
            })
        })
        .ok()
}

fn pintar_running(theme: &Theme, size: (f32, f32), view: &View<'_>) -> Option<HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().ok()?;
    let target = BitmapTarget::new(size.0.round() as u32, size.1.round() as u32).ok()?;
    target
        .draw(|render_target| {
            crate::paint_target(render_target, &dwrite, 1.0, |painter| {
                draw_running(painter, theme, size, view)
            })
        })
        .ok()
}

const HOME_SIZE_R22: (f32, f32) = (428.0, 238.0);
const ALL_HOME_BLOCKS: HomeBlocks = HomeBlocks {
    summary: true,
    weather: true,
    events: true,
    tasks: true,
};

#[test]
fn inicio_ocupa_sus_zonas_sin_solapes() {
    let size = HOME_SIZE_R22;
    assert_eq!(
        content_area(Shape::for_tab(TabId::Home)),
        Rect::new(16.0, 64.0, 428.0, 238.0)
    );
    let layout = home_layout(size, ALL_HOME_BLOCKS);
    assert_eq!(layout.header, Rect::new(0.0, 0.0, 428.0, 18.0));
    let label = layout.summary_label.expect("rótulo del resumen");
    let tiles = layout.tiles.expect("tira de indicadores");
    let mid = layout.mid.expect("fila central");
    let task = layout.task.expect("tarjeta de tareas");
    assert!(layout.hint.is_none());
    // Más aire entre la cabecera y el primer bloque (antes 3 DIP; ahora 15).
    assert!(label.y - (layout.header.y + layout.header.h) >= 10.0);
    assert!((label.y - (layout.header.y + layout.header.h + HOME_HEADER_GAP)).abs() < 0.001);
    assert_eq!(label.h, HOME_SUMMARY_LABEL_H);
    assert!((tiles.y - (label.y + label.h + HOME_SUMMARY_LABEL_GAP)).abs() < 0.001);
    assert_eq!(tiles.h, HOME_TILE_H);
    // Los bloques no se solapan y con todos activos llenan justo el alto disponible.
    assert!((mid.y - (tiles.y + tiles.h + HOME_BLOCK_GAP)).abs() < 0.001);
    assert_eq!(mid.h, HOME_MID_H);
    assert!((task.y - (mid.y + mid.h + HOME_BLOCK_GAP)).abs() < 0.001);
    assert_eq!(task.h, HOME_TASK_H);
    assert!((task.y + task.h - 238.0).abs() < 0.001);
    // Clima y eventos comparten la fila central sin pisarse.
    let weather = layout.weather.expect("zona de clima");
    let events = layout.events.expect("zona de eventos");
    assert_eq!(weather, Rect::new(0.0, mid.y, HOME_WEATHER_W, HOME_MID_H));
    assert_eq!(events.y, mid.y);
    assert_eq!(events.h, HOME_MID_H);
    assert!((events.x - (weather.x + weather.w + HOME_CARD_GAP)).abs() < 0.001);
    assert!((events.x + events.w - 428.0).abs() < 0.001);
    // Cinco indicadores en una fila, iguales y dentro de la tira.
    let mut prev_right = tiles.x;
    for index in 0..5 {
        let rect = home_tile_rect(tiles, 5, index);
        assert!(
            (rect.w - 80.8).abs() < 0.01,
            "ancho del indicador {index}: {}",
            rect.w
        );
        assert_eq!(rect.y, tiles.y);
        assert_eq!(rect.h, tiles.h);
        if index == 0 {
            assert_eq!(rect.x, 0.0);
        } else {
            assert!((rect.x - prev_right - HOME_TILE_GAP).abs() < 0.001);
        }
        prev_right = rect.x + rect.w;
    }
    assert!((prev_right - 428.0).abs() < 0.001);
    // Sin clima no hay zona de clima y los eventos ocupan toda la fila.
    let sin_clima = home_layout(
        size,
        HomeBlocks {
            weather: false,
            ..ALL_HOME_BLOCKS
        },
    );
    assert!(sin_clima.weather.is_none());
    assert_eq!(
        sin_clima.events,
        Some(Rect::new(0.0, mid.y, 428.0, HOME_MID_H))
    );
    // Sin eventos el clima ocupa toda la fila.
    let sin_eventos = home_layout(
        size,
        HomeBlocks {
            events: false,
            ..ALL_HOME_BLOCKS
        },
    );
    assert!(sin_eventos.events.is_none());
    assert_eq!(
        sin_eventos.weather,
        Some(Rect::new(0.0, mid.y, 428.0, HOME_MID_H))
    );
    // Sin resumen, la fila central sube y el hueco sobrante se reparte.
    let sin_resumen = home_layout(
        size,
        HomeBlocks {
            summary: false,
            ..ALL_HOME_BLOCKS
        },
    );
    assert!(sin_resumen.summary_label.is_none() && sin_resumen.tiles.is_none());
    let mid2 = sin_resumen.mid.expect("fila central sin resumen");
    let task2 = sin_resumen.task.expect("tareas sin resumen");
    assert!(mid2.y > layout.header.y + layout.header.h + HOME_HEADER_GAP);
    assert!(mid2.y < mid.y, "la fila central sube al faltar el resumen");
    // La tarea sube, pero menos que el alto liberado: el hueco se reparte entre todas.
    assert!(task2.y < task.y);
    assert!((task.y - task2.y) < HOME_SUMMARY_H - 10.0);
    // El hueco inferior también recibe su parte (el bloque no queda pegado al borde).
    assert!(238.0 - (task2.y + task2.h) > 10.0);
    assert!(task2.y + task2.h <= 238.0 + 0.001);
    // Sin tareas desaparece la tarjeta inferior y el resto se reparte hasta el fondo.
    let sin_tareas = home_layout(
        size,
        HomeBlocks {
            tasks: false,
            ..ALL_HOME_BLOCKS
        },
    );
    assert!(sin_tareas.task.is_none());
    let mid3 = sin_tareas.mid.expect("fila central sin tareas");
    let tiles3 = sin_tareas.tiles.expect("indicadores sin tareas");
    assert!(mid3.y - (tiles3.y + tiles3.h) > HOME_BLOCK_GAP + 5.0);
    assert!(mid3.y + mid3.h < 238.0 - 10.0);
    // Solo un bloque (tareas): queda centrado en el espacio bajo la cabecera.
    let solo_tareas = home_layout(
        size,
        HomeBlocks {
            summary: false,
            weather: false,
            events: false,
            tasks: true,
        },
    );
    let task4 = solo_tareas.task.expect("solo tareas");
    let top_gap = task4.y - (layout.header.y + layout.header.h);
    let bottom_gap = 238.0 - (task4.y + task4.h);
    // Huecos equilibrados salvo el aire base de la cabecera.
    assert!((top_gap - bottom_gap - HOME_HEADER_GAP).abs() < 0.01);
    assert!(bottom_gap > HOME_HEADER_GAP);
    assert!(solo_tareas.mid.is_none() && solo_tareas.tiles.is_none());
    // Ningún bloque: no hay zonas de bloque y queda el estado discreto.
    let vacio = home_layout(
        size,
        HomeBlocks {
            summary: false,
            weather: false,
            events: false,
            tasks: false,
        },
    );
    assert!(vacio.hint.is_some());
    assert!(
        vacio.summary_label.is_none()
            && vacio.tiles.is_none()
            && vacio.mid.is_none()
            && vacio.task.is_none()
            && vacio.weather.is_none()
            && vacio.events.is_none()
    );
    // La fila de Inicio (460x312) deja libre la cabecera del shell.
    assert_eq!(Shape::for_tab(TabId::Home).width, 460.0);
    assert_eq!(Shape::for_tab(TabId::Home).height, 312.0);
    assert_eq!(
        content_area(Shape::for_tab(TabId::Running)),
        Rect::new(16.0, 64.0, 448.0, 224.0)
    );
}

#[test]
fn inicio_pinta_con_tareas_y_sin_tareas() {
    let size = HOME_SIZE_R22;
    let tiles = tiles_ejemplo();
    let clima = clima_ejemplo();
    let eventos = eventos_ejemplo();
    let recientes = recientes_ejemplo();
    let tareas = tareas_ejemplo();
    for theme in [Theme::dark(), Theme::light()] {
        // Con tareas: botón "Ver tareas" y nada de accesos rápidos.
        let view = vista(
            textos(),
            &tareas,
            &tiles,
            Some(&clima),
            &eventos,
            &recientes,
            0.0,
        );
        let Some(hits) = pintar_home(&theme, size, &view) else {
            return;
        };
        let ver = regiones(&hits, VIEW_TASKS);
        assert_eq!(ver.len(), 1);
        assert!(regiones(&hits, HOME_GO_SEARCH).is_empty());
        assert!(regiones(&hits, HOME_GO_TOOLS).is_empty());
        assert!(ver[0].rect.x >= 0.0 && ver[0].rect.y >= 0.0);
        assert!(ver[0].rect.x + ver[0].rect.w <= size.0 + 0.001);
        assert!(ver[0].rect.y + ver[0].rect.h <= size.1 + 0.001);
        let center = (
            ver[0].rect.x + ver[0].rect.w / 2.0,
            ver[0].rect.y + ver[0].rect.h / 2.0,
        );
        assert_eq!(
            hits.hit_region(center.0, center.1).map(|r| r.id),
            Some(VIEW_TASKS)
        );

        // Sin tareas: "Todo al día" con los dos accesos rápidos clicables y sin solapes.
        let vacia = vista(textos(), &[], &tiles, Some(&clima), &eventos, &[], 0.0);
        let Some(hits) = pintar_home(&theme, size, &vacia) else {
            return;
        };
        let buscar = regiones(&hits, HOME_GO_SEARCH);
        let tools = regiones(&hits, HOME_GO_TOOLS);
        assert_eq!(buscar.len(), 1);
        assert_eq!(tools.len(), 1);
        assert!(regiones(&hits, VIEW_TASKS).is_empty());
        for region in buscar.iter().chain(tools.iter()) {
            assert!(region.rect.x >= 0.0 && region.rect.y >= 0.0);
            assert!(region.rect.x + region.rect.w <= size.0 + 0.001);
            assert!(region.rect.y + region.rect.h <= size.1 + 0.001);
            let (cx, cy) = (
                region.rect.x + region.rect.w / 2.0,
                region.rect.y + region.rect.h / 2.0,
            );
            let hit = hits.hit_region(cx, cy).expect("acceso rápido clicable");
            assert_eq!(hit.id, region.id);
        }
        assert!(buscar[0].rect.x + buscar[0].rect.w <= tools[0].rect.x + 0.001);

        // Sin datos: indicadores "—", sin clima, sin eventos y sin tareas; no rompe.
        let sin_datos = tiles_sin_datos();
        let vacia = vista(textos(), &[], &sin_datos, None, &[], &[], 0.0);
        let Some(hits) = pintar_home(&theme, size, &vacia) else {
            return;
        };
        assert_eq!(regiones(&hits, HOME_GO_SEARCH).len(), 1);
        assert_eq!(regiones(&hits, HOME_GO_TOOLS).len(), 1);
    }
}

#[test]
fn inicio_con_aviso_y_sin_resumen_no_rompe() {
    let size = HOME_SIZE_R22;
    let theme = Theme::dark();
    // Resumen vacío (aún sin muestrear) y aviso activo en la cabecera.
    let mut view = vista(textos(), &[], &[], None, &[], &[], 0.0);
    view.toast = Some("Recordatorio: regar las plantas");
    let Some(hits) = pintar_home(&theme, size, &view) else {
        return;
    };
    assert_eq!(regiones(&hits, HOME_GO_SEARCH).len(), 1);
    // Tamaño degenerado: no pinta nada ni registra regiones.
    let Some(hits) = pintar_home(&theme, (0.0, 0.0), &view) else {
        return;
    };
    assert!(hits.regions().is_empty());
}

#[test]
fn inicio_textos_caben_en_los_tiles_y_se_truncan_con_elipsis() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let Ok(target) = BitmapTarget::new(428, 238) else {
        return;
    };
    let tile_w = home_tile_rect(
        home_layout(HOME_SIZE_R22, ALL_HOME_BLOCKS)
            .tiles
            .expect("tira de indicadores"),
        5,
        0,
    )
    .w;
    let inner = tile_w - 20.0;
    let mut medidas: Vec<(String, f32, f32)> = Vec::new();
    let _ = target.draw(|render_target| {
        crate::paint_target(render_target, &dwrite, 1.0, |painter| {
            for label in ["CPU", "MEMORIA", "DISCO", "RED", "GPU"] {
                medidas.push((
                    format!("etiqueta {label}"),
                    painter.measure_text(label, HOME_TILE_LABEL_SIZE, 700),
                    inner,
                ));
            }
            for value in ["0%", "24%", "100%", "—"] {
                medidas.push((
                    format!("valor {value}"),
                    painter.measure_text(value, HOME_TILE_VALUE_SIZE, 700),
                    inner,
                ));
            }
            let note = "10.1 GB / 16 GB";
            medidas.push((
                format!("nota {note}"),
                painter.measure_text(note, HOME_TILE_NOTE_SIZE, 500),
                inner,
            ));
            let arrow = painter.measure_text("↓", HOME_NET_SIZE, 700) + 2.0;
            for speed in [
                "0 KB/s",
                "512 KB/s",
                "1023 KB/s",
                "1.2 MB/s",
                "12.3 MB/s",
                "123 MB/s",
                "—",
            ] {
                let line = arrow + painter.measure_text(speed, HOME_NET_SIZE, 700);
                medidas.push((format!("red {speed}"), line, inner));
            }
            // La condición del clima más larga cabe o se trunca; "Despejado" debe caber.
            let weather_text = HOME_WEATHER_W - 10.0 - (12.0 + 46.0 + 4.0);
            medidas.push((
                "clima Despejado".into(),
                painter.measure_text("Despejado", 10.0, 500),
                weather_text,
            ));
            medidas.push((
                "clima 23°".into(),
                painter.measure_text("23°", 21.0, 700),
                46.0,
            ));
            let fitted = fit_text(
                painter,
                "Un título de tarea larguísimo que no cabe en la tarjeta",
                13.0,
                600,
                120.0,
            );
            assert!(fitted.ends_with('…'), "sin elipsis: {fitted}");
            assert!(painter.measure_text(&fitted, 13.0, 600) <= 120.0 + 0.01);
            Ok(())
        })
    });
    assert!(!medidas.is_empty(), "no se midió ningún texto");
    for (nombre, ancho, limite) in medidas {
        assert!(
            ancho <= limite + 0.01,
            "{nombre}: {ancho:.1} DIP no cabe en {limite:.1} DIP"
        );
    }
}

#[test]
fn tareas_layout_y_scroll() {
    let size = (448.0, 224.0);
    assert_eq!(
        content_area(Shape::for_tab(TabId::Running)),
        Rect::new(16.0, 64.0, 448.0, 224.0)
    );
    let vacio = running_layout(size, 0, 0);
    assert_eq!(vacio.viewport_y, 32.0);
    assert_eq!(vacio.viewport_h, 192.0);
    assert_eq!(vacio.content_h, 4.0);
    assert_eq!(vacio.max_scroll, 0.0);
    // 2 activas + 3 recientes: 2*54 + 5 + 6 + 24 + 3*32 + 4 = 243 DIP; 51 de scroll.
    let dos_tres = running_layout(size, 2, 3);
    assert_eq!(dos_tres.content_h, 243.0);
    assert_eq!(dos_tres.max_scroll, 51.0);
    // 8 activas: 8*54 + 7*5 + 4 = 471 DIP; 279 de scroll.
    let muchas = running_layout(size, 8, 0);
    assert_eq!(muchas.content_h, 471.0);
    assert_eq!(muchas.max_scroll, 279.0);
    // Solo recientes: 24 + 5*32 + 4 = 188 DIP, cabe sin scroll.
    let solo_recientes = running_layout(size, 0, 5);
    assert_eq!(solo_recientes.content_h, 188.0);
    assert_eq!(solo_recientes.max_scroll, 0.0);
    // El contenido crece de forma monótona con las activas y las recientes.
    let mut prev = 0.0;
    for active in 0..10 {
        let layout = running_layout(size, active, 0);
        assert!(layout.content_h >= prev);
        prev = layout.content_h;
    }
    let mut prev = 0.0;
    for recent in 0..10 {
        let layout = running_layout(size, 2, recent);
        assert!(layout.content_h > prev);
        prev = layout.content_h;
    }
    // Tamaños degenerados no producen pánicos.
    assert_eq!(running_layout((0.0, 0.0), 3, 3).max_scroll, 0.0);
    assert_eq!(running_layout((-5.0, -5.0), 3, 3).viewport_h, 0.0);
}

#[test]
fn tareas_pinta_activas_recientes_y_scroll() {
    let size = (448.0, 224.0);
    let recientes = recientes_ejemplo();
    let tareas = tareas_ejemplo();
    for theme in [Theme::dark(), Theme::light()] {
        // 2 activas + 3 recientes sin desplazar.
        let view = vista(textos(), &tareas, &[], None, &[], &recientes, 0.0);
        let view = View {
            tab: Tab::Tasks,
            ..view
        };
        let Some(hits) = pintar_running(&theme, size, &view) else {
            return;
        };
        let cancels = regiones(&hits, TASK_CANCEL);
        assert_eq!(cancels.len(), 2);
        let mut ids: Vec<u64> = cancels.iter().map(|region| region.extra).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(regiones(&hits, CANCEL_ALL).len(), 1);
        assert_eq!(regiones(&hits, RECENT_CLEAR).len(), 1);
        for region in hits.regions() {
            assert!(region.rect.x >= 0.0 && region.rect.y >= 0.0, "{region:?}");
            assert!(
                region.rect.x + region.rect.w <= size.0 + 0.001,
                "{region:?}"
            );
            assert!(
                region.rect.y + region.rect.h <= size.1 + 0.001,
                "{region:?}"
            );
            if matches!(region.id, TASK_CANCEL | RECENT_CLEAR) {
                assert!(
                    region.rect.y >= RUN_LIST_Y - 0.001,
                    "región fuera del viewport: {region:?}"
                );
            }
        }

        // Desplazado al máximo: la primera tarjeta queda cortada arriba (sin botón
        // clicable fuera del viewport) y se ven las tres filas de Recientes.
        let layout = running_layout(size, 2, 3);
        let scrolled = View {
            running_scroll: layout.max_scroll,
            ..view
        };
        let Some(hits) = pintar_running(&theme, size, &scrolled) else {
            return;
        };
        let cancels = regiones(&hits, TASK_CANCEL);
        assert_eq!(
            cancels.len(),
            1,
            "solo la tarjeta completamente visible es clicable"
        );
        assert_eq!(cancels[0].extra, 2);
        assert_eq!(regiones(&hits, RECENT_CLEAR).len(), 1);
        for region in hits.regions() {
            assert!(
                region.rect.x >= 0.0
                    && region.rect.y >= 0.0
                    && region.rect.x + region.rect.w <= size.0 + 0.001
                    && region.rect.y + region.rect.h <= size.1 + 0.001,
                "región fuera de la vista: {region:?}"
            );
            if matches!(region.id, TASK_CANCEL | RECENT_CLEAR) {
                assert!(
                    region.rect.y >= RUN_LIST_Y - 0.001
                        && region.rect.y + region.rect.h <= size.1 + 0.001,
                    "región de la lista fuera del viewport desplazado: {region:?}"
                );
            }
        }

        // Un scroll mayor que el máximo se acota al máximo (no pinta fuera de rango).
        let clamped = View {
            running_scroll: 9999.0,
            ..view
        };
        let Some(hits_clamped) = pintar_running(&theme, size, &clamped) else {
            return;
        };
        assert_eq!(regiones(&hits_clamped, TASK_CANCEL).len(), 1);
        let Some(hits_scroll) = pintar_running(&theme, size, &scrolled) else {
            return;
        };
        assert_eq!(
            regiones(&hits_scroll, TASK_CANCEL)[0].rect,
            regiones(&hits_clamped, TASK_CANCEL)[0].rect
        );

        // Muchas activas: solo se registran los botones de las tarjetas visibles.
        let muchas: Vec<TaskItem> = (1..=8)
            .map(|id| TaskItem {
                id,
                title: format!("Trabajo largo número {id}"),
                fraction: Some(id as f32 / 10.0),
                message: Some("En curso".into()),
            })
            .collect();
        let layout = running_layout(size, muchas.len(), 0);
        let view_muchas = vista(
            textos(),
            &muchas,
            &[],
            None,
            &[],
            &[],
            layout.max_scroll / 2.0,
        );
        let view_muchas = View {
            tab: Tab::Tasks,
            ..view_muchas
        };
        let Some(hits) = pintar_running(&theme, size, &view_muchas) else {
            return;
        };
        let cancels = regiones(&hits, TASK_CANCEL);
        assert!(
            (2..=4).contains(&cancels.len()),
            "tarjetas visibles inesperadas: {}",
            cancels.len()
        );
        for region in &cancels {
            assert!(region.rect.y >= RUN_LIST_Y - 0.001);
            assert!(region.rect.y + region.rect.h <= size.1 + 0.001);
            let (cx, cy) = (
                region.rect.x + region.rect.w / 2.0,
                region.rect.y + region.rect.h / 2.0,
            );
            let hit = hits.hit_region(cx, cy).expect("cancelar clicable");
            assert_eq!(hit.id, TASK_CANCEL);
            assert_eq!(hit.extra, region.extra);
        }
        assert_eq!(regiones(&hits, CANCEL_ALL).len(), 1);
        assert!(regiones(&hits, RECENT_CLEAR).is_empty());
    }
}

#[test]
fn tareas_vacia_y_solo_recientes() {
    let size = (448.0, 224.0);
    let theme = Theme::dark();
    let recientes = recientes_ejemplo();
    // Vacío: estado útil sin regiones de acción.
    let vacia = vista(textos(), &[], &[], None, &[], &[], 0.0);
    let vacia = View {
        tab: Tab::Tasks,
        ..vacia
    };
    let Some(hits) = pintar_running(&theme, size, &vacia) else {
        return;
    };
    assert!(
        hits.regions().is_empty(),
        "el estado vacío no registra acciones"
    );
    // Solo recientes: cabecera "0 en curso" sin "Cancelar todas", sección Recientes y Limpiar.
    let solo = vista(textos(), &[], &[], None, &[], &recientes, 0.0);
    let solo = View {
        tab: Tab::Tasks,
        ..solo
    };
    let Some(hits) = pintar_running(&theme, size, &solo) else {
        return;
    };
    assert!(regiones(&hits, CANCEL_ALL).is_empty());
    assert!(regiones(&hits, TASK_CANCEL).is_empty());
    assert_eq!(regiones(&hits, RECENT_CLEAR).len(), 1);
    for region in hits.regions() {
        assert!(region.rect.y >= RUN_LIST_Y - 0.001);
        assert!(region.rect.y + region.rect.h <= size.1 + 0.001);
    }
    // Tamaño degenerado: no rompe ni registra regiones.
    let Some(hits) = pintar_running(&theme, (0.0, 0.0), &solo) else {
        return;
    };
    assert!(hits.regions().is_empty());
}

#[test]
fn isla_completa_registra_regiones_de_inicio_y_tareas() {
    let tiles = tiles_ejemplo();
    let clima = clima_ejemplo();
    let eventos = eventos_ejemplo();
    let recientes = recientes_ejemplo();
    let tareas = tareas_ejemplo();
    // Inicio con tarea: "Ver tareas" dentro del área de contenido de la isla.
    let home = vista(
        textos(),
        &tareas,
        &tiles,
        Some(&clima),
        &eventos,
        &recientes,
        0.0,
    );
    let shape = Shape::for_tab(TabId::Home);
    let Some(hits) = pintar(&Theme::dark(), shape, Content::Expanded, &home) else {
        return;
    };
    let area = content_area(shape);
    let ver = regiones(&hits, VIEW_TASKS);
    assert_eq!(ver.len(), 1);
    assert!(ver[0].rect.x >= area.x && ver[0].rect.y >= area.y);
    assert!(ver[0].rect.x + ver[0].rect.w <= area.x + area.w + 0.001);
    assert!(ver[0].rect.y + ver[0].rect.h <= area.y + area.h + 0.001);
    // La pestaña Tareas conserva su botón de cancelar dentro del área de contenido.
    let tasks_shape = Shape::for_tab(TabId::Running);
    let tasks_view = View {
        tab: Tab::Tasks,
        ..home
    };
    let Some(hits) = pintar(&Theme::dark(), tasks_shape, Content::Expanded, &tasks_view) else {
        return;
    };
    let area = content_area(tasks_shape);
    for region in regiones(&hits, TASK_CANCEL) {
        assert!(region.rect.x >= area.x && region.rect.y >= area.y);
        assert!(region.rect.x + region.rect.w <= area.x + area.w + 0.001);
        assert!(region.rect.y + region.rect.h <= area.y + area.h + 0.001);
    }
}

#[test]
#[ignore = "genera capturas de Inicio y Tareas en capturas-home-r19/"]
fn capturas_r19_home_y_tareas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::path::Path;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-home-r19");
    std::fs::create_dir_all(&dir).expect("crear carpeta de capturas");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 2.0_f32;
    let guardar = |theme: &Theme, shape: Shape, content: Content, view: &View<'_>, name: &str| {
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let target = BitmapTarget::new(width, height).expect("bitmap");
        target
            .draw(|render_target| {
                crate::paint_target(render_target, &dwrite, scale, |painter| {
                    draw(painter, theme, shape, content, view)
                })
            })
            .expect("dibujo");
        target.save_png(&dir.join(name)).expect("guardar PNG");
    };
    let tiles = tiles_ejemplo();
    let sin_datos = tiles_sin_datos();
    let clima = clima_ejemplo();
    let eventos = eventos_ejemplo();
    let recientes = recientes_ejemplo();
    let tareas = tareas_ejemplo();
    for (nombre, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Inicio con 5 indicadores, clima, 2 eventos y tarea en curso.
        let home = vista(
            textos(),
            &tareas,
            &tiles,
            Some(&clima),
            &eventos,
            &recientes,
            0.0,
        );
        guardar(
            &theme,
            Shape::for_tab(TabId::Home),
            Content::Expanded,
            &home,
            &format!("inicio-{nombre}.png"),
        );
        // Inicio sin clima, sin eventos, sensores "—" y sin tareas (atajos rápidos).
        let vacio = vista(textos(), &[], &sin_datos, None, &[], &[], 0.0);
        guardar(
            &theme,
            Shape::for_tab(TabId::Home),
            Content::Expanded,
            &vacio,
            &format!("inicio-sin-datos-{nombre}.png"),
        );
        // Tareas: 2 activas + 3 recientes.
        let tareas_view = View {
            tab: Tab::Tasks,
            ..home
        };
        guardar(
            &theme,
            Shape::for_tab(TabId::Running),
            Content::Expanded,
            &tareas_view,
            &format!("tareas-activas-{nombre}.png"),
        );
        // Tareas desplazadas hasta el final (Recientes a la vista) y barra de scroll.
        let max_scroll = running_layout((448.0, 224.0), tareas.len(), recientes.len()).max_scroll;
        let scroll_view = View {
            running_scroll: max_scroll,
            ..tareas_view
        };
        guardar(
            &theme,
            Shape::for_tab(TabId::Running),
            Content::Expanded,
            &scroll_view,
            &format!("tareas-scroll-{nombre}.png"),
        );
        // Tareas vacías.
        let vacia = vista(textos(), &[], &[], None, &[], &[], 0.0);
        let vacia = View {
            tab: Tab::Tasks,
            ..vacia
        };
        guardar(
            &theme,
            Shape::for_tab(TabId::Running),
            Content::Expanded,
            &vacia,
            &format!("tareas-vacio-{nombre}.png"),
        );
    }
}

#[test]
fn inicio_bloques_ocultos_reacomodan_sin_solapes() {
    // Todas las combinaciones de bloques: las zonas nunca se solapan, dejan al menos
    // 10 DIP de aire bajo la cabecera y caben en 428×238.
    for mask in 0u8..16 {
        let blocks = HomeBlocks {
            summary: mask & 1 != 0,
            weather: mask & 2 != 0,
            events: mask & 4 != 0,
            tasks: mask & 8 != 0,
        };
        let layout = home_layout(HOME_SIZE_R22, blocks);
        let mut bands: Vec<Rect> = Vec::new();
        if blocks.summary {
            let label = layout.summary_label.expect("rótulo del resumen");
            let tiles = layout.tiles.expect("tira de indicadores");
            assert!(tiles.y >= label.y + label.h, "{blocks:?}");
            bands.push(label);
            bands.push(tiles);
        }
        if blocks.weather || blocks.events {
            bands.push(layout.mid.expect("fila central"));
        }
        if blocks.tasks {
            bands.push(layout.task.expect("tarjeta de tareas"));
        }
        if bands.is_empty() {
            assert!(layout.hint.is_some(), "{blocks:?}");
            assert_eq!(layout.hint.unwrap().y, layout.header.y + layout.header.h);
            continue;
        }
        assert!(layout.hint.is_none(), "{blocks:?}");
        let mut prev_bottom = layout.header.y + layout.header.h + 10.0;
        for rect in &bands {
            assert!(
                rect.y >= prev_bottom - 0.001,
                "{blocks:?}: solape o poco aire en {rect:?}"
            );
            assert!(
                rect.y + rect.h <= HOME_SIZE_R22.1 + 0.001,
                "{blocks:?}: se sale por abajo {rect:?}"
            );
            assert!(
                rect.w <= HOME_SIZE_R22.0 + 0.001,
                "{blocks:?}: ancho {rect:?}"
            );
            prev_bottom = rect.y + rect.h;
        }
        if let (Some(weather), Some(events)) = (layout.weather, layout.events) {
            assert!(weather.x + weather.w <= events.x + 0.001, "{blocks:?}");
        }
        match (blocks.weather, blocks.events) {
            (true, true) => {
                assert!(layout.weather.is_some() && layout.events.is_some());
            }
            (true, false) => {
                assert_eq!(
                    layout.weather,
                    layout
                        .mid
                        .map(|mid| Rect::new(0.0, mid.y, HOME_SIZE_R22.0, HOME_MID_H))
                );
                assert!(layout.events.is_none());
            }
            (false, true) => {
                assert!(layout.weather.is_none());
                assert_eq!(layout.events, layout.mid);
            }
            (false, false) => {
                assert!(layout.weather.is_none() && layout.events.is_none());
                assert!(layout.mid.is_none());
            }
        }
    }

    // En pantalla, cada combinación pinta sin salirse y solo registra las regiones de
    // los bloques activos; con todo oculto queda la pista de Ajustes.
    for theme in [Theme::dark(), Theme::light()] {
        for mask in 0u8..16 {
            let blocks = HomeBlocks {
                summary: mask & 1 != 0,
                weather: mask & 2 != 0,
                events: mask & 4 != 0,
                tasks: mask & 8 != 0,
            };
            let tiles = if blocks.summary {
                tiles_ejemplo()
            } else {
                Vec::new()
            };
            let weather = blocks.weather.then(clima_ejemplo);
            let events = if blocks.events {
                eventos_ejemplo()
            } else {
                Vec::new()
            };
            let tareas = if blocks.tasks {
                tareas_ejemplo()
            } else {
                Vec::new()
            };
            let view = con_bloques(
                vista(
                    textos(),
                    &tareas,
                    &tiles,
                    weather.as_ref(),
                    &events,
                    &[],
                    0.0,
                ),
                blocks,
            );
            let Some(hits) = pintar_home(&theme, HOME_SIZE_R22, &view) else {
                return;
            };
            for region in hits.regions() {
                let r = region.rect;
                assert!(r.x >= -0.001 && r.y >= -0.001, "{blocks:?}: {region:?}");
                assert!(
                    r.x + r.w <= HOME_SIZE_R22.0 + 0.001,
                    "{blocks:?}: {region:?}"
                );
                assert!(
                    r.y + r.h <= HOME_SIZE_R22.1 + 0.001,
                    "{blocks:?}: {region:?}"
                );
                assert!(
                    r.y >= 18.0,
                    "{blocks:?}: región sobre la cabecera {region:?}"
                );
            }
            let ver_tareas = !regiones(&hits, VIEW_TASKS).is_empty();
            assert_eq!(ver_tareas, blocks.tasks, "{blocks:?}: botón Ver tareas");
            let todo_oculto = !blocks.summary && !blocks.weather && !blocks.events && !blocks.tasks;
            assert_eq!(
                !regiones(&hits, HOME_GO_SETTINGS).is_empty(),
                todo_oculto,
                "{blocks:?}: pista de Ajustes"
            );
            // Sin tareas no aparecen los accesos rápidos de «Todo al día».
            assert!(regiones(&hits, HOME_GO_SEARCH).is_empty(), "{blocks:?}");
            assert!(regiones(&hits, HOME_GO_TOOLS).is_empty(), "{blocks:?}");
        }
    }
}

fn con_bloques<'a>(mut view: View<'a>, blocks: HomeBlocks) -> View<'a> {
    view.show_summary = blocks.summary;
    view.show_weather = blocks.weather;
    view.show_events = blocks.events;
    view.show_tasks = blocks.tasks;
    view
}

#[test]
fn cabecera_de_inicio_reserva_sitio_para_la_fecha() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let Ok(target) = BitmapTarget::new(428, 18) else {
        return;
    };
    let rect = Rect::new(0.0, 0.0, 428.0, 18.0);
    let date = "viernes, 26 de diciembre";
    let _ = target.draw(|render_target| {
        crate::paint_target(render_target, &dwrite, 1.0, |painter| {
            // Saludo con nombre normal: cabe entero y la fecha queda a su lado.
            let (greeting, w, slot) = home_header_slots(painter, rect, "Buenas tardes, Juan", date);
            assert_eq!(greeting, "Buenas tardes, Juan");
            let (date_text, date_rect) = slot.expect("fecha visible");
            assert_eq!(date_text, date);
            assert!(w > 0.0);
            assert!(
                date_rect.x >= rect.x + w + 7.99,
                "hueco entre saludo y fecha"
            );
            assert!(date_rect.x + date_rect.w <= rect.x + rect.w + 0.01);
            assert_eq!(date_rect.y, rect.y);
            assert_eq!(date_rect.h, rect.h);

            // Nombre muy largo: el saludo se trunca con elipsis y la fecha sigue entera.
            let long = format!("Buenas tardes, {}", "W".repeat(24));
            let (greeting, w, slot) = home_header_slots(painter, rect, &long, date);
            assert!(greeting.ends_with('…'), "saludo truncado: {greeting}");
            let date_natural = painter.measure_text(date, 11.5, 500);
            assert!(w <= rect.w - date_natural - 8.0 + 0.01);
            let (date_text, date_rect) = slot.expect("fecha visible con nombre largo");
            assert_eq!(date_text, date);
            assert!(date_rect.x >= rect.x + w + 7.99);
            assert!(date_rect.x + date_rect.w <= rect.x + rect.w + 0.01);

            // Sin fecha, el saludo usa todo el ancho; sin saludo, la fecha va al inicio.
            let long = format!("Buenas tardes, {}", "W".repeat(24));
            let (greeting, _, slot) = home_header_slots(painter, rect, &long, "");
            assert!(slot.is_none());
            let natural = painter.measure_text(&long, 13.0, 600);
            if natural <= rect.w {
                assert_eq!(greeting, long);
            } else {
                assert!(greeting.ends_with('…'));
            }
            let (greeting, w, slot) = home_header_slots(painter, rect, "", date);
            assert!(greeting.is_empty() && w == 0.0);
            let (date_text, date_rect) = slot.expect("fecha sin saludo");
            assert_eq!(date_text, date);
            assert_eq!(date_rect.x, rect.x);

            // Saludo largo y fecha larguísima: ambos se truncan y la fecha conserva su mitad.
            let huge = "lunes, 30 de septiembre de 2026, festivo local y puente";
            let (greeting, w, slot) = home_header_slots(painter, rect, &long, huge);
            assert!(greeting.ends_with('…'));
            assert!(w > 0.0 && w <= rect.w * 0.5 + 0.01);
            let (date_text, date_rect) = slot.expect("fecha truncada");
            assert!(date_text.ends_with('…'));
            assert!(painter.measure_text(&date_text, 11.5, 500) <= date_rect.w + 0.01);
            assert!(date_rect.x >= rect.x + w + 7.99);
            assert!(date_rect.x + date_rect.w <= rect.x + rect.w + 0.01);
            Ok(())
        })
    });
}

/// Ejecuta `draw` con un `Painter` real sobre un bitmap (Direct2D + DirectWrite).
fn con_painter<R>(width: u32, height: u32, draw: impl FnOnce(&mut Painter<'_>) -> Result<R>) -> R {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().expect("DirectWrite");
    let target = BitmapTarget::new(width, height).expect("bitmap");
    let result = std::cell::RefCell::new(None);
    target
        .draw(|rt| {
            crate::paint_target(rt, &dwrite, 1.0, |painter| {
                *result.borrow_mut() = Some(draw(painter)?);
                Ok(())
            })?;
            Ok(())
        })
        .expect("dibujo");
    result.into_inner().expect("pintado")
}

#[test]
fn slim_muestra_hora_y_fecha_apiladas_en_es_y_en_12h_y_24h() {
    let clocks = ["16:37", "00:05", "23:59", "4:37 PM", "12:59 PM", "11:05 AM"];
    let dates = [
        "lun 24 dic",
        "mié 24 sept",
        "sáb 30 sept",
        "jue 31 dic",
        "mar 01 feb",
        "Mon 24 Dec",
        "Wed 24 Sep",
        "Sat 30 Sep",
        "Thu 31 Dec",
        "Tue 01 Feb",
    ];
    for clock in clocks {
        for date in dates {
            let layout = con_painter(96, 32, |painter| {
                Ok(pair_layout(
                    painter,
                    Shape::SLIM.width,
                    Shape::SLIM.height,
                    clock,
                    date,
                    &slim_pair_spec(),
                ))
            });
            let (Some(c_rect), Some(d_rect)) = (layout.clock, layout.date) else {
                panic!("{clock} / {date}: falta hora o fecha en Slim");
            };
            assert_eq!(layout.date_text, date, "{clock} / {date}: fecha recortada");
            assert_eq!(layout.clock_text, clock);
            // La fecha va debajo de la hora, sin solaparse y dentro de la pill.
            assert!(
                d_rect.y >= c_rect.y + c_rect.h - 0.01,
                "{clock} / {date}: la fecha no queda debajo de la hora"
            );
            assert!(
                c_rect.y >= 0.0 && d_rect.y + d_rect.h <= Shape::SLIM.height + 0.01,
                "{clock} / {date}: filas fuera de la pill"
            );
            assert!(c_rect.x >= 4.0 && d_rect.x >= 4.0);
            assert!(c_rect.x + c_rect.w <= Shape::SLIM.width - 4.0 + 0.01);
            assert!(d_rect.x + d_rect.w <= Shape::SLIM.width - 4.0 + 0.01);
            // Ambas líneas ocupan el mismo ancho útil: quedan centradas.
            assert!((c_rect.x - d_rect.x).abs() < 0.01);
            assert!((c_rect.w - d_rect.w).abs() < 0.01);
            assert!(layout.clock_size >= 10.0, "{clock} / {date}: hora ilegible");
            assert!(layout.date_size >= 8.0, "{clock} / {date}: fecha ilegible");
        }
    }
}

#[test]
fn slim_pinta_la_fecha_en_es_con_reloj_de_12_horas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().expect("DirectWrite");
    let clock = "4:37 PM";
    let date = "mié 24 sept";
    let layout = con_painter(96, 32, |painter| {
        Ok(pair_layout(
            painter,
            Shape::SLIM.width,
            Shape::SLIM.height,
            clock,
            date,
            &slim_pair_spec(),
        ))
    });
    let date_rect = layout.date.expect("fecha");
    let view = vista(textos(), &[], &[], None, &[], &[], 0.0);
    let view = View {
        clock,
        date,
        ..view
    };
    for theme in [Theme::dark(), Theme::light()] {
        let target = BitmapTarget::new(96 * 2, 32 * 2).expect("bitmap");
        target
            .draw(|rt| {
                crate::paint_target(rt, &dwrite, 2.0, |painter| {
                    draw(painter, &theme, Shape::SLIM, Content::Slim, &view)
                })
            })
            .expect("dibujo");
        let (w, h, pixels) = target.pixels_bgra().expect("pixeles");
        assert_eq!((w, h), (192, 64));
        // En la fila de la fecha debe haber glifos: contraste claro dentro del vidrio.
        let x0 = (date_rect.x * 2.0).floor() as u32;
        let x1 = ((date_rect.x + date_rect.w) * 2.0).ceil().min(192.0) as u32;
        let y0 = (date_rect.y * 2.0).floor() as u32;
        let y1 = ((date_rect.y + date_rect.h) * 2.0).ceil().min(64.0) as u32;
        let (mut min, mut max) = (255u8, 0u8);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                let luma =
                    ((pixels[i] as u16 + pixels[i + 1] as u16 + pixels[i + 2] as u16) / 3) as u8;
                min = min.min(luma);
                max = max.max(luma);
            }
        }
        assert!(
            max.saturating_sub(min) > 40,
            "sin texto visible en la fecha ({theme:?}): min={min} max={max}"
        );
    }
}

#[test]
fn collapsed_larga_mantiene_fecha_y_hora_dentro() {
    let layout = con_painter(150, 38, |painter| {
        Ok(pair_layout(
            painter,
            150.0,
            38.0,
            "12:59 PM",
            "mié 30 sept",
            &collapsed_pair_spec(),
        ))
    });
    let clock = layout.clock.expect("hora");
    let date = layout.date.expect("fecha");
    assert_eq!(layout.date_text, "mié 30 sept");
    assert!(date.y >= clock.y + clock.h - 0.01);
    assert!(clock.y >= 0.0);
    assert!(date.y + date.h <= 38.0 + 0.01);
    assert!(clock.x >= 8.0 && date.x >= 8.0);
    assert!(clock.x + clock.w <= 150.0 - 8.0 + 0.01);
    assert!(date.x + date.w <= 150.0 - 8.0 + 0.01);
}

#[test]
fn anim_interpola_con_ease_out_y_termina_en_sus_extremos() {
    use crate::motion::{Anim, ease_out_soft};
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let anim = Anim::new(t0, 2.0, 6.0, 100);
    assert_eq!(anim.value(t0), 2.0);
    assert!(!anim.finished(t0));
    let mid = anim.value(t0 + Duration::from_millis(50));
    assert!(mid > 2.0 && mid < 6.0);
    assert_eq!(anim.value(t0 + Duration::from_millis(100)), 6.0);
    assert!(anim.finished(t0 + Duration::from_millis(100)));
    // Reapuntar conserva la continuidad y termina en el nuevo destino.
    let mut anim = anim;
    let t1 = t0 + Duration::from_millis(50);
    let before = anim.value(t1);
    anim.retarget(t1, 0.0, 100);
    assert!((anim.value(t1) - before).abs() < 0.001);
    assert_eq!(anim.value(t1 + Duration::from_millis(100)), 0.0);
    // Curva suave: sin salto en el arranque ni al final.
    assert_eq!(ease_out_soft(0.0), 0.0);
    assert!((ease_out_soft(1.0) - 1.0).abs() < 0.0001);
    assert!(ease_out_soft(0.05) < 0.05);
    let mut prev = 0.0;
    for step in 0..=100 {
        let value = ease_out_soft(step as f32 / 100.0);
        assert!(value >= prev);
        prev = value;
    }
}

#[test]
fn shell_acepta_niveles_de_hover_interpolados() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().expect("DirectWrite");
    let shape = Shape::for_tab(TabId::Home);
    let mut shell = ShellView::new(TabId::Home);
    shell.title = "Inicio";
    let levels = [0.5_f32; 13];
    shell.hover_levels = &levels;
    let target =
        BitmapTarget::new((shape.width * 2.0) as u32, (shape.height * 2.0) as u32).expect("bitmap");
    let mut hits = None;
    target
        .draw(|rt| {
            hits = Some(
                crate::paint_target(rt, &dwrite, 2.0, |painter| {
                    draw_shell(painter, &Theme::dark(), shape, &shell).map(|_| ())
                })
                .expect("shell"),
            );
            Ok(())
        })
        .expect("dibujo");
    let hits = hits.expect("hits");
    assert!(hits.regions().iter().any(|region| region.id == SETTINGS));
    assert_eq!(
        hits.regions()
            .iter()
            .filter(|region| region.id == TAB)
            .count(),
        TABS.len()
    );
}

/// Capturas manuales de la pill slim (r24, fecha debajo de la hora):
/// `cargo test -p dux-ui capturas_r24_pill -- --ignored`.
#[test]
#[ignore = "genera capturas de la pill en capturas-pill-r24/"]
fn capturas_r24_pill() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::path::Path;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-pill-r24");
    std::fs::create_dir_all(&dir).expect("crear carpeta de capturas");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 4.0_f32;
    let casos = [
        ("es-24h", "16:37", "mié 24 sept"),
        ("es-12h", "4:37 PM", "mié 24 sept"),
        ("en-24h", "16:37", "Wed 24 Sep"),
        ("en-12h", "4:37 PM", "Wed 24 Sep"),
        ("es-solo-hora", "16:37", ""),
        ("es-solo-fecha", "", "mié 24 sept"),
    ];
    for (modo, theme, fondo) in [
        ("oscuro", Theme::dark(), Rgba(36, 40, 52, 255)),
        ("claro", Theme::light(), Rgba(196, 202, 214, 255)),
    ] {
        for (clave, clock, date) in casos {
            let base = vista(textos(), &[], &[], None, &[], &[], 0.0);
            let view = View {
                clock,
                date,
                toast: None,
                ..base
            };
            for (forma, contenido, prefijo) in [
                (Shape::SLIM, Content::Slim, "pill-slim"),
                (Shape::COLLAPSED, Content::Collapsed, "pill-collapsed"),
            ] {
                let width = (forma.width * scale).round() as u32;
                let height = (forma.height * scale).round() as u32;
                let target = BitmapTarget::new(width, height).expect("bitmap");
                target
                    .draw(|rt| {
                        crate::paint_target(rt, &dwrite, scale, |painter| {
                            painter.clear(fondo);
                            draw(painter, &theme, forma, contenido, &view)
                        })
                    })
                    .expect("dibujo");
                target
                    .save_png(&dir.join(format!("{prefijo}-{clave}-{modo}.png")))
                    .expect("guardar PNG");
            }
        }
    }
}

/// Capturas manuales de la isla en transición (r23):
/// `cargo test -p dux-ui capturas_r23_isla_motion -- --ignored`.
#[test]
#[ignore = "genera capturas de transiciones de la isla en capturas-fluidez-r23/"]
fn capturas_r23_isla_motion() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::path::Path;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-fluidez-r23");
    std::fs::create_dir_all(&dir).expect("crear carpeta de capturas");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 2.0_f32;
    let shape = Shape::for_tab(TabId::Home);
    let width = (shape.width * scale).round() as u32;
    let height = (shape.height * scale).round() as u32;
    let tiles = tiles_ejemplo();
    let clima = clima_ejemplo();
    let eventos = eventos_ejemplo();
    let tareas = tareas_ejemplo();
    let view = vista(textos(), &tareas, &tiles, Some(&clima), &eventos, &[], 0.0);
    let view = View {
        clock: "16:37",
        date: "mié 24 sept",
        ..view
    };
    let guardar = |theme: &Theme, fondo: Rgba, shell: &ShellView<'_>, mix: f32, name: &str| {
        let target = BitmapTarget::new(width, height).expect("bitmap");
        target
            .draw(|rt| {
                crate::paint_target(rt, &dwrite, scale, |painter| {
                    painter.clear(fondo);
                    let area = draw_shell(painter, theme, shape, shell)?;
                    let dy = (1.0 - mix) * 12.0;
                    painter.push_clip(area);
                    let result = painter.with_opacity(area, mix, |painter| {
                        painter.with_translate(area.x, area.y + dy, |painter| {
                            draw_home(painter, theme, (area.w, area.h), &view)
                        })
                    });
                    painter.pop_clip();
                    result.map(|_| ())
                })
            })
            .expect("dibujo");
        target.save_png(&dir.join(name)).expect("guardar PNG");
    };
    for (modo, theme, fondo) in [
        ("oscuro", Theme::dark(), Rgba(36, 40, 52, 255)),
        ("claro", Theme::light(), Rgba(196, 202, 214, 255)),
    ] {
        // Entrada de contenido al cambiar de pestaña: 0 %, 50 % y 100 %.
        let shell = ShellView {
            active: TabId::Home,
            title: "Inicio",
            title_anim: 1.0,
            ..ShellView::new(TabId::Home)
        };
        for (pct, mix) in [("00", 0.0_f32), ("50", 0.5), ("100", 1.0)] {
            guardar(
                &theme,
                fondo,
                &shell,
                mix,
                &format!("isla-contenido-{pct}-{modo}.png"),
            );
        }
        // Hover de la pestaña Tareas al 50 % y al 100 % (el título acompaña).
        let mut levels_half = [0.0_f32; 13];
        levels_half[1] = 0.5;
        let shell_hover = ShellView {
            active: TabId::Home,
            hover: Some(TabId::Running),
            title: "Tareas",
            title_anim: 0.5,
            hover_levels: &levels_half,
            ..ShellView::new(TabId::Home)
        };
        guardar(
            &theme,
            fondo,
            &shell_hover,
            1.0,
            &format!("isla-hover-50-{modo}.png"),
        );
        let mut levels_full = [0.0_f32; 13];
        levels_full[1] = 1.0;
        let shell_hover = ShellView {
            title_anim: 1.0,
            hover_levels: &levels_full,
            ..shell_hover
        };
        guardar(
            &theme,
            fondo,
            &shell_hover,
            1.0,
            &format!("isla-hover-100-{modo}.png"),
        );
    }
}

/// Medida manual del coste por fotograma en build debug (BitmapTarget):
/// `cargo test -p dux-ui coste_de_pintado_r23 -- --ignored --nocapture`.
#[test]
#[ignore = "mide milisegundos por fotograma en debug"]
fn coste_de_pintado_r23() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::time::Instant;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 2.0_f32;
    let theme = Theme::dark();
    // Pill slim.
    let slim_view = vista(textos(), &[], &[], None, &[], &[], 0.0);
    let slim_view = View {
        clock: "4:37 PM",
        date: "mié 24 sept",
        ..slim_view
    };
    let slim = BitmapTarget::new(192, 48).expect("bitmap");
    let frames = 200;
    let start = Instant::now();
    for _ in 0..frames {
        slim.draw(|rt| {
            crate::paint_target(rt, &dwrite, scale, |painter| {
                painter.clear(Rgba(36, 40, 52, 255));
                draw(painter, &theme, Shape::SLIM, Content::Slim, &slim_view)
            })
        })
        .expect("dibujo");
    }
    eprintln!(
        "slim 96x24@2x: {:.3} ms/frame ({frames} frames)",
        start.elapsed().as_secs_f64() * 1000.0 / frames as f64
    );
    // Inicio expandido con shell y contenido.
    let tiles = tiles_ejemplo();
    let clima = clima_ejemplo();
    let eventos = eventos_ejemplo();
    let tareas = tareas_ejemplo();
    let home = vista(textos(), &tareas, &tiles, Some(&clima), &eventos, &[], 0.0);
    let shape = Shape::for_tab(TabId::Home);
    let target = BitmapTarget::new((shape.width * scale) as u32, (shape.height * scale) as u32)
        .expect("bitmap");
    let shell = ShellView {
        active: TabId::Home,
        title: "Inicio",
        ..ShellView::new(TabId::Home)
    };
    let frames = 100;
    let start = Instant::now();
    for _ in 0..frames {
        target
            .draw(|rt| {
                crate::paint_target(rt, &dwrite, scale, |painter| {
                    painter.clear(Rgba(36, 40, 52, 255));
                    let area = draw_shell(painter, &theme, shape, &shell)?;
                    painter.push_clip(area);
                    let result = painter.with_translate(area.x, area.y, |painter| {
                        draw_home(painter, &theme, (area.w, area.h), &home)
                    });
                    painter.pop_clip();
                    result.map(|_| ())
                })
            })
            .expect("dibujo");
    }
    eprintln!(
        "inicio 460x312@2x: {:.3} ms/frame ({frames} frames)",
        start.elapsed().as_secs_f64() * 1000.0 / frames as f64
    );
}

/// Capturas manuales de Inicio (r22): `cargo test -p dux-ui capturas_r22_home -- --ignored`.
#[test]
#[ignore = "genera capturas de Inicio en capturas-home-r22/"]
fn capturas_r22_home() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use std::path::Path;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-home-r22");
    std::fs::create_dir_all(&dir).expect("crear carpeta de capturas");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let scale = 2.0_f32;
    let guardar = |theme: &Theme, view: &View<'_>, name: &str| {
        let shape = Shape::for_tab(TabId::Home);
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let target = BitmapTarget::new(width, height).expect("bitmap");
        target
            .draw(|render_target| {
                crate::paint_target(render_target, &dwrite, scale, |painter| {
                    draw(painter, theme, shape, Content::Expanded, view)
                })
            })
            .expect("dibujo");
        target.save_png(&dir.join(name)).expect("guardar PNG");
    };
    let tiles = tiles_ejemplo();
    let sin_datos = tiles_sin_datos();
    let clima = clima_ejemplo();
    let eventos = eventos_ejemplo();
    let recientes = recientes_ejemplo();
    let tareas = tareas_ejemplo();
    let blocks = |summary, weather, events, tasks| HomeBlocks {
        summary,
        weather,
        events,
        tasks,
    };
    for (nombre, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Con nombre y todos los bloques.
        let mut all = con_bloques(
            vista(
                textos(),
                &tareas,
                &tiles,
                Some(&clima),
                &eventos,
                &recientes,
                0.0,
            ),
            blocks(true, true, true, true),
        );
        all.greeting = "Buenas tardes, Juan";
        guardar(&theme, &all, &format!("inicio-nombre-{nombre}.png"));

        // Nombre largo (24 caracteres): el saludo se trunca y la fecha sigue visible.
        let mut largo = all;
        largo.greeting = "Buenas tardes, Maximiliano Alejandro";
        guardar(&theme, &largo, &format!("inicio-nombre-largo-{nombre}.png"));

        // Sin clima: los eventos ocupan toda la fila central.
        let sin_clima = con_bloques(
            vista(textos(), &tareas, &tiles, None, &eventos, &recientes, 0.0),
            blocks(true, false, true, true),
        );
        guardar(
            &theme,
            &sin_clima,
            &format!("inicio-sin-clima-{nombre}.png"),
        );

        // Sin eventos: el clima ocupa toda la fila central.
        let sin_eventos = con_bloques(
            vista(
                textos(),
                &tareas,
                &tiles,
                Some(&clima),
                &[],
                &recientes,
                0.0,
            ),
            blocks(true, true, false, true),
        );
        guardar(
            &theme,
            &sin_eventos,
            &format!("inicio-sin-eventos-{nombre}.png"),
        );

        // Sin resumen: los demás bloques suben y se reparten el alto.
        let sin_resumen = con_bloques(
            vista(
                textos(),
                &tareas,
                &[],
                Some(&clima),
                &eventos,
                &recientes,
                0.0,
            ),
            blocks(false, true, true, true),
        );
        guardar(
            &theme,
            &sin_resumen,
            &format!("inicio-sin-resumen-{nombre}.png"),
        );

        // Sin tareas: desaparece la tarjeta inferior.
        let sin_tareas = con_bloques(
            vista(textos(), &[], &tiles, Some(&clima), &eventos, &[], 0.0),
            blocks(true, true, true, false),
        );
        guardar(
            &theme,
            &sin_tareas,
            &format!("inicio-sin-tareas-{nombre}.png"),
        );

        // Todo oculto: solo cabecera con nombre y estado discreto con pista de Ajustes.
        let mut oculto = con_bloques(
            vista(textos(), &[], &sin_datos, None, &[], &[], 0.0),
            blocks(false, false, false, false),
        );
        oculto.greeting = "Buenas tardes, Juan";
        guardar(&theme, &oculto, &format!("inicio-todo-oculto-{nombre}.png"));
    }
}

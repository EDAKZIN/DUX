use super::*;

#[test]
fn formas_base() {
    assert_eq!(Shape::COLLAPSED.width, 150.0);
    assert_eq!(Shape::COLLAPSED.height, 34.0);
    assert_eq!(Shape::COLLAPSED.corner_radius(), 17.0);
    assert_eq!(Shape::SLIM.width, 96.0);
    assert_eq!(Shape::SLIM.height, 24.0);
    assert_eq!(Shape::SLIM.corner_radius(), 12.0);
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
        (TabId::Home, 460.0, 288.0),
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
        // Las cajas de 24 de cada celda no pisan el botón de ajustes.
        let settings_x = shape.width - 14.0 - 32.0 - 8.0 - 32.0;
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
    assert_eq!(home, Rect::new(16.0, 64.0, 428.0, 214.0));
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
    let close = Rect::new(shape.width - 14.0 - 32.0, 24.0, 32.0, 32.0);
    let settings = Rect::new(close.x - 8.0 - 32.0, 24.0, 32.0, 32.0);
    assert!(settings.x >= 0.0);
    assert!(close.x + close.w <= shape.width - 14.0 + 0.001);
    assert!(!settings.contains(close.x, 34.0));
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
    assert_eq!(mid.height, 142.0);
    assert_eq!(mid.radius, 22.5);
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
fn resumen_de_tareas_ocultas() {
    assert_eq!(hidden_tasks(3, 3), None);
    assert_eq!(hidden_tasks(2, 3), None);
    assert_eq!(hidden_tasks(5, 3).as_deref(), Some("+2"));
    assert_eq!(hidden_tasks(7, 4).as_deref(), Some("+3"));
}

#[test]
fn barra_inferior_respeta_las_esquinas() {
    let bar = bottom_bar_rect(Shape::COLLAPSED, 2.0);
    assert_eq!(bar.y, 32.0);
    assert_eq!(bar.h, 2.0);
    assert!((bar.x - 9.0).abs() < 0.01);
    assert!((bar.w - 132.0).abs() < 0.01);

    let slim = bottom_bar_rect(Shape::SLIM, 2.0);
    assert!((slim.x - 5.37).abs() < 0.02);
    assert!((slim.w - 85.26).abs() < 0.02);

    let tiny = bottom_bar_rect(Shape::SLIM, 40.0);
    assert_eq!(tiny.h, 24.0);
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
    let texts = Texts {
        home: "Inicio",
        tasks: "Tareas",
        no_tasks: "Sin tareas",
        empty_hint: "Nada",
        view_tasks: "Ver tareas",
        cancel_all: "Cancelar todas",
        active_tasks: "1 tarea activa",
    };
    let mut view = View {
        clock: "12:00",
        date: "",
        tab: Tab::Home,
        tasks: std::slice::from_ref(&task),
        toast: None,
        phase: 0.0,
        bar_progress: Some(0.55),
        texts,
    };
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

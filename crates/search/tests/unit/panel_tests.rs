use super::*;
use dux_contracts::search::SearchProvider;

/// Avanza el panel hasta que la consulta en segundo plano y los índices estén al día.
fn esperar(panel: &mut SearchPanel) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        panel.tick();
        let vacia = panel.query().trim().is_empty();
        let al_dia = !panel.searching
            && (vacia
                || (!panel.service.is_indexing()
                    && panel.service.index_version() == panel.index_version));
        if al_dia {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "la consulta en segundo plano no terminó a tiempo"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

struct Fake {
    results: Vec<SearchResult>,
}

impl SearchProvider for Fake {
    fn kind(&self) -> SearchKind {
        SearchKind::Other
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.results
            .iter()
            .filter(|result| result.title.to_lowercase().contains(&needle))
            .take(limit)
            .cloned()
            .collect()
    }
}

fn result(id: &str, title: &str, launch: &str, score: f32) -> SearchResult {
    SearchResult {
        id: id.into(),
        title: title.into(),
        subtitle: String::new(),
        kind: SearchKind::App,
        score,
        launch: launch.into(),
    }
}

fn typed(id: &str, kind: SearchKind, score: f32) -> SearchResult {
    SearchResult {
        id: id.into(),
        title: id.into(),
        subtitle: String::new(),
        kind,
        score,
        launch: format!("launch:{id}"),
    }
}

fn panel() -> SearchPanel {
    let mut service = SearchService::new();
    service.register(Box::new(Fake {
        results: vec![
            result("alpha", "alpha", "C:\\alpha.lnk", 0.9),
            result("beta", "beta", "C:\\beta.lnk", 0.8),
            result("gamma", "gamma", "tool:gamma", 0.7),
        ],
    }));
    SearchPanel::new(service)
}

/// Panel con un resultado de cada tipo; ese tipo se busca con el texto "x".
fn panel_mixto() -> SearchPanel {
    let mut service = SearchService::new();
    service.register(Box::new(Fake {
        results: vec![
            typed("app-x", SearchKind::App, 0.9),
            typed("file-x", SearchKind::File, 0.8),
            typed("setting-x", SearchKind::Setting, 0.7),
            typed("tool-x", SearchKind::Tool, 0.6),
            typed("other-x", SearchKind::Other, 0.5),
            typed("web-x", SearchKind::Web, 0.1),
        ],
    }));
    SearchPanel::new(service)
}

#[test]
fn set_query_busca_y_selecciona_el_primero() {
    let mut panel = panel();
    panel.set_query("a");
    esperar(&mut panel);
    let ids: Vec<&str> = panel.results().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["alpha", "beta", "gamma"]);
    assert_eq!(panel.selected(), Some(0));
    assert_eq!(
        panel.activate_selected(),
        Some(PanelAction::Open("C:\\alpha.lnk".into()))
    );
}

#[test]
fn move_selection_cambia_y_limita() {
    let mut panel = panel();
    panel.set_query("a");
    esperar(&mut panel);
    assert!(!panel.move_selection(-1));
    assert_eq!(panel.selected(), Some(0));
    assert!(panel.move_selection(1));
    assert_eq!(panel.selected(), Some(1));
    assert_eq!(
        panel.activate_selected(),
        Some(PanelAction::Open("C:\\beta.lnk".into()))
    );
    assert!(panel.move_selection(5));
    assert_eq!(panel.selected(), Some(2));
    assert!(!panel.move_selection(1));
    assert_eq!(panel.selected(), Some(2));
    assert!(panel.move_selection(-1));
    assert_eq!(panel.selected(), Some(1));
}

#[test]
fn lista_vacia_no_selecciona_ni_activa() {
    let mut panel = panel();
    panel.set_query("zzz");
    esperar(&mut panel);
    assert!(panel.results().is_empty());
    assert_eq!(panel.selected(), None);
    assert_eq!(panel.activate_selected(), None);
    assert!(!panel.move_selection(1));
    assert!(!panel.move_selection(-1));
    assert!(!panel.key(VK_DOWN, false, false));
    assert!(!panel.key(VK_RETURN, false, false));
    assert_eq!(panel.take_action(), None);
}

#[test]
fn enter_devuelve_la_accion_seleccionada() {
    let mut panel = panel();
    panel.set_query("a");
    esperar(&mut panel);
    assert!(panel.key(VK_DOWN, false, false));
    assert_eq!(panel.selected(), Some(1));
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(
        panel.take_action(),
        Some(PanelAction::Open("C:\\beta.lnk".into()))
    );
    assert_eq!(panel.take_action(), None);
}

#[test]
fn enter_sin_resultados_no_hace_nada() {
    let mut panel = panel();
    assert!(!panel.key(VK_RETURN, false, false));
    panel.set_query("zzz");
    esperar(&mut panel);
    assert!(!panel.key(VK_RETURN, false, false));
    assert_eq!(panel.take_action(), None);
}

#[test]
fn pegar_recalcula_y_selecciona() {
    let mut panel = panel();
    assert!(!panel.paste(""));
    assert!(!panel.paste("\r"));
    assert!(panel.paste("al"));
    esperar(&mut panel);
    assert_eq!(panel.query(), "al");
    assert_eq!(panel.results().len(), 1);
    assert_eq!(panel.selected(), Some(0));
    assert_eq!(
        panel.activate_selected(),
        Some(PanelAction::Open("C:\\alpha.lnk".into()))
    );
}

#[test]
fn escribir_y_borrar_actualiza_resultados() {
    let mut panel = panel();
    assert!(panel.char_input('a'));
    esperar(&mut panel);
    assert_eq!(panel.query(), "a");
    assert_eq!(panel.results().len(), 3);
    assert!(panel.char_input('l'));
    esperar(&mut panel);
    assert_eq!(panel.results().len(), 1);
    assert!(panel.key(VK_BACK, false, false));
    esperar(&mut panel);
    assert_eq!(panel.query(), "a");
    assert_eq!(panel.results().len(), 3);
    assert_eq!(panel.selected(), Some(0));
    assert!(panel.key(VK_BACK, false, false));
    assert_eq!(panel.query(), "");
    assert!(panel.results().is_empty());
    assert_eq!(panel.selected(), None);
}

#[test]
fn seleccion_vuelve_al_primero_al_cambiar_texto() {
    let mut panel = panel();
    panel.set_query("a");
    esperar(&mut panel);
    assert!(panel.move_selection(2));
    assert_eq!(panel.selected(), Some(2));
    assert!(panel.char_input('l'));
    esperar(&mut panel);
    assert_eq!(panel.query(), "al");
    assert_eq!(panel.selected(), Some(0));
}

#[test]
fn la_caja_siempre_tiene_foco() {
    let panel = panel();
    assert!(panel.is_typing());
}

#[test]
fn copiar_deshacer_y_rehacer() {
    let mut panel = panel();
    panel.set_query("alpha");
    esperar(&mut panel);
    assert_eq!(panel.copy(), None);
    assert!(panel.key(VK_A, true, false));
    assert_eq!(panel.copy().as_deref(), Some("alpha"));
    assert!(panel.key(VK_A, true, false));

    panel.set_query("");
    assert!(panel.char_input('a'));
    assert!(panel.char_input('b'));
    assert_eq!(panel.query(), "ab");
    assert!(panel.key(VK_Z, true, false));
    esperar(&mut panel);
    assert_eq!(panel.query(), "a");
    assert_eq!(panel.results().len(), 3);
    assert!(panel.key(VK_Y, true, false));
    esperar(&mut panel);
    assert_eq!(panel.query(), "ab");
    assert!(panel.key(VK_END, false, false));
    assert!(panel.key(VK_BACK, false, false));
    esperar(&mut panel);
    assert_eq!(panel.query(), "a");
    assert!(panel.key(VK_Z, true, false));
    esperar(&mut panel);
    assert_eq!(panel.query(), "ab");
    assert!(panel.key(VK_Z, true, true));
    esperar(&mut panel);
    assert_eq!(panel.query(), "a");
}

#[test]
fn filtro_por_tipo_muestra_solo_su_categoria() {
    let all = vec![
        typed("app", SearchKind::App, 0.9),
        typed("file", SearchKind::File, 0.8),
        typed("setting", SearchKind::Setting, 0.7),
        typed("tool", SearchKind::Tool, 0.6),
        typed("other", SearchKind::Other, 0.5),
        typed("web", SearchKind::Web, 0.4),
    ];
    let ids = |filter: SearchFilter| -> Vec<String> {
        visible_results(&all, filter)
            .into_iter()
            .map(|result| result.id)
            .collect()
    };
    assert_eq!(
        ids(SearchFilter::All),
        vec!["app", "file", "setting", "tool", "other", "web"]
    );
    assert_eq!(ids(SearchFilter::Apps), vec!["app"]);
    assert_eq!(ids(SearchFilter::Files), vec!["file"]);
    assert_eq!(ids(SearchFilter::Settings), vec!["setting"]);
    assert_eq!(ids(SearchFilter::Tools), vec!["tool"]);
    assert_eq!(ids(SearchFilter::Web), vec!["web"]);
    assert_eq!(FILTERS.len(), 6);
    assert!(SearchFilter::All.accepts(SearchKind::Other));
    assert!(SearchFilter::Apps.accepts(SearchKind::App));
    assert!(!SearchFilter::Apps.accepts(SearchKind::File));
    assert!(!SearchFilter::Web.accepts(SearchKind::App));
}

#[test]
fn todo_agrupa_por_secciones_con_web_al_final() {
    // Llegan desordenados por tipo: la vista debe agruparlos en orden de sección.
    let all = vec![
        typed("web", SearchKind::Web, 0.9),
        typed("app", SearchKind::App, 0.5),
        typed("file", SearchKind::File, 0.6),
        typed("tool", SearchKind::Tool, 0.4),
        typed("setting", SearchKind::Setting, 0.3),
        typed("other", SearchKind::Other, 0.2),
    ];
    let visible = visible_results(&all, SearchFilter::All);
    let ids: Vec<&str> = visible.iter().map(|result| result.id.as_str()).collect();
    assert_eq!(ids, vec!["app", "file", "setting", "tool", "other", "web"]);
    let entries = build_entries(&visible, SearchFilter::All);
    assert_eq!(
        entries,
        vec![
            Entry::Header(Section::Apps),
            Entry::Result(0),
            Entry::Header(Section::Files),
            Entry::Result(1),
            Entry::Header(Section::Settings),
            Entry::Result(2),
            Entry::Header(Section::Tools),
            Entry::Result(3),
            Entry::Header(Section::Other),
            Entry::Result(4),
            Entry::Header(Section::Web),
            Entry::Result(5),
        ]
    );

    // Dentro de una sección se conserva el orden de llegada (puntuación).
    let solo_apps = vec![
        typed("app-alta", SearchKind::App, 0.9),
        typed("file", SearchKind::File, 0.8),
        typed("app-baja", SearchKind::App, 0.2),
    ];
    let visible = visible_results(&solo_apps, SearchFilter::All);
    let ids: Vec<&str> = visible.iter().map(|result| result.id.as_str()).collect();
    assert_eq!(ids, vec!["app-alta", "app-baja", "file"]);
    assert_eq!(
        build_entries(&visible, SearchFilter::All),
        vec![
            Entry::Header(Section::Apps),
            Entry::Result(0),
            Entry::Result(1),
            Entry::Header(Section::Files),
            Entry::Result(2),
        ]
    );

    // Sin resultados de una sección no se dibuja su encabezado.
    let entries = build_entries(&solo_apps[..1], SearchFilter::All);
    assert_eq!(
        entries,
        vec![Entry::Header(Section::Apps), Entry::Result(0)]
    );

    // Un filtro concreto no lleva encabezados.
    let files = visible_results(&all, SearchFilter::Files);
    assert_eq!(files.len(), 1);
    assert_eq!(
        build_entries(&files, SearchFilter::Files),
        vec![Entry::Result(0)]
    );
}

#[test]
fn navegacion_salta_encabezados_y_mantiene_visible_la_seleccion() {
    let entries = vec![
        Entry::Header(Section::Apps),
        Entry::Result(0),
        Entry::Header(Section::Files),
        Entry::Result(1),
        Entry::Result(2),
        Entry::Header(Section::Web),
        Entry::Result(3),
    ];
    let row_h = 48.0;
    // Encabezados de 22 y filas de 48: Result 2 empieza en 22 + 48 + 22 + 48 = 140.
    assert_eq!(
        entries_height(&entries, row_h),
        22.0 + 48.0 + 22.0 + 48.0 + 48.0 + 22.0 + 48.0
    );
    assert_eq!(result_bounds(&entries, 0, row_h), Some((22.0, 70.0)));
    assert_eq!(result_bounds(&entries, 2, row_h), Some((140.0, 188.0)));
    assert_eq!(result_bounds(&entries, 3, row_h), Some((210.0, 258.0)));
    assert_eq!(result_bounds(&entries, 9, row_h), None);

    let content = entries_height(&entries, row_h);
    let viewport = 100.0;
    // Seleccionar la última fila baja el scroll lo justo para verla entera.
    let (top, bottom) = result_bounds(&entries, 3, row_h).unwrap();
    let scroll = scroll_for_row(0.0, top, bottom, content, viewport);
    assert_eq!(scroll, bottom - viewport);
    assert!(top >= scroll && bottom <= scroll + viewport + 0.001);
    // Volver a la primera fila sube el scroll hasta su borde superior.
    let (top, bottom) = result_bounds(&entries, 0, row_h).unwrap();
    let scroll = scroll_for_row(scroll, top, bottom, content, viewport);
    assert_eq!(scroll, top);
    // Sin desbordamiento el scroll queda en cero.
    assert_eq!(scroll_for_row(0.0, 22.0, 70.0, 96.0, 100.0), 0.0);
}

#[test]
fn filtro_en_panel_agrupa_y_navega_sobre_los_resultados_visibles() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    let ids: Vec<&str> = panel.results().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["app-x", "file-x", "setting-x", "tool-x", "other-x", "web-x"]
    );
    assert_eq!(panel.filter(), SearchFilter::All);
    assert_eq!(panel.selected(), Some(0));

    // La flecha recorre solo filas de resultado, saltando encabezados.
    assert!(panel.key(VK_DOWN, false, false));
    assert_eq!(panel.selected(), Some(1));
    assert_eq!(
        panel.activate_selected(),
        Some(PanelAction::Open("launch:file-x".into()))
    );
    assert!(panel.move_selection(4));
    assert_eq!(panel.selected(), Some(5));
    assert!(!panel.move_selection(1));
    assert_eq!(panel.selected(), Some(5));

    // Cambiar de filtro reinicia selección y scroll y no reordena los demás.
    panel.list.scroll = 80.0;
    assert!(panel.set_filter(SearchFilter::Files));
    let ids: Vec<&str> = panel.results().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["file-x"]);
    assert_eq!(panel.selected(), Some(0));
    assert_eq!(panel.list.scroll, 0.0);

    // Un filtro sin coincidencias queda vacío y no activa nada.
    assert!(panel.set_filter(SearchFilter::Web));
    let mut solo_apps = SearchPanel::new({
        let mut service = SearchService::new();
        service.register(Box::new(Fake {
            results: vec![typed("app-x", SearchKind::App, 0.9)],
        }));
        service
    });
    solo_apps.set_query("x");
    esperar(&mut solo_apps);
    assert!(solo_apps.set_filter(SearchFilter::Files));
    assert!(solo_apps.results().is_empty());
    assert_eq!(solo_apps.selected(), None);
    assert!(!solo_apps.key(VK_RETURN, false, false));
    assert_eq!(solo_apps.take_action(), None);
}

#[test]
fn enter_con_filtro_herramientas_y_web_abre_su_resultado() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);

    // Filtro Herramientas (índice 4 en FILTERS).
    assert!(panel.select_filter(4));
    assert_eq!(panel.filter(), SearchFilter::Tools);
    assert_eq!(panel.results().len(), 1);
    assert_eq!(panel.selected(), Some(0));
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(
        panel.take_action(),
        Some(PanelAction::Open("launch:tool-x".into()))
    );
    assert_eq!(panel.take_action(), None);

    // Filtro Web (índice 5 en FILTERS).
    assert!(panel.select_filter(5));
    assert_eq!(panel.filter(), SearchFilter::Web);
    assert_eq!(panel.results().len(), 1);
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(
        panel.take_action(),
        Some(PanelAction::Open("launch:web-x".into()))
    );

    // Un índice fuera de FILTERS no cambia nada.
    assert!(!panel.select_filter(9));
    assert_eq!(panel.filter(), SearchFilter::Web);
}

#[test]
fn clic_en_chip_cambia_el_filtro_sin_abrir_nada() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    panel.filter_rects = FILTERS
        .iter()
        .enumerate()
        .map(|(index, _)| Rect::new(10.0 + index as f32 * 50.0, 50.0, 44.0, 22.0))
        .collect();
    // Chip de Archivos (índice 2) con el puntero dentro.
    let x = 10.0 + 2.0 * 50.0 + 5.0;
    assert_eq!(panel.click(x, 55.0), None);
    assert_eq!(panel.filter(), SearchFilter::Files);
    let ids: Vec<&str> = panel.results().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["file-x"]);
    // Repetir en el chip activo no cambia nada ni devuelve acción.
    assert_eq!(panel.click(x, 55.0), None);
    assert_eq!(panel.filter(), SearchFilter::Files);
}

/// Simula la geometría que deja `draw_embedded` para probar clics sin Direct2D.
fn con_lista(panel: &mut SearchPanel, size: (f32, f32)) {
    panel.view_size = size;
    panel.row_h = EMBED_ROW_H;
    panel.list_rect = Rect::new(20.0, 86.0, 480.0, 160.0);
    panel.viewport_h = 160.0;
    panel.input_rect = Rect::new(14.0, 6.0, 480.0, 42.0);
}

fn opcion_rect(panel: &SearchPanel, option: MenuOption) -> Rect {
    panel
        .menu_rects
        .iter()
        .find(|(candidate, _)| *candidate == option)
        .map(|(_, rect)| *rect)
        .expect("opción del menú")
}

fn click_opcion(panel: &mut SearchPanel, option: MenuOption) -> Option<PanelAction> {
    let rect = opcion_rect(panel, option);
    panel.click(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn panel_dos_archivos() -> SearchPanel {
    let mut service = SearchService::new();
    service.register(Box::new(Fake {
        results: vec![
            typed("file-a", SearchKind::File, 0.9),
            typed("file-b", SearchKind::File, 0.8),
        ],
    }));
    let mut panel = SearchPanel::new(service);
    panel.set_query("file");
    esperar(&mut panel);
    panel.set_filter(SearchFilter::Files);
    panel
}

#[test]
fn clic_en_archivo_abre_menu_y_cada_opcion_devuelve_su_accion() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Files));
    con_lista(&mut panel, (528.0, 262.0));
    let path = "launch:file-x";
    let x = panel.list_rect.x + 40.0;
    let y = panel.list_rect.y + 10.0;

    assert_eq!(panel.click(x, y), None);
    assert!(panel.menu_open());
    assert_eq!(panel.menu_row(), Some(0));
    assert_eq!(panel.selected(), Some(0));
    let options: Vec<MenuOption> = panel.menu_rects.iter().map(|(option, _)| *option).collect();
    assert_eq!(
        options,
        vec![MenuOption::Open, MenuOption::Reveal, MenuOption::CopyPath]
    );
    // Enter/activate_selected siguen abriendo directamente aunque el menú esté abierto.
    assert_eq!(
        panel.activate_selected(),
        Some(PanelAction::Open(path.into()))
    );

    assert_eq!(
        click_opcion(&mut panel, MenuOption::Reveal),
        Some(PanelAction::Reveal(path.into()))
    );
    assert!(!panel.menu_open());

    assert_eq!(panel.click(x, y), None);
    assert_eq!(
        click_opcion(&mut panel, MenuOption::CopyPath),
        Some(PanelAction::Copy(path.into()))
    );
    assert!(!panel.menu_open());

    assert_eq!(panel.click(x, y), None);
    assert_eq!(
        click_opcion(&mut panel, MenuOption::Open),
        Some(PanelAction::Open(path.into()))
    );
    assert!(!panel.menu_open());
}

#[test]
fn menu_en_app_tiene_dos_opciones_y_abre_ubicacion() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Apps));
    con_lista(&mut panel, (528.0, 262.0));
    let x = panel.list_rect.x + 40.0;
    let y = panel.list_rect.y + 10.0;

    assert_eq!(panel.click(x, y), None);
    assert!(panel.menu_open());
    let options: Vec<MenuOption> = panel.menu_rects.iter().map(|(option, _)| *option).collect();
    assert_eq!(options, vec![MenuOption::Open, MenuOption::Reveal]);
    assert_eq!(
        click_opcion(&mut panel, MenuOption::Reveal),
        Some(PanelAction::Reveal("launch:app-x".into()))
    );
    assert!(!panel.menu_open());

    assert_eq!(panel.click(x, y), None);
    assert_eq!(
        click_opcion(&mut panel, MenuOption::Open),
        Some(PanelAction::Open("launch:app-x".into()))
    );
}

#[test]
fn clic_fuera_del_menu_lo_cierra_sin_activar_la_fila_de_debajo() {
    let mut panel = panel_dos_archivos();
    con_lista(&mut panel, (528.0, 262.0));
    let x = panel.list_rect.x + 40.0;
    let row0_y = panel.list_rect.y + 10.0;
    let row1_x = panel.list_rect.x + 400.0;
    let row1_y = panel.list_rect.y + EMBED_ROW_H + 10.0;

    // Abre el menú de la primera fila.
    assert_eq!(panel.click(x, row0_y), None);
    assert!(panel.menu_open());
    // Un segundo clic en la misma fila cierra el menú sin acción.
    assert_eq!(panel.click(x, row0_y), None);
    assert!(!panel.menu_open());
    assert_eq!(panel.selected(), Some(0));

    // Reabrir y hacer clic en otra fila (fuera del rectángulo del menú): solo cierra.
    assert_eq!(panel.click(x, row0_y), None);
    assert!(panel.menu_open());
    assert_eq!(panel.click(row1_x, row1_y), None);
    assert!(!panel.menu_open());
    assert_eq!(panel.selected(), Some(0));

    // Un clic en cualquier otro sitio también lo cierra sin activar nada.
    assert_eq!(panel.click(x, row0_y), None);
    assert!(panel.menu_open());
    assert_eq!(panel.click(2.0, 2.0), None);
    assert!(!panel.menu_open());
    assert_eq!(panel.take_action(), None);
}

#[test]
fn escape_cierra_el_menu_y_consume_la_tecla() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Files));
    con_lista(&mut panel, (528.0, 262.0));
    let x = panel.list_rect.x + 40.0;
    let y = panel.list_rect.y + 10.0;

    assert_eq!(panel.click(x, y), None);
    assert!(panel.menu_open());
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(!panel.menu_open());
    // Sin menú, Escape no se consume (la app colapsa la isla).
    assert!(!panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.take_action(), None);
}

#[test]
fn enter_abre_directo_y_cierra_el_menu() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Files));
    con_lista(&mut panel, (528.0, 262.0));
    let x = panel.list_rect.x + 40.0;
    let y = panel.list_rect.y + 10.0;

    assert_eq!(panel.click(x, y), None);
    assert!(panel.menu_open());
    assert!(panel.key(VK_RETURN, false, false));
    assert!(!panel.menu_open());
    assert_eq!(
        panel.take_action(),
        Some(PanelAction::Open("launch:file-x".into()))
    );
    assert_eq!(panel.take_action(), None);
}

#[test]
fn herramientas_ajustes_web_y_otros_abren_directo_con_clic() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    con_lista(&mut panel, (528.0, 262.0));
    let x = panel.list_rect.x + 40.0;
    let y = panel.list_rect.y + 10.0;
    for (filter, expected) in [
        (SearchFilter::Settings, "launch:setting-x"),
        (SearchFilter::Tools, "launch:tool-x"),
        (SearchFilter::Web, "launch:web-x"),
    ] {
        assert!(panel.set_filter(filter));
        assert_eq!(panel.click(x, y), Some(PanelAction::Open(expected.into())));
        assert!(!panel.menu_open());
    }

    // Otros no tiene filtro propio: en Todo lleva encabezado delante de la fila.
    let mut solo_otro = SearchPanel::new({
        let mut service = SearchService::new();
        service.register(Box::new(Fake {
            results: vec![typed("other-x", SearchKind::Other, 0.5)],
        }));
        service
    });
    solo_otro.set_query("x");
    esperar(&mut solo_otro);
    con_lista(&mut solo_otro, (528.0, 262.0));
    assert_eq!(
        solo_otro.click(x, solo_otro.list_rect.y + HEADER_H + 10.0),
        Some(PanelAction::Open("launch:other-x".into()))
    );
    assert!(!solo_otro.menu_open());
}

#[test]
fn filtro_consulta_y_flechas_cierran_el_menu() {
    let mut panel = panel_dos_archivos();
    con_lista(&mut panel, (528.0, 262.0));
    let (x, y) = (panel.list_rect.x + 40.0, panel.list_rect.y + 10.0);
    let abrir = |panel: &mut SearchPanel| {
        assert_eq!(panel.click(x, y), None);
        assert!(panel.menu_open());
    };

    // Cambiar de filtro cierra el menú.
    abrir(&mut panel);
    assert!(panel.set_filter(SearchFilter::Apps));
    assert!(!panel.menu_open());

    // Cambiar la consulta (set_query, escritura o pegar) también lo cierra.
    panel.set_query("file");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Files));
    abrir(&mut panel);
    panel.set_query("file");
    esperar(&mut panel);
    assert!(!panel.menu_open());

    abrir(&mut panel);
    assert!(panel.char_input('a'));
    esperar(&mut panel);
    assert_eq!(panel.query(), "filea");
    assert!(!panel.menu_open());

    panel.set_query("file");
    esperar(&mut panel);
    abrir(&mut panel);
    assert!(panel.paste("x"));
    esperar(&mut panel);
    assert_eq!(panel.query(), "filex");
    assert!(!panel.menu_open());

    // Las flechas cierran el menú y mueven la selección.
    panel.set_query("file");
    esperar(&mut panel);
    abrir(&mut panel);
    assert!(panel.key(VK_DOWN, false, false));
    assert!(!panel.menu_open());
    assert_eq!(panel.selected(), Some(1));

    // `move_selection` directo también cierra el menú aunque no cambie la selección.
    panel.list.selected = Some(0);
    abrir(&mut panel);
    assert!(!panel.move_selection(-1));
    assert!(!panel.menu_open());
}

#[test]
fn tecla_menu_abre_y_cierra_el_menu_del_seleccionado() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Tools));
    con_lista(&mut panel, (528.0, 262.0));
    // Una herramienta no tiene menú de acciones.
    assert!(!panel.key(VK_APPS, false, false));
    assert!(!panel.menu_open());
    assert!(!panel.key(VK_F10, false, true));
    assert!(!panel.menu_open());

    assert!(panel.set_filter(SearchFilter::Apps));
    assert!(panel.key(VK_APPS, false, false));
    assert!(panel.menu_open());
    assert_eq!(panel.menu_row(), Some(0));
    assert!(panel.key(VK_F10, false, true));
    assert!(!panel.menu_open());
    assert!(panel.key(VK_F10, false, true));
    assert!(panel.menu_open());
    assert!(panel.key(VK_APPS, false, false));
    assert!(!panel.menu_open());
}

#[test]
fn menu_se_abre_hacia_arriba_cerca_del_borde_inferior() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Files));
    con_lista(&mut panel, (528.0, 262.0));
    // Fila única pegada al borde inferior: debajo no cabe el menú de 3 opciones.
    panel.list_rect = Rect::new(20.0, 190.0, 480.0, 60.0);
    panel.viewport_h = 60.0;
    assert_eq!(
        panel.click(panel.list_rect.x + 40.0, panel.list_rect.y + 10.0),
        None
    );
    assert!(panel.menu_open());
    let rect = panel.menu_rect;
    assert!(rect.y >= MENU_MARGIN, "no se sale por arriba: {rect:?}");
    assert!(
        rect.y + rect.h <= 262.0 - MENU_MARGIN,
        "no se sale por abajo: {rect:?}"
    );
    assert!(
        rect.y + rect.h <= panel.list_rect.y,
        "debe quedar encima de la fila: {rect:?}"
    );
    assert!(rect.x >= MENU_MARGIN && rect.x + rect.w <= 528.0 - MENU_MARGIN);
    // El menú abierto encima sigue respondiendo clics en sus opciones.
    assert_eq!(
        click_opcion(&mut panel, MenuOption::CopyPath),
        Some(PanelAction::Copy("launch:file-x".into()))
    );
}

fn pintar_embebido(panel: &mut SearchPanel, size: (f32, f32)) -> Option<Vec<dux_ui::Region>> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(size.0 as u32, size.1 as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    let theme = Theme::dark();
    let hits = target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                panel.draw_embedded(painter, &theme, size)
            })
        })
        .ok()?;
    Some(hits.regions().to_vec())
}

#[test]
fn dibujo_embebido_registra_el_menu_de_acciones_encima_de_la_lista() {
    let mut panel = panel_mixto();
    panel.set_query("x");
    esperar(&mut panel);
    assert!(panel.set_filter(SearchFilter::Files));
    let size = (528.0, 262.0);
    let Some(regiones) = pintar_embebido(&mut panel, size) else {
        return;
    };
    assert!(regiones.iter().any(|region| region.id == INPUT_ID));
    assert!(regiones.iter().any(|region| region.id == SEARCH_FILTER));
    let lista_pos = regiones
        .iter()
        .position(|region| region.id == RESULT_ID)
        .expect("fila de archivo registrada");
    assert_eq!(regiones[lista_pos].extra, 0);

    // Clic real en la fila dibujada: abre el menú.
    let fila = regiones[lista_pos].rect;
    assert_eq!(panel.click(fila.x + 40.0, fila.y + 10.0), None);
    assert!(panel.menu_open());

    let Some(regiones) = pintar_embebido(&mut panel, size) else {
        return;
    };
    let acciones: Vec<&dux_ui::Region> = regiones
        .iter()
        .filter(|region| region.id == ACTION_ID)
        .collect();
    let extras: Vec<u64> = acciones.iter().map(|region| region.extra).collect();
    assert_eq!(extras, vec![ACTION_OPEN, ACTION_REVEAL, ACTION_COPY]);
    // Las regiones del menú se registran después de las de la lista.
    let ultima_lista = regiones
        .iter()
        .rposition(|region| region.id == RESULT_ID)
        .expect("lista");
    let primera_accion = regiones
        .iter()
        .position(|region| region.id == ACTION_ID)
        .expect("acciones");
    assert!(primera_accion > ultima_lista);
    // El menú y sus opciones caben dentro del panel.
    let menu = panel.menu_rect;
    assert!(menu.x >= 0.0 && menu.y >= 0.0);
    assert!(menu.x + menu.w <= size.0);
    assert!(menu.y + menu.h <= size.1);
    for accion in &acciones {
        assert!(accion.rect.x >= menu.x && accion.rect.y >= menu.y);
        assert!(accion.rect.x + accion.rect.w <= menu.x + menu.w);
        assert!(accion.rect.y + accion.rect.h <= menu.y + menu.h);
    }
    // Las opciones se pueden pulsar por coordenadas reales.
    let reveal = acciones
        .iter()
        .find(|region| region.extra == ACTION_REVEAL)
        .expect("opción revelar")
        .rect;
    assert_eq!(
        panel.click(reveal.x + reveal.w / 2.0, reveal.y + reveal.h / 2.0),
        Some(PanelAction::Reveal("launch:file-x".into()))
    );
    assert!(!panel.menu_open());
}

struct Slow {
    delay: std::time::Duration,
}

impl SearchProvider for Slow {
    fn kind(&self) -> SearchKind {
        SearchKind::File
    }

    fn query(&self, text: &str, _limit: usize) -> Vec<SearchResult> {
        std::thread::sleep(self.delay);
        vec![typed(text, SearchKind::File, 1.0)]
    }
}

#[test]
fn teclear_no_bloquea_con_proveedor_lento_y_descarta_resultados_viejos() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    let mut service = SearchService::new();
    service.register(Box::new(Slow {
        delay: Duration::from_millis(150),
    }));
    let mut panel = SearchPanel::new(service);
    let wakes = std::sync::Arc::new(AtomicUsize::new(0));
    let waker_wakes = std::sync::Arc::clone(&wakes);
    panel.set_waker(move || {
        waker_wakes.fetch_add(1, Ordering::SeqCst);
    });

    let t = Instant::now();
    assert!(panel.char_input('a'));
    let first = t.elapsed();
    let t = Instant::now();
    assert!(panel.char_input('b'));
    let second = t.elapsed();
    let t = Instant::now();
    assert!(panel.paste("c"));
    let paste = t.elapsed();
    let t = Instant::now();
    panel.set_query("abc");
    let set = t.elapsed();
    println!(
        "teclear con proveedor lento: 1a={first:?} 2a={second:?} paste={paste:?} set_query={set:?}"
    );
    for (name, elapsed) in [
        ("char_input 1a", first),
        ("char_input 2a", second),
        ("paste", paste),
        ("set_query", set),
    ] {
        assert!(
            elapsed < Duration::from_millis(10),
            "{name} bloqueó el hilo de UI: {elapsed:?}"
        );
    }

    // El waker avisa cuando hay resultados; solo se aplica la última consulta.
    let deadline = Instant::now() + Duration::from_secs(10);
    while wakes.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(wakes.load(Ordering::SeqCst) > 0, "el waker no avisó");
    esperar(&mut panel);
    assert_eq!(panel.results().len(), 1);
    assert_eq!(panel.results()[0].title, "abc");
}

#[test]
fn indice_de_archivos_en_segundo_plano_refresca_la_vista() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("dux-search-panel-r21-{nanos}"));
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("informe_2026.pdf"), b"x").unwrap();

    let mut service = SearchService::new();
    service.register_indexed(crate::files::FilesProvider::new(vec![root.clone()]));
    let mut panel = SearchPanel::new(service);
    panel.set_query("informe");
    // La consulta vuelve al instante; el índice de archivos aún se está construyendo.
    assert!(panel.results().is_empty());
    esperar(&mut panel);
    assert_eq!(panel.results().len(), 1);
    assert_eq!(panel.results()[0].title, "informe_2026.pdf");
    std::fs::remove_dir_all(&root).unwrap();
}

//! Panel de búsqueda: caja de texto, lista de resultados y acciones de teclado.
//!
//! `click` usa la geometría de la última vista dibujada (caja de búsqueda y lista) y
//! `draw` registra las mismas zonas como regiones `search.input` y `search.list`.
//! Enter no devuelve el valor directamente porque `key` solo informa si la tecla se
//! manejó: la acción queda pendiente y se recoge con [`SearchPanel::take_action`].

use dux_contracts::search::{SearchKind, SearchResult};
use dux_ui::input::{Key, TextField};
use dux_ui::list::{ListState, draw_list};
use dux_ui::{Align, Painter, Rect, Result, TextStyle, Theme};

use crate::search::SearchService;
use crate::text::t_or;

/// Región de la caja de búsqueda.
pub const INPUT_ID: &str = "search.input";
/// Región de cada fila de resultados; `extra` es el índice en la lista.
pub const RESULT_ID: &str = "search.list";

/// Acción que la app debe ejecutar tras un clic o una tecla.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

const QUERY_LIMIT: usize = 50;
const PAD: f32 = 32.0;
const HEADER_ICON: f32 = 36.0;
const FIELD_Y: f32 = 90.0;
const FIELD_H: f32 = 44.0;
const LIST_Y: f32 = 148.0;
const CARD_RADIUS: f32 = 16.0;
const LIST_PAD: f32 = 8.0;
const ROW_H: f32 = 58.0;
const BOTTOM_PAD: f32 = 24.0;

// Teclas virtuales de Win32 usadas por el panel.
const VK_RETURN: u32 = 0x0D;
const VK_BACK: u32 = 0x08;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_DELETE: u32 = 0x2E;
const VK_A: u32 = 0x41;
const VK_Y: u32 = 0x59;
const VK_Z: u32 = 0x5A;

// Glifos de Segoe Fluent Icons / Segoe MDL2 Assets.
const GLYPH_SEARCH: &str = "\u{E721}";
const GLYPH_CALC: &str = "\u{E8EF}";
const GLYPH_SETTING: &str = "\u{E713}";
const GLYPH_TOOL: &str = "\u{E90F}";
const GLYPH_APP: &str = "\u{E71D}";
const GLYPH_FILE: &str = "\u{E8A5}";
const GLYPH_WEB: &str = "\u{E774}";

/// Panel de búsqueda unificada. Mantiene el foco en la caja de texto y una selección
/// en la lista; la app redibuja tras cada evento.
pub struct SearchPanel {
    service: SearchService,
    field: TextField,
    results: Vec<SearchResult>,
    list: ListState,
    input_rect: Rect,
    list_rect: Rect,
    viewport_h: f32,
    pending: Option<PanelAction>,
}

impl SearchPanel {
    /// Crea el panel con el servicio ya provisto de proveedores. La caja queda enfocada
    /// desde el inicio (`blink_on = true`).
    pub fn new(service: SearchService) -> Self {
        let mut field = TextField::new(true);
        field.blink_on = true;
        Self {
            service,
            field,
            results: Vec::new(),
            list: ListState::new(),
            input_rect: Rect::default(),
            list_rect: Rect::default(),
            viewport_h: 0.0,
            pending: None,
        }
    }

    /// Texto actual de la caja de búsqueda.
    pub fn query(&self) -> &str {
        self.field.edit.text()
    }

    /// Resultados de la última consulta, en el orden que muestra la lista.
    pub fn results(&self) -> &[SearchResult] {
        &self.results
    }

    /// Índice seleccionado en la lista, si hay resultados.
    pub fn selected(&self) -> Option<usize> {
        self.list.selected
    }

    /// Recoge la acción pendiente generada por el teclado (Enter). La app debe llamarlo
    /// después de `key` y redibujar si devuelve algo.
    pub fn take_action(&mut self) -> Option<PanelAction> {
        self.pending.take()
    }

    /// Sustituye el texto de la caja y recalcula los resultados (selecciona el primero).
    pub fn set_query(&mut self, text: &str) {
        self.field.edit.set_text(text);
        self.refresh_results();
    }

    /// Mueve la selección `delta` filas y la mantiene visible. Devuelve si cambió.
    pub fn move_selection(&mut self, delta: isize) -> bool {
        if self.results.is_empty() {
            self.list.selected = None;
            return false;
        }
        let len = self.results.len() as isize;
        let current = match self.list.selected {
            Some(index) if (index as isize) < len => index as isize,
            _ if delta >= 0 => -1,
            _ => len,
        };
        let next = (current + delta).clamp(0, len - 1) as usize;
        let changed = self.list.selected != Some(next);
        self.list.selected = Some(next);
        self.pending = None;
        self.list
            .scroll_to(next, ROW_H, self.results.len(), self.viewport_h);
        changed
    }

    /// Acción `Open` del resultado seleccionado, si lo hay.
    pub fn activate_selected(&self) -> Option<PanelAction> {
        let index = self.list.selected?;
        let result = self.results.get(index)?;
        Some(PanelAction::Open(result.launch.clone()))
    }

    /// Dibuja la vista completa en `size` DIPs y registra sus regiones.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        let (width, height) = (size.0.max(0.0), size.1.max(0.0));
        painter.clear(theme.window);
        self.input_rect = Rect::default();
        self.list_rect = Rect::default();
        self.viewport_h = 0.0;
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        self.field.blink_on = true;

        let title = t_or("search.title", "Buscar");
        let subtitle = t_or(
            "search.subtitle",
            "Encuentra apps, archivos, ajustes y herramientas",
        );
        draw_header(painter, theme, width, &title, &subtitle, GLYPH_SEARCH)?;

        let field_rect = Rect::new(PAD, FIELD_Y, (width - PAD * 2.0).max(0.0), FIELD_H);
        self.input_rect = field_rect;
        let placeholder = t_or(
            "search.placeholder",
            "Busca apps, archivos, ajustes o escribe una operación",
        );
        self.field.draw(
            painter,
            theme,
            INPUT_ID,
            field_rect,
            true,
            Some(placeholder.as_str()),
        )?;

        let card = Rect::new(
            PAD,
            LIST_Y,
            (width - PAD * 2.0).max(0.0),
            (height - LIST_Y - BOTTOM_PAD).max(0.0),
        );
        if card.w <= 0.0 || card.h <= 0.0 {
            return Ok(());
        }
        painter.rounded_rect(card, CARD_RADIUS, theme.card)?;

        let list_rect = Rect::new(
            card.x + LIST_PAD,
            card.y + LIST_PAD,
            (card.w - LIST_PAD * 2.0).max(0.0),
            (card.h - LIST_PAD * 2.0).max(0.0),
        );
        self.list_rect = list_rect;
        self.viewport_h = list_rect.h.max(0.0);

        if self.field.edit.text().trim().is_empty() {
            draw_hint(painter, theme, list_rect)?;
            return Ok(());
        }
        if self.results.is_empty() {
            draw_empty(painter, theme, list_rect)?;
            return Ok(());
        }
        let list = &mut self.list;
        let results = &self.results;
        draw_list(
            painter,
            theme,
            list,
            RESULT_ID,
            list_rect,
            results.len(),
            ROW_H,
            |painter, row, index, selected| match results.get(index) {
                Some(result) => draw_result_row(painter, theme, row, result, selected),
                None => Ok(()),
            },
        )
    }

    /// Procesa un clic en coordenadas DIPs. Un clic en una fila la selecciona y devuelve
    /// `Open`; un clic en la caja o fuera de la lista no hace nada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        if self.input_rect.contains(x, y) || !self.list_rect.contains(x, y) {
            return None;
        }
        let offset = y - self.list_rect.y + self.list.scroll;
        if offset < 0.0 || self.results.is_empty() {
            return None;
        }
        let index = (offset / ROW_H).floor() as usize;
        let launch = self.results.get(index)?.launch.clone();
        self.list.selected = Some(index);
        self.pending = None;
        Some(PanelAction::Open(launch))
    }

    /// Procesa una tecla virtual. Devuelve si se manejó. Ctrl+C y Ctrl+V no se manejan
    /// aquí: la app usa `copy` y `paste` con el portapapeles del sistema.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match vk {
            VK_UP => self.move_selection(-1),
            VK_DOWN => self.move_selection(1),
            VK_RETURN => match self.activate_selected() {
                Some(action) => {
                    self.pending = Some(action);
                    true
                }
                None => false,
            },
            VK_A if ctrl => self.field.edit.select_all(),
            VK_Z if ctrl && shift => self.redo(),
            VK_Z if ctrl => self.undo(),
            VK_Y if ctrl => self.redo(),
            VK_BACK => self.edit_key(Key::Backspace, ctrl, shift),
            VK_DELETE => self.edit_key(Key::Delete, ctrl, shift),
            VK_LEFT => self.edit_key(Key::Left, ctrl, shift),
            VK_RIGHT => self.edit_key(Key::Right, ctrl, shift),
            VK_HOME => self.edit_key(Key::Home, ctrl, shift),
            VK_END => self.edit_key(Key::End, ctrl, shift),
            _ => false,
        }
    }

    /// Inserta un carácter en la caja y recalcula si cambió el texto.
    pub fn char_input(&mut self, ch: char) -> bool {
        if !self.field.edit.insert_char(ch) {
            return false;
        }
        self.refresh_results();
        true
    }

    /// Rueda del ratón sobre la lista (convención Win32: positivo sube).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.results.is_empty() || self.viewport_h <= 0.0 {
            return false;
        }
        let before = self.list.scroll;
        self.list
            .wheel(delta, ROW_H, self.results.len(), self.viewport_h);
        self.list.scroll != before
    }

    /// Pega texto en la caja (saltos de línea como espacios) y recalcula.
    pub fn paste(&mut self, text: &str) -> bool {
        if !self.field.edit.paste(text) {
            return false;
        }
        self.refresh_results();
        true
    }

    /// Texto seleccionado en la caja para copiar al portapapeles.
    pub fn copy(&self) -> Option<String> {
        self.field.edit.copy()
    }

    fn refresh_results(&mut self) {
        let query = self.field.edit.text();
        self.results = if query.trim().is_empty() {
            Vec::new()
        } else {
            self.service.query(query, QUERY_LIMIT)
        };
        self.list.selected = (!self.results.is_empty()).then_some(0);
        self.list.scroll = 0.0;
        self.pending = None;
    }

    fn edit_key(&mut self, key: Key, ctrl: bool, shift: bool) -> bool {
        let changed = self.field.edit.key(key, ctrl, shift);
        if changed && matches!(key, Key::Backspace | Key::Delete) {
            self.refresh_results();
        }
        changed
    }

    fn undo(&mut self) -> bool {
        if !self.field.edit.undo() {
            return false;
        }
        self.refresh_results();
        true
    }

    fn redo(&mut self) -> bool {
        if !self.field.edit.redo() {
            return false;
        }
        self.refresh_results();
        true
    }
}

fn draw_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    width: f32,
    title: &str,
    subtitle: &str,
    glyph: &str,
) -> Result<()> {
    let icon = Rect::new(PAD, 24.0, HEADER_ICON, HEADER_ICON);
    painter.rounded_rect(icon, 10.0, theme.accent_soft)?;
    painter.icon(glyph, icon, 18.0, theme.accent, Align::Center)?;
    let text_x = PAD + HEADER_ICON + 12.0;
    let text_w = (width - text_x - PAD).max(0.0);
    if text_w <= 0.0 {
        return Ok(());
    }
    painter.text(
        title,
        Rect::new(text_x, 18.0, text_w, 36.0),
        TextStyle::new(26.0, 700, theme.text, Align::Left),
    )?;
    painter.text(
        subtitle,
        Rect::new(text_x, 55.0, text_w, 18.0),
        TextStyle::new(12.5, 400, theme.muted, Align::Left),
    )
}

fn draw_centered_block(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    glyph: &str,
    heading: &str,
    hint: &str,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let circle = 76.0;
    let block_h = circle + 16.0 + 24.0 + 8.0 + 20.0;
    let top = rect.y + ((rect.h - block_h) / 2.0).max(12.0);
    let cx = rect.x + rect.w / 2.0;
    let icon_rect = Rect::new(cx - circle / 2.0, top, circle, circle);
    painter.rounded_rect(icon_rect, circle / 2.0, theme.accent_soft)?;
    painter.icon(glyph, icon_rect, 32.0, theme.accent, Align::Center)?;
    let text_w = (rect.w - 24.0).max(0.0);
    painter.text(
        heading,
        Rect::new(rect.x + 12.0, top + circle + 16.0, text_w, 24.0),
        TextStyle::new(17.0, 600, theme.text, Align::Center),
    )?;
    if !hint.is_empty() {
        painter.text(
            hint,
            Rect::new(
                rect.x + 12.0,
                top + circle + 16.0 + 24.0 + 8.0,
                text_w,
                20.0,
            ),
            TextStyle::new(12.5, 400, theme.muted, Align::Center),
        )?;
    }
    Ok(())
}

fn draw_hint(painter: &mut Painter<'_>, theme: &Theme, rect: Rect) -> Result<()> {
    let heading = t_or("search.hint", "Escribe para buscar");
    let suggestions = t_or("search.suggestions", "2+2 · 15% de 200 · nombre de una app");
    draw_centered_block(painter, theme, rect, GLYPH_SEARCH, &heading, &suggestions)
}

fn draw_empty(painter: &mut Painter<'_>, theme: &Theme, rect: Rect) -> Result<()> {
    let heading = t_or("search.empty", "Sin resultados");
    let hint = t_or(
        "search.empty_hint",
        "Prueba con otra palabra o escribe una operación",
    );
    draw_centered_block(painter, theme, rect, GLYPH_SEARCH, &heading, &hint)
}

/// Glifo del icono según el tipo de resultado.
fn kind_glyph(kind: SearchKind) -> &'static str {
    match kind {
        SearchKind::Calculator => GLYPH_CALC,
        SearchKind::Setting => GLYPH_SETTING,
        SearchKind::Tool => GLYPH_TOOL,
        SearchKind::App => GLYPH_APP,
        SearchKind::File => GLYPH_FILE,
        SearchKind::Web => GLYPH_WEB,
        SearchKind::Other => GLYPH_APP,
    }
}

/// Etiqueta de tipo usada como subtítulo cuando el resultado no trae uno.
fn kind_label(kind: SearchKind) -> String {
    match kind {
        SearchKind::Calculator => t_or("search.kind.calc", "Cálculo"),
        SearchKind::Setting => t_or("search.kind.setting", "Ajuste"),
        SearchKind::Tool => t_or("search.kind.tool", "Herramienta"),
        SearchKind::App => t_or("search.kind.app", "Aplicación"),
        SearchKind::File => t_or("search.kind.file", "Archivo"),
        SearchKind::Web => t_or("search.kind.web", "Web"),
        SearchKind::Other => t_or("search.kind.other", "Otro"),
    }
}

fn draw_result_row(
    painter: &mut Painter<'_>,
    theme: &Theme,
    row: Rect,
    result: &SearchResult,
    selected: bool,
) -> Result<()> {
    if selected {
        painter.rounded_rect(
            Rect::new(
                row.x + 4.0,
                row.y + 3.0,
                (row.w - 8.0).max(0.0),
                (row.h - 6.0).max(0.0),
            ),
            12.0,
            theme.glass_strong,
        )?;
    }
    let icon = Rect::new(row.x + 10.0, row.y + (row.h - 36.0) / 2.0, 36.0, 36.0);
    painter.rounded_rect(icon, 10.0, theme.accent_soft)?;
    painter.icon(
        kind_glyph(result.kind),
        icon,
        16.0,
        theme.accent,
        Align::Center,
    )?;
    let text_x = icon.x + icon.w + 12.0;
    let text_w = (row.x + row.w - 12.0 - text_x).max(0.0);
    if text_w <= 0.0 {
        return Ok(());
    }
    painter.text(
        &result.title,
        Rect::new(text_x, row.y + 8.0, text_w, 20.0),
        TextStyle::new(13.5, 600, theme.text, Align::Left),
    )?;
    let subtitle = if result.subtitle.trim().is_empty() {
        kind_label(result.kind)
    } else {
        result.subtitle.clone()
    };
    painter.text(
        &subtitle,
        Rect::new(text_x, row.y + 29.0, text_w, 18.0),
        TextStyle::new(11.5, 400, theme.muted, Align::Left),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_contracts::search::SearchProvider;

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

    fn panel() -> SearchPanel {
        let mut service = SearchService::new();
        service.register(Box::new(Fake {
            results: vec![
                result("alpha", "alpha", "calc:alpha", 0.9),
                result("beta", "beta", "C:\\beta.lnk", 0.8),
                result("gamma", "gamma", "tool:gamma", 0.7),
            ],
        }));
        SearchPanel::new(service)
    }

    #[test]
    fn set_query_busca_y_selecciona_el_primero() {
        let mut panel = panel();
        panel.set_query("a");
        let ids: Vec<&str> = panel.results().iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["alpha", "beta", "gamma"]);
        assert_eq!(panel.selected(), Some(0));
        assert_eq!(
            panel.activate_selected(),
            Some(PanelAction::Open("calc:alpha".into()))
        );
    }

    #[test]
    fn move_selection_cambia_y_limita() {
        let mut panel = panel();
        panel.set_query("a");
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
        assert!(!panel.key(VK_RETURN, false, false));
        assert_eq!(panel.take_action(), None);
    }

    #[test]
    fn pegar_recalcula_y_selecciona() {
        let mut panel = panel();
        assert!(!panel.paste(""));
        assert!(!panel.paste("\r"));
        assert!(panel.paste("al"));
        assert_eq!(panel.query(), "al");
        assert_eq!(panel.results().len(), 1);
        assert_eq!(panel.selected(), Some(0));
        assert_eq!(
            panel.activate_selected(),
            Some(PanelAction::Open("calc:alpha".into()))
        );
    }

    #[test]
    fn escribir_y_borrar_actualiza_resultados() {
        let mut panel = panel();
        assert!(panel.char_input('a'));
        assert_eq!(panel.query(), "a");
        assert_eq!(panel.results().len(), 3);
        assert!(panel.char_input('l'));
        assert_eq!(panel.results().len(), 1);
        assert!(panel.key(VK_BACK, false, false));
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
        assert!(panel.move_selection(2));
        assert_eq!(panel.selected(), Some(2));
        assert!(panel.char_input('l'));
        assert_eq!(panel.query(), "al");
        assert_eq!(panel.selected(), Some(0));
    }

    #[test]
    fn copiar_deshacer_y_rehacer() {
        let mut panel = panel();
        panel.set_query("alpha");
        assert_eq!(panel.copy(), None);
        assert!(panel.key(VK_A, true, false));
        assert_eq!(panel.copy().as_deref(), Some("alpha"));
        assert!(panel.key(VK_A, true, false));

        panel.set_query("");
        assert!(panel.char_input('a'));
        assert!(panel.char_input('b'));
        assert_eq!(panel.query(), "ab");
        assert!(panel.key(VK_Z, true, false));
        assert_eq!(panel.query(), "a");
        assert_eq!(panel.results().len(), 3);
        assert!(panel.key(VK_Y, true, false));
        assert_eq!(panel.query(), "ab");
        assert!(panel.key(VK_END, false, false));
        assert!(panel.key(VK_BACK, false, false));
        assert_eq!(panel.query(), "a");
        assert!(panel.key(VK_Z, true, false));
        assert_eq!(panel.query(), "ab");
        assert!(panel.key(VK_Z, true, true));
        assert_eq!(panel.query(), "a");
    }
}

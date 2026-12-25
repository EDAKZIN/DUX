//! Panel de búsqueda: caja de texto, filtros por tipo y resultados agrupados por secciones.
//!
//! `draw`/`draw_embedded` guardan la geometría de la última vista (caja, chips y lista) y
//! registran las regiones `search.input`, `search.filter` (extra = índice del chip) y
//! `search.list` (extra = índice en los resultados visibles). `click` usa esa geometría.
//! Enter no devuelve el valor directamente porque `key` solo informa si la tecla se
//! manejó: la acción queda pendiente y se recoge con [`SearchPanel::take_action`].
//!
//! Filtros y secciones:
//! - Siete chips compactos en el orden de [`FILTERS`]: Todo, Apps, Archivos, Ajustes,
//!   Herramientas, Web y Calculadora. El texto se dibuja a 10.5 px y cada ancho se mide
//!   en cada dibujo con `Painter::measure_text` más 18 DIP de relleno (mínimo 38 DIP). El
//!   espacio sobrante se reparte por igual entre todos; si no caben se escalan en
//!   proporción, sin scroll horizontal.
//! - Con `Todo` los resultados se agrupan en secciones con encabezado de 22 DIP en este
//!   orden: Calculadora, Apps, Archivos, Ajustes, Herramientas, Otros y Web. La web queda
//!   siempre al final como acción aparte. La calculadora se destaca con el resultado a
//!   16/700 y la expresión como subtítulo.
//! - Con un filtro concreto solo se muestra su sección, sin encabezado.
//! - `results()` devuelve los resultados visibles en el orden en que se dibujan (tras
//!   filtrar y agrupar); `selected()` y `activate_selected()` usan ese mismo índice y
//!   `move_selection` recorre solo las filas de resultado, saltando los encabezados.

use dux_contracts::search::{SearchKind, SearchResult};
use dux_ui::input::{Key, TextField};
use dux_ui::list::ListState;
use dux_ui::{Align, Painter, Rect, Result, TextStyle, Theme};

use crate::search::SearchService;
use crate::text::t_or;

/// Vidrio de campo opaco que tapa el borde de foco pintado debajo.
fn opaque_glass(theme: &Theme) -> dux_ui::Rgba {
    let base = theme.window;
    let top = theme.glass_strong;
    let a = u32::from(top.3);
    let inv = 255 - a;
    dux_ui::Rgba(
        ((u32::from(top.0) * a + u32::from(base.0) * inv) / 255) as u8,
        ((u32::from(top.1) * a + u32::from(base.1) * inv) / 255) as u8,
        ((u32::from(top.2) * a + u32::from(base.2) * inv) / 255) as u8,
        255,
    )
}

/// Región de la caja de búsqueda.
pub const INPUT_ID: &str = "search.input";
/// Región de cada fila de resultados; `extra` es el índice en [`SearchPanel::results`].
pub const RESULT_ID: &str = "search.list";
/// Región de cada chip de filtro; `extra` es el índice en [`FILTERS`].
pub const SEARCH_FILTER: &str = "search.filter";

/// Acción que la app debe ejecutar tras un clic o una tecla.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

/// Filtro activo de la fila de chips. `Other` solo aparece con `All`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SearchFilter {
    #[default]
    All,
    Apps,
    Files,
    Settings,
    Tools,
    Web,
    Calculator,
}

/// Orden de los chips (y de sus índices en `SEARCH_FILTER`).
pub const FILTERS: [SearchFilter; 7] = [
    SearchFilter::All,
    SearchFilter::Apps,
    SearchFilter::Files,
    SearchFilter::Settings,
    SearchFilter::Tools,
    SearchFilter::Web,
    SearchFilter::Calculator,
];

impl SearchFilter {
    /// Verdadero si el tipo de resultado pasa el filtro.
    pub fn accepts(self, kind: SearchKind) -> bool {
        match self.section() {
            Some(section) => section.accepts(kind),
            None => true,
        }
    }

    /// Sección que muestra el filtro; `None` para `All`.
    fn section(self) -> Option<Section> {
        match self {
            Self::All => None,
            Self::Apps => Some(Section::Apps),
            Self::Files => Some(Section::Files),
            Self::Settings => Some(Section::Settings),
            Self::Tools => Some(Section::Tools),
            Self::Web => Some(Section::Web),
            Self::Calculator => Some(Section::Calculator),
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::All => "search.filter.all",
            Self::Apps => "search.filter.apps",
            Self::Files => "search.filter.files",
            Self::Settings => "search.filter.settings",
            Self::Tools => "search.filter.tools",
            Self::Web => "search.filter.web",
            Self::Calculator => "search.filter.calc",
        }
    }

    fn fallback(self) -> &'static str {
        match self {
            Self::All => "Todo",
            Self::Apps => "Apps",
            Self::Files => "Archivos",
            Self::Settings => "Ajustes",
            Self::Tools => "Herramientas",
            Self::Web => "Web",
            Self::Calculator => "Calculadora",
        }
    }
}

/// Secciones de la vista `Todo`, en orden de dibujo (Web siempre al final).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Calculator,
    Apps,
    Files,
    Settings,
    Tools,
    Other,
    Web,
}

const SECTIONS: [Section; 7] = [
    Section::Calculator,
    Section::Apps,
    Section::Files,
    Section::Settings,
    Section::Tools,
    Section::Other,
    Section::Web,
];

impl Section {
    fn of(kind: SearchKind) -> Self {
        match kind {
            SearchKind::Calculator => Section::Calculator,
            SearchKind::App => Section::Apps,
            SearchKind::File => Section::Files,
            SearchKind::Setting => Section::Settings,
            SearchKind::Tool => Section::Tools,
            SearchKind::Web => Section::Web,
            SearchKind::Other => Section::Other,
        }
    }

    fn accepts(self, kind: SearchKind) -> bool {
        Section::of(kind) == self
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Calculator => "search.section.calc",
            Self::Apps => "search.section.apps",
            Self::Files => "search.section.files",
            Self::Settings => "search.section.settings",
            Self::Tools => "search.section.tools",
            Self::Other => "search.section.other",
            Self::Web => "search.section.web",
        }
    }

    fn fallback(self) -> &'static str {
        match self {
            Self::Calculator => "Calculadora",
            Self::Apps => "Apps",
            Self::Files => "Archivos",
            Self::Settings => "Ajustes",
            Self::Tools => "Herramientas",
            Self::Other => "Otros",
            Self::Web => "Web",
        }
    }
}

/// Elemento de la lista dibujada: encabezado de sección o fila de resultado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Header(Section),
    /// Índice dentro de los resultados visibles.
    Result(usize),
}

const QUERY_LIMIT: usize = 50;
const PAD: f32 = 32.0;
const HEADER_ICON: f32 = 36.0;
const FIELD_Y: f32 = 84.0;
const FIELD_H: f32 = 42.0;
const FILTER_GAP: f32 = 6.0;
const CHIP_H: f32 = 24.0;
const LIST_GAP: f32 = 8.0;
const LIST_Y: f32 = FIELD_Y + FIELD_H + FILTER_GAP + CHIP_H + LIST_GAP;
const CARD_RADIUS: f32 = 16.0;
const LIST_PAD: f32 = 8.0;
const ROW_H: f32 = 52.0;
const BOTTOM_PAD: f32 = 24.0;

// Modo embebido dentro de la isla: sin cabecera, margen lateral 14, chips de 22 y filas de 48.
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 6.0;
const EMBED_FIELD_H: f32 = 42.0;
const EMBED_FILTER_GAP: f32 = 4.0;
const EMBED_CHIP_H: f32 = 22.0;
const EMBED_LIST_GAP: f32 = 6.0;
const EMBED_LIST_PAD: f32 = 6.0;
const EMBED_ROW_H: f32 = 48.0;
const EMBED_BOTTOM: f32 = 6.0;
const EMBED_RADIUS: f32 = 14.0;

// Tipografía y medidas de los chips y encabezados.
const CHIP_FONT: f32 = 10.5;
const CHIP_WEIGHT: u16 = 600;
const CHIP_PAD_X: f32 = 9.0;
const CHIP_MIN_W: f32 = 38.0;
const CHIP_GAP: f32 = 5.0;
const HEADER_H: f32 = 22.0;
const HEADER_FONT: f32 = 10.5;
const HEADER_WEIGHT: u16 = 700;

// Barra fina de scroll de la lista.
const SCROLLBAR_SPACE: f32 = 8.0;
const THUMB_W: f32 = 4.0;
const THUMB_MIN: f32 = 24.0;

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

/// Resultados visibles para un filtro, en el orden de secciones de la vista.
fn visible_results(all: &[SearchResult], filter: SearchFilter) -> Vec<SearchResult> {
    if let Some(section) = filter.section() {
        return all
            .iter()
            .filter(|result| section.accepts(result.kind))
            .cloned()
            .collect();
    }
    let mut out = Vec::with_capacity(all.len());
    for section in SECTIONS {
        out.extend(
            all.iter()
                .filter(|result| section.accepts(result.kind))
                .cloned(),
        );
    }
    out
}

/// Construye la secuencia dibujada: con `Todo` intercala encabezados de secciones no
/// vacías; con un filtro concreto solo hay filas.
fn build_entries(results: &[SearchResult], filter: SearchFilter) -> Vec<Entry> {
    if filter.section().is_some() {
        return (0..results.len()).map(Entry::Result).collect();
    }
    let mut entries = Vec::new();
    for section in SECTIONS {
        let matches: Vec<usize> = results
            .iter()
            .enumerate()
            .filter(|(_, result)| section.accepts(result.kind))
            .map(|(index, _)| index)
            .collect();
        if matches.is_empty() {
            continue;
        }
        entries.push(Entry::Header(section));
        entries.extend(matches.into_iter().map(Entry::Result));
    }
    entries
}

fn entry_height(entry: Entry, row_h: f32) -> f32 {
    match entry {
        Entry::Header(_) => HEADER_H,
        Entry::Result(_) => row_h,
    }
}

fn entries_height(entries: &[Entry], row_h: f32) -> f32 {
    entries
        .iter()
        .map(|entry| entry_height(*entry, row_h))
        .sum()
}

/// Posición vertical (inicio, fin) de la fila de resultado `result_index`.
fn result_bounds(entries: &[Entry], result_index: usize, row_h: f32) -> Option<(f32, f32)> {
    let mut top = 0.0_f32;
    for entry in entries {
        let height = entry_height(*entry, row_h);
        if let Entry::Result(index) = *entry
            && index == result_index
        {
            return Some((top, top + height));
        }
        top += height;
    }
    None
}

/// Scroll mínimo para que la fila `[top, bottom)` quede visible en el viewport.
fn scroll_for_row(scroll: f32, top: f32, bottom: f32, content_h: f32, viewport_h: f32) -> f32 {
    if !scroll.is_finite() || !content_h.is_finite() || !viewport_h.is_finite() || viewport_h <= 0.0
    {
        return if scroll.is_finite() {
            scroll.max(0.0)
        } else {
            0.0
        };
    }
    let max = (content_h - viewport_h).max(0.0);
    let scroll = scroll.clamp(0.0, max);
    let next = if top < scroll {
        top
    } else if bottom > scroll + viewport_h {
        bottom - viewport_h
    } else {
        scroll
    };
    next.clamp(0.0, max)
}

/// Mide las etiquetas con `measure_text` y reparte el ancho disponible entre los chips.
/// Si el ancho natural no cabe, reduce todos los chips y separaciones en proporción.
fn layout_filters(
    painter: &Painter<'_>,
    labels: &[String],
    x: f32,
    y: f32,
    total_w: f32,
    height: f32,
) -> Vec<Rect> {
    let count = labels.len();
    if count == 0 || total_w <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| {
            (painter.measure_text(label, CHIP_FONT, CHIP_WEIGHT) + CHIP_PAD_X * 2.0).max(CHIP_MIN_W)
        })
        .collect();
    let natural: f32 = widths.iter().sum::<f32>() + CHIP_GAP * (count as f32 - 1.0);
    let scale = if natural > total_w && natural > 0.0 {
        total_w / natural
    } else {
        1.0
    };
    let extra = if natural < total_w {
        (total_w - natural) / count as f32
    } else {
        0.0
    };
    let gap = CHIP_GAP * scale;
    let mut cursor = x;
    let mut rects = Vec::with_capacity(count);
    for width in widths {
        let w = (width * scale + extra).max(0.0);
        rects.push(Rect::new(cursor, y, w, height));
        cursor += w + gap;
    }
    rects
}

fn filter_label(filter: SearchFilter) -> String {
    t_or(filter.label_key(), filter.fallback())
}

fn draw_filters(
    painter: &mut Painter<'_>,
    theme: &Theme,
    labels: &[String],
    active: usize,
    rects: &[Rect],
) -> Result<()> {
    for (index, (label, rect)) in labels.iter().zip(rects.iter()).enumerate() {
        let selected = index == active;
        let radius = rect.h / 2.0;
        if selected {
            painter.rounded_rect(*rect, radius, theme.glass_strong)?;
            painter.round_rect_stroke(*rect, radius, 1.0, theme.border)?;
        } else {
            painter.rounded_rect(*rect, radius, theme.glass)?;
        }
        let (color, weight) = if selected {
            (theme.text, 700)
        } else {
            (theme.muted, 500)
        };
        painter.text(
            label,
            *rect,
            TextStyle::new(CHIP_FONT, weight, color, Align::Center),
        )?;
        painter.region_with(SEARCH_FILTER, *rect, index as u64);
    }
    Ok(())
}

/// Panel de búsqueda unificada. Mantiene el foco en la caja de texto, el filtro activo y
/// una selección en la lista; la app redibuja tras cada evento.
pub struct SearchPanel {
    service: SearchService,
    field: TextField,
    /// Resultados crudos de la última consulta, antes de filtrar y agrupar.
    all_results: Vec<SearchResult>,
    /// Resultados visibles en orden de sección; es lo que devuelve `results()`.
    results: Vec<SearchResult>,
    /// Secuencia dibujada de encabezados y filas.
    entries: Vec<Entry>,
    filter: SearchFilter,
    list: ListState,
    input_rect: Rect,
    filter_rects: Vec<Rect>,
    list_rect: Rect,
    viewport_h: f32,
    /// Alto de fila de la última vista dibujada (52 en ventana, 48 embebido).
    row_h: f32,
    pending: Option<PanelAction>,
}

impl SearchPanel {
    /// Crea el panel con el servicio ya provisto de proveedores. La caja queda enfocada
    /// desde el inicio (`blink_on = true`) y el filtro activo es `Todo`.
    pub fn new(service: SearchService) -> Self {
        let mut field = TextField::new(true);
        field.blink_on = true;
        Self {
            service,
            field,
            all_results: Vec::new(),
            results: Vec::new(),
            entries: Vec::new(),
            filter: SearchFilter::All,
            list: ListState::new(),
            input_rect: Rect::default(),
            filter_rects: Vec::new(),
            list_rect: Rect::default(),
            viewport_h: 0.0,
            row_h: EMBED_ROW_H,
            pending: None,
        }
    }

    /// Verdadero si la caja de búsqueda tiene el foco (siempre en este panel).
    pub fn is_typing(&self) -> bool {
        true
    }

    /// Enciende o apaga el cursor de la caja de búsqueda (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.field.blink_on = on;
    }

    /// Texto actual de la caja de búsqueda.
    pub fn query(&self) -> &str {
        self.field.edit.text()
    }

    /// Resultados visibles en el orden en que se dibujan (filtrados por el chip activo y
    /// agrupados por secciones). `selected()` es un índice dentro de esta lista.
    pub fn results(&self) -> &[SearchResult] {
        &self.results
    }

    /// Índice seleccionado en los resultados visibles, si hay alguno.
    pub fn selected(&self) -> Option<usize> {
        self.list.selected
    }

    /// Filtro activo de la fila de chips.
    pub fn filter(&self) -> SearchFilter {
        self.filter
    }

    /// Cambia el filtro activo y recalcula la vista sin volver a consultar proveedores;
    /// la selección vuelve al primer resultado visible y el scroll a cero.
    pub fn set_filter(&mut self, filter: SearchFilter) -> bool {
        if self.filter == filter {
            return false;
        }
        self.filter = filter;
        self.rebuild_visible();
        true
    }

    /// Cambia el filtro por su índice en [`FILTERS`] (el mismo `extra` de `SEARCH_FILTER`).
    pub fn select_filter(&mut self, index: usize) -> bool {
        let Some(filter) = FILTERS.get(index).copied() else {
            return false;
        };
        self.set_filter(filter)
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

    /// Mueve la selección `delta` filas de resultado (saltando encabezados) y la mantiene
    /// visible. Devuelve si cambió.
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
        self.scroll_to_selected();
        changed
    }

    /// Acción `Open` del resultado visible seleccionado, si lo hay.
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
        painter.clear(theme.window);
        self.draw_view(painter, theme, size, false)
    }

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera, tarjetas de vidrio y
    /// contenido desde (0, 0) ocupando `size`. Registra las mismas regiones que `draw`.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        self.draw_view(painter, theme, size, true)
    }

    fn draw_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Result<()> {
        let (width, height) = (size.0.max(0.0), size.1.max(0.0));
        self.input_rect = Rect::default();
        self.filter_rects.clear();
        self.list_rect = Rect::default();
        self.viewport_h = 0.0;
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }

        if !embedded {
            let title = t_or("search.title", "Buscar");
            let subtitle = t_or(
                "search.subtitle",
                "Encuentra apps, archivos, ajustes y herramientas",
            );
            draw_header(painter, theme, width, &title, &subtitle, GLYPH_SEARCH)?;
        }

        let (pad, field_y, field_h, chip_y, chip_h, list_y, list_pad, row_h, bottom_pad) =
            if embedded {
                (
                    EMBED_PAD,
                    EMBED_TOP,
                    EMBED_FIELD_H,
                    EMBED_TOP + EMBED_FIELD_H + EMBED_FILTER_GAP,
                    EMBED_CHIP_H,
                    EMBED_TOP + EMBED_FIELD_H + EMBED_FILTER_GAP + EMBED_CHIP_H + EMBED_LIST_GAP,
                    EMBED_LIST_PAD,
                    EMBED_ROW_H,
                    EMBED_BOTTOM,
                )
            } else {
                (
                    PAD,
                    FIELD_Y,
                    FIELD_H,
                    FIELD_Y + FIELD_H + FILTER_GAP,
                    CHIP_H,
                    LIST_Y,
                    LIST_PAD,
                    ROW_H,
                    BOTTOM_PAD,
                )
            };
        self.row_h = row_h;

        let field_rect = Rect::new(pad, field_y, (width - pad * 2.0).max(0.0), field_h);
        self.input_rect = field_rect;
        let placeholder = t_or(
            "search.placeholder",
            "Busca apps, archivos, ajustes o escribe una operación",
        );
        // En la isla la caja usa vidrio en vez de la tarjeta opaca del campo; el relleno
        // debe ser opaco para tapar el borde de foco pintado debajo.
        let mut field_theme = *theme;
        if embedded {
            field_theme.card = opaque_glass(theme);
        }
        self.field.draw(
            painter,
            &field_theme,
            INPUT_ID,
            field_rect,
            true,
            Some(placeholder.as_str()),
        )?;

        let labels: Vec<String> = FILTERS.iter().map(|filter| filter_label(*filter)).collect();
        let filter_w = (width - pad * 2.0).max(0.0);
        self.filter_rects = layout_filters(painter, &labels, pad, chip_y, filter_w, chip_h);
        let active = FILTERS
            .iter()
            .position(|filter| *filter == self.filter)
            .unwrap_or(0);
        draw_filters(painter, theme, &labels, active, &self.filter_rects)?;

        let card = Rect::new(
            pad,
            list_y,
            filter_w,
            (height - list_y - bottom_pad).max(0.0),
        );
        if card.w <= 0.0 || card.h <= 0.0 {
            return Ok(());
        }
        if embedded {
            glass_card(painter, theme, card, EMBED_RADIUS)?;
        } else {
            painter.rounded_rect(card, CARD_RADIUS, theme.card)?;
        }

        let list_rect = Rect::new(
            card.x + list_pad,
            card.y + list_pad,
            (card.w - list_pad * 2.0).max(0.0),
            (card.h - list_pad * 2.0).max(0.0),
        );
        self.list_rect = list_rect;
        self.viewport_h = list_rect.h.max(0.0);

        if self.field.edit.text().trim().is_empty() {
            draw_hint(painter, theme, list_rect, embedded)?;
            return Ok(());
        }
        if self.results.is_empty() {
            draw_empty(painter, theme, list_rect, embedded)?;
            return Ok(());
        }
        self.draw_entries(painter, theme, list_rect)
    }

    fn draw_entries(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        list_rect: Rect,
    ) -> Result<()> {
        if list_rect.w <= 0.0 || list_rect.h <= 0.0 || self.row_h <= 0.0 {
            return Ok(());
        }
        let content_h = entries_height(&self.entries, self.row_h);
        let max_scroll = (content_h - list_rect.h).max(0.0);
        self.list.scroll = if self.list.scroll.is_finite() {
            self.list.scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let has_bar = max_scroll > 0.0;
        let row_w = (list_rect.w - if has_bar { SCROLLBAR_SPACE } else { 0.0 }).max(0.0);
        let selected = self.list.selected;
        let entries = &self.entries;
        let results = &self.results;
        let row_h = self.row_h;
        painter.push_clip(list_rect);
        let mut top = list_rect.y - self.list.scroll;
        for entry in entries {
            let height = entry_height(*entry, row_h);
            let bottom = top + height;
            if bottom > list_rect.y && top < list_rect.y + list_rect.h {
                let rect = Rect::new(list_rect.x, top, row_w, height);
                match *entry {
                    Entry::Header(section) => draw_section_header(painter, theme, rect, section)?,
                    Entry::Result(index) => {
                        if let Some(result) = results.get(index) {
                            draw_result_row(painter, theme, rect, result, selected == Some(index))?;
                            let visible_top = top.max(list_rect.y);
                            let visible_bottom = bottom.min(list_rect.y + list_rect.h);
                            if visible_bottom > visible_top {
                                painter.region_with(
                                    RESULT_ID,
                                    Rect::new(
                                        rect.x,
                                        visible_top,
                                        rect.w,
                                        visible_bottom - visible_top,
                                    ),
                                    index as u64,
                                );
                            }
                        }
                    }
                }
            }
            top = bottom;
        }
        painter.pop_clip();

        if has_bar && content_h > 0.0 {
            let track = list_rect.h;
            let thumb = (track * track / content_h).clamp(THUMB_MIN.min(track), track);
            let y = list_rect.y + (track - thumb) * (self.list.scroll / max_scroll);
            painter.rounded_rect(
                Rect::new(list_rect.x + list_rect.w - THUMB_W - 2.0, y, THUMB_W, thumb),
                THUMB_W / 2.0,
                theme.muted.with_alpha(110),
            )?;
        }
        Ok(())
    }

    /// Procesa un clic en coordenadas DIPs. En un chip cambia el filtro y no devuelve
    /// acción; en una fila de resultado la selecciona y devuelve `Open`; un clic en la caja,
    /// en un encabezado o fuera de la lista no hace nada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        for (index, rect) in self.filter_rects.iter().enumerate() {
            if rect.contains(x, y) {
                self.select_filter(index);
                return None;
            }
        }
        if self.input_rect.contains(x, y) || !self.list_rect.contains(x, y) {
            return None;
        }
        let relative_y = y - self.list_rect.y + self.list.scroll;
        if !relative_y.is_finite() || relative_y < 0.0 {
            return None;
        }
        let mut top = 0.0_f32;
        for entry in &self.entries {
            let height = entry_height(*entry, self.row_h);
            if relative_y >= top && relative_y < top + height {
                let Entry::Result(index) = *entry else {
                    return None;
                };
                let launch = self.results.get(index)?.launch.clone();
                self.list.selected = Some(index);
                self.pending = None;
                return Some(PanelAction::Open(launch));
            }
            top += height;
        }
        None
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
        let content_h = entries_height(&self.entries, self.row_h);
        let max = (content_h - self.viewport_h).max(0.0);
        let step = delta as f32 / 120.0 * self.row_h * 3.0;
        let before = self.list.scroll;
        let next = if step.is_finite() {
            self.list.scroll - step
        } else {
            self.list.scroll
        };
        self.list.scroll = if next.is_finite() {
            next.clamp(0.0, max)
        } else {
            0.0
        };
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
        self.all_results = if query.trim().is_empty() {
            Vec::new()
        } else {
            self.service.query(query, QUERY_LIMIT)
        };
        self.rebuild_visible();
    }

    /// Recalcula resultados visibles, secuencia dibujada y selección tras cambiar la
    /// consulta o el filtro.
    fn rebuild_visible(&mut self) {
        self.results = visible_results(&self.all_results, self.filter);
        self.entries = build_entries(&self.results, self.filter);
        self.list.selected = (!self.results.is_empty()).then_some(0);
        self.list.scroll = 0.0;
        self.pending = None;
    }

    fn scroll_to_selected(&mut self) {
        let Some(selected) = self.list.selected else {
            return;
        };
        if self.row_h <= 0.0 || self.viewport_h <= 0.0 || !self.row_h.is_finite() {
            return;
        }
        let content_h = entries_height(&self.entries, self.row_h);
        let Some((top, bottom)) = result_bounds(&self.entries, selected, self.row_h) else {
            return;
        };
        self.list.scroll =
            scroll_for_row(self.list.scroll, top, bottom, content_h, self.viewport_h);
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

/// Tarjeta de vidrio: borde exterior de 1 DIP (`line`) y relleno interior (`glass`).
fn glass_card(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, radius: f32) -> Result<()> {
    painter.rounded_rect(rect, radius, theme.line)?;
    let inset = 1.0_f32.min(rect.w / 2.0).min(rect.h / 2.0);
    if inset > 0.0 {
        painter.rounded_rect(
            Rect::new(
                rect.x + inset,
                rect.y + inset,
                rect.w - inset * 2.0,
                rect.h - inset * 2.0,
            ),
            (radius - inset).max(0.0),
            theme.glass,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_centered_block(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    glyph: &str,
    heading: &str,
    hint: &str,
    embedded: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let circle = if embedded { 56.0 } else { 76.0 };
    let gap = if embedded { 12.0 } else { 16.0 };
    let heading_h = if embedded { 22.0 } else { 24.0 };
    let hint_h = 20.0;
    let block_h = circle + gap + heading_h + 6.0 + hint_h;
    let top = rect.y + ((rect.h - block_h) / 2.0).max(8.0);
    let cx = rect.x + rect.w / 2.0;
    let icon_rect = Rect::new(cx - circle / 2.0, top, circle, circle);
    painter.rounded_rect(icon_rect, circle / 2.0, theme.accent_soft)?;
    painter.icon(
        glyph,
        icon_rect,
        if embedded { 24.0 } else { 32.0 },
        theme.accent,
        Align::Center,
    )?;
    let text_w = (rect.w - 24.0).max(0.0);
    let heading_size = if embedded { 14.5 } else { 17.0 };
    painter.text(
        heading,
        Rect::new(rect.x + 12.0, top + circle + gap, text_w, heading_h),
        TextStyle::new(heading_size, 600, theme.text, Align::Center),
    )?;
    if !hint.is_empty() {
        painter.text(
            hint,
            Rect::new(
                rect.x + 12.0,
                top + circle + gap + heading_h + 6.0,
                text_w,
                hint_h,
            ),
            TextStyle::new(
                if embedded { 11.5 } else { 12.5 },
                400,
                theme.muted,
                Align::Center,
            ),
        )?;
    }
    Ok(())
}

fn draw_hint(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, embedded: bool) -> Result<()> {
    let heading = t_or("search.hint", "Escribe para buscar");
    let suggestions = t_or("search.suggestions", "2+2 · 15% de 200 · nombre de una app");
    draw_centered_block(
        painter,
        theme,
        rect,
        GLYPH_SEARCH,
        &heading,
        &suggestions,
        embedded,
    )
}

fn draw_empty(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, embedded: bool) -> Result<()> {
    let heading = t_or("search.empty", "Sin resultados");
    let hint = t_or(
        "search.empty_hint",
        "Prueba con otra palabra o escribe una operación",
    );
    draw_centered_block(
        painter,
        theme,
        rect,
        GLYPH_SEARCH,
        &heading,
        &hint,
        embedded,
    )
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

/// Encabezado de sección: etiqueta en mayúsculas, 10.5/700 y color atenuado.
fn draw_section_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    row: Rect,
    section: Section,
) -> Result<()> {
    let label = t_or(section.label_key(), section.fallback()).to_uppercase();
    painter.text(
        &label,
        Rect::new(row.x + 10.0, row.y, (row.w - 20.0).max(0.0), row.h),
        TextStyle::new(HEADER_FONT, HEADER_WEIGHT, theme.muted, Align::Left),
    )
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
    let icon_side = if row.h < 54.0 { 32.0 } else { 36.0 };
    let icon = Rect::new(
        row.x + 10.0,
        row.y + (row.h - icon_side) / 2.0,
        icon_side,
        icon_side,
    );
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
    let mid = row.y + row.h / 2.0;
    // La calculadora destaca el resultado en grande con la expresión debajo.
    let featured = result.kind == SearchKind::Calculator;
    let (title_size, title_weight, title_rect, subtitle_rect, subtitle_size) = if featured {
        (
            16.0,
            700,
            Rect::new(text_x, mid - 22.0, text_w, 22.0),
            Rect::new(text_x, mid + 1.0, text_w, 17.0),
            11.0,
        )
    } else {
        (
            13.5,
            600,
            Rect::new(text_x, mid - 21.0, text_w, 20.0),
            Rect::new(text_x, mid + 1.0, text_w, 18.0),
            11.5,
        )
    };
    painter.text(
        &result.title,
        title_rect,
        TextStyle::new(title_size, title_weight, theme.text, Align::Left),
    )?;
    let subtitle = if result.subtitle.trim().is_empty() {
        kind_label(result.kind)
    } else {
        result.subtitle.clone()
    };
    painter.text(
        &subtitle,
        subtitle_rect,
        TextStyle::new(subtitle_size, 400, theme.muted, Align::Left),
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
                result("alpha", "alpha", "calc:alpha", 0.9),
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
                typed("calc-x", SearchKind::Calculator, 1.0),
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
    fn la_caja_siempre_tiene_foco() {
        let panel = panel();
        assert!(panel.is_typing());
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

    #[test]
    fn filtro_por_tipo_muestra_solo_su_categoria() {
        let all = vec![
            typed("calc", SearchKind::Calculator, 1.0),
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
            vec!["calc", "app", "file", "setting", "tool", "other", "web"]
        );
        assert_eq!(ids(SearchFilter::Apps), vec!["app"]);
        assert_eq!(ids(SearchFilter::Files), vec!["file"]);
        assert_eq!(ids(SearchFilter::Settings), vec!["setting"]);
        assert_eq!(ids(SearchFilter::Tools), vec!["tool"]);
        assert_eq!(ids(SearchFilter::Web), vec!["web"]);
        assert_eq!(ids(SearchFilter::Calculator), vec!["calc"]);
        assert_eq!(FILTERS.len(), 7);
        assert!(SearchFilter::All.accepts(SearchKind::Other));
        assert!(SearchFilter::Apps.accepts(SearchKind::App));
        assert!(!SearchFilter::Apps.accepts(SearchKind::File));
        assert!(!SearchFilter::Calculator.accepts(SearchKind::Web));
    }

    #[test]
    fn todo_agrupa_por_secciones_con_web_al_final() {
        // Llegan desordenados por tipo: la vista debe agruparlos en orden de sección.
        let all = vec![
            typed("web", SearchKind::Web, 0.9),
            typed("app", SearchKind::App, 0.5),
            typed("file", SearchKind::File, 0.6),
            typed("calc", SearchKind::Calculator, 0.1),
            typed("tool", SearchKind::Tool, 0.4),
            typed("setting", SearchKind::Setting, 0.3),
            typed("other", SearchKind::Other, 0.2),
        ];
        let visible = visible_results(&all, SearchFilter::All);
        let ids: Vec<&str> = visible.iter().map(|result| result.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["calc", "app", "file", "setting", "tool", "other", "web"]
        );
        let entries = build_entries(&visible, SearchFilter::All);
        assert_eq!(
            entries,
            vec![
                Entry::Header(Section::Calculator),
                Entry::Result(0),
                Entry::Header(Section::Apps),
                Entry::Result(1),
                Entry::Header(Section::Files),
                Entry::Result(2),
                Entry::Header(Section::Settings),
                Entry::Result(3),
                Entry::Header(Section::Tools),
                Entry::Result(4),
                Entry::Header(Section::Other),
                Entry::Result(5),
                Entry::Header(Section::Web),
                Entry::Result(6),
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
            Entry::Header(Section::Calculator),
            Entry::Result(0),
            Entry::Header(Section::Apps),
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
        let ids: Vec<&str> = panel.results().iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "calc-x",
                "app-x",
                "file-x",
                "setting-x",
                "tool-x",
                "other-x",
                "web-x"
            ]
        );
        assert_eq!(panel.filter(), SearchFilter::All);
        assert_eq!(panel.selected(), Some(0));

        // La flecha recorre solo filas de resultado, saltando encabezados.
        assert!(panel.key(VK_DOWN, false, false));
        assert_eq!(panel.selected(), Some(1));
        assert_eq!(
            panel.activate_selected(),
            Some(PanelAction::Open("launch:app-x".into()))
        );
        assert!(panel.move_selection(5));
        assert_eq!(panel.selected(), Some(6));
        assert!(!panel.move_selection(1));
        assert_eq!(panel.selected(), Some(6));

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
        assert!(solo_apps.set_filter(SearchFilter::Files));
        assert!(solo_apps.results().is_empty());
        assert_eq!(solo_apps.selected(), None);
        assert!(!solo_apps.key(VK_RETURN, false, false));
        assert_eq!(solo_apps.take_action(), None);
    }

    #[test]
    fn enter_con_filtro_web_y_calculadora_abre_su_resultado() {
        let mut panel = panel_mixto();
        panel.set_query("x");

        // Filtro Calculadora (índice 6 en FILTERS).
        assert!(panel.select_filter(6));
        assert_eq!(panel.filter(), SearchFilter::Calculator);
        assert_eq!(panel.results().len(), 1);
        assert_eq!(panel.selected(), Some(0));
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(
            panel.take_action(),
            Some(PanelAction::Open("launch:calc-x".into()))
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
}

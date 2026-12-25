//! Panel de búsqueda: caja de texto, filtros por tipo y resultados agrupados por secciones.
//!
//! `draw`/`draw_embedded` guardan la geometría de la última vista (caja, chips, lista y
//! menú) y registran las regiones `search.input`, `search.filter` (extra = índice del
//! chip), `search.list` (extra = índice en los resultados visibles) y `search.action`
//! (extra = opción del menú de acciones de una fila). `click` usa esa geometría.
//! Enter no devuelve el valor directamente porque `key` solo informa si la tecla se
//! manejó: la acción queda pendiente y se recoge con [`SearchPanel::take_action`].
//!
//! Filtros y secciones:
//! - Seis chips compactos en el orden de [`FILTERS`]: Todo, Apps, Archivos, Ajustes,
//!   Herramientas y Web. El texto se dibuja a 10.5 px y cada ancho se mide en cada
//!   dibujo con `Painter::measure_text` más 18 DIP de relleno (mínimo 38 DIP). El
//!   espacio sobrante se reparte por igual entre todos; si no caben se escalan en
//!   proporción, sin scroll horizontal.
//! - Con `Todo` los resultados se agrupan en secciones con encabezado de 22 DIP en este
//!   orden: Apps, Archivos, Ajustes, Herramientas, Otros y Web. La web queda siempre al
//!   final como acción aparte.
//! - Con un filtro concreto solo se muestra su sección, sin encabezado.
//! - `results()` devuelve los resultados visibles en el orden en que se dibujan (tras
//!   filtrar y agrupar); `selected()` y `activate_selected()` usan ese mismo índice y
//!   `move_selection` recorre solo las filas de resultado, saltando los encabezados.
//! - Al hacer clic en un resultado de tipo Archivo o App se abre un menú de acciones
//!   anclado a la fila (Abrir, Mostrar en el explorador / Abrir ubicación y Copiar
//!   ruta); el resto de tipos se abren directamente. Enter siempre abre el seleccionado.

use dux_contracts::search::{SearchKind, SearchResult};
use dux_ui::input::{Key, TextField};
use dux_ui::list::ListState;
use dux_ui::{Align, Painter, Rect, Result, Rgba, TextStyle, Theme};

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
/// Región de cada opción del menú de acciones; `extra` es [`ACTION_OPEN`],
/// [`ACTION_REVEAL`] o [`ACTION_COPY`].
pub const ACTION_ID: &str = "search.action";
/// Opción "Abrir" del menú de acciones.
pub const ACTION_OPEN: u64 = 0;
/// Opción "Mostrar en el explorador" (archivos) o "Abrir ubicación" (apps).
pub const ACTION_REVEAL: u64 = 1;
/// Opción "Copiar ruta" del menú de acciones.
pub const ACTION_COPY: u64 = 2;

/// Acción que la app debe ejecutar tras un clic o una tecla.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
    Reveal(String),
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
}

/// Orden de los chips (y de sus índices en `SEARCH_FILTER`).
pub const FILTERS: [SearchFilter; 6] = [
    SearchFilter::All,
    SearchFilter::Apps,
    SearchFilter::Files,
    SearchFilter::Settings,
    SearchFilter::Tools,
    SearchFilter::Web,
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
        }
    }
}

/// Secciones de la vista `Todo`, en orden de dibujo (Web siempre al final).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Apps,
    Files,
    Settings,
    Tools,
    Other,
    Web,
}

const SECTIONS: [Section; 6] = [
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
            Self::Apps => "Apps",
            Self::Files => "Archivos",
            Self::Settings => "Ajustes",
            Self::Tools => "Herramientas",
            Self::Other => "Otros",
            Self::Web => "Web",
        }
    }
}

/// Opción del menú de acciones de una fila de Archivo o App.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuOption {
    Open,
    Reveal,
    CopyPath,
}

impl MenuOption {
    fn extra(self) -> u64 {
        match self {
            Self::Open => ACTION_OPEN,
            Self::Reveal => ACTION_REVEAL,
            Self::CopyPath => ACTION_COPY,
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Open => GLYPH_OPEN,
            Self::Reveal => GLYPH_FOLDER,
            Self::CopyPath => GLYPH_COPY,
        }
    }

    fn label(self, kind: SearchKind) -> String {
        match self {
            Self::Open => t_or("search.action.open", "Abrir"),
            Self::Reveal if kind == SearchKind::App => {
                t_or("search.action.reveal_app", "Abrir ubicación")
            }
            Self::Reveal => t_or("search.action.reveal", "Mostrar en el explorador"),
            Self::CopyPath => t_or("search.action.copy_path", "Copiar ruta"),
        }
    }
}

/// Opciones del menú según el tipo de resultado; vacío si el clic abre directamente.
fn menu_options(kind: SearchKind) -> &'static [MenuOption] {
    match kind {
        SearchKind::File => &[MenuOption::Open, MenuOption::Reveal, MenuOption::CopyPath],
        SearchKind::App => &[MenuOption::Open, MenuOption::Reveal],
        _ => &[],
    }
}

/// Menú de acciones abierto, anclado a la fila `row` de [`SearchPanel::results`].
#[derive(Clone, Debug, PartialEq)]
struct MenuState {
    row: usize,
    kind: SearchKind,
    launch: String,
}

impl MenuState {
    fn action(&self, option: MenuOption) -> PanelAction {
        match option {
            MenuOption::Open => PanelAction::Open(self.launch.clone()),
            MenuOption::Reveal => PanelAction::Reveal(self.launch.clone()),
            MenuOption::CopyPath => PanelAction::Copy(self.launch.clone()),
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
const VK_BACK: u32 = 0x08;
const VK_RETURN: u32 = 0x0D;
const VK_ESCAPE: u32 = 0x1B;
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
const VK_APPS: u32 = 0x5D;
const VK_F10: u32 = 0x79;

// Menú de acciones por fila: tarjeta flotante sobre la lista.
const MENU_W: f32 = 208.0;
const MENU_ITEM_H: f32 = 30.0;
const MENU_PAD: f32 = 5.0;
const MENU_GAP: f32 = 4.0;
const MENU_MARGIN: f32 = 4.0;
const MENU_RADIUS: f32 = 11.0;
const MENU_ICON: f32 = 16.0;
const MENU_FONT: f32 = 12.0;

// Glifos de Segoe Fluent Icons / Segoe MDL2 Assets.
const GLYPH_SEARCH: &str = "\u{E721}";
const GLYPH_SETTING: &str = "\u{E713}";
const GLYPH_TOOL: &str = "\u{E90F}";
const GLYPH_APP: &str = "\u{E71D}";
const GLYPH_FILE: &str = "\u{E8A5}";
const GLYPH_WEB: &str = "\u{E774}";
const GLYPH_OPEN: &str = "\u{E8A7}";
const GLYPH_FOLDER: &str = "\u{E838}";
const GLYPH_COPY: &str = "\u{E8C8}";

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
    /// Tamaño de la última vista dibujada; acota el menú de acciones.
    view_size: (f32, f32),
    /// Menú de acciones abierto sobre una fila de Archivo o App.
    menu: Option<MenuState>,
    menu_rect: Rect,
    menu_rects: Vec<(MenuOption, Rect)>,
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
            view_size: (0.0, 0.0),
            menu: None,
            menu_rect: Rect::default(),
            menu_rects: Vec::new(),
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

    /// Verdadero si el menú de acciones de una fila está abierto.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// Fila (índice en [`SearchPanel::results`]) a la que pertenece el menú abierto.
    pub fn menu_row(&self) -> Option<usize> {
        self.menu.as_ref().map(|menu| menu.row)
    }

    /// Filtro activo de la fila de chips.
    pub fn filter(&self) -> SearchFilter {
        self.filter
    }

    /// Cambia el filtro activo y recalcula la vista sin volver a consultar proveedores;
    /// la selección vuelve al primer resultado visible y el scroll a cero. Cierra el
    /// menú de acciones.
    pub fn set_filter(&mut self, filter: SearchFilter) -> bool {
        self.close_menu();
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
    /// visible. Cierra el menú de acciones. Devuelve si cambió.
    pub fn move_selection(&mut self, delta: isize) -> bool {
        self.close_menu();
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
        self.view_size = (width, height);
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
            "Busca apps, archivos, ajustes o herramientas",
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
            self.close_menu();
            draw_hint(painter, theme, list_rect, embedded)?;
            return Ok(());
        }
        if self.results.is_empty() {
            self.close_menu();
            draw_empty(painter, theme, list_rect, embedded)?;
            return Ok(());
        }
        self.draw_entries(painter, theme, list_rect)?;
        self.layout_menu();
        if self.menu.is_some() {
            self.draw_menu(painter, theme)?;
        }
        Ok(())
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
    /// acción; en un encabezado o fuera de la lista no hace nada. Con el menú de acciones
    /// abierto, un clic en una opción devuelve su acción y cierra el menú; un clic fuera
    /// solo lo cierra sin activar nada. Sin menú, un clic en una fila de Archivo o App la
    /// selecciona y abre su menú (devuelve `None`); el resto de tipos devuelve `Open`.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        if self.menu.is_some() {
            let option = self
                .menu_rects
                .iter()
                .find(|(_, rect)| rect.contains(x, y))
                .map(|(option, _)| *option);
            let action =
                option.and_then(|option| self.menu.as_ref().map(|menu| menu.action(option)));
            self.close_menu();
            return action;
        }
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
        let mut hit = None;
        for entry in &self.entries {
            let height = entry_height(*entry, self.row_h);
            if relative_y >= top && relative_y < top + height {
                if let Entry::Result(index) = *entry {
                    hit = Some(index);
                }
                break;
            }
            top += height;
        }
        let index = hit?;
        let result = self.results.get(index)?;
        let launch = result.launch.clone();
        let kind = result.kind;
        self.list.selected = Some(index);
        self.pending = None;
        if menu_options(kind).is_empty() {
            return Some(PanelAction::Open(launch));
        }
        self.open_menu(index);
        None
    }

    /// Procesa una tecla virtual. Devuelve si se manejó. Ctrl+C y Ctrl+V no se manejan
    /// aquí: la app usa `copy` y `paste` con el portapapeles del sistema. Con el menú
    /// abierto, Escape lo cierra y consume la tecla, Enter abre directamente el resultado
    /// seleccionado y las flechas mueven la selección; Mayús+F10 o la tecla Menú lo
    /// abren o cierran para el resultado seleccionado.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match vk {
            VK_ESCAPE if self.menu.is_some() => {
                self.close_menu();
                true
            }
            VK_APPS => self.toggle_menu_selected(),
            VK_F10 if shift => self.toggle_menu_selected(),
            VK_UP => self.move_selection(-1),
            VK_DOWN => self.move_selection(1),
            VK_RETURN => {
                self.close_menu();
                match self.activate_selected() {
                    Some(action) => {
                        self.pending = Some(action);
                        true
                    }
                    None => false,
                }
            }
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
        let changed = self.list.scroll != before;
        if changed {
            self.close_menu();
        }
        changed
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
        self.close_menu();
    }

    fn close_menu(&mut self) {
        self.menu = None;
        self.menu_rect = Rect::default();
        self.menu_rects.clear();
    }

    /// Abre el menú de acciones de la fila `row` si su tipo tiene opciones.
    fn open_menu(&mut self, row: usize) {
        let Some(result) = self.results.get(row) else {
            self.close_menu();
            return;
        };
        if menu_options(result.kind).is_empty() {
            self.close_menu();
            return;
        }
        self.menu = Some(MenuState {
            row,
            kind: result.kind,
            launch: result.launch.clone(),
        });
        self.layout_menu();
    }

    /// Alterna el menú de acciones del resultado seleccionado (tecla Menú / Mayús+F10).
    fn toggle_menu_selected(&mut self) -> bool {
        if self.menu.is_some() {
            self.close_menu();
            return true;
        }
        let Some(row) = self.list.selected else {
            return false;
        };
        let Some(result) = self.results.get(row) else {
            return false;
        };
        if menu_options(result.kind).is_empty() {
            return false;
        }
        self.open_menu(row);
        true
    }

    /// Calcula el rectángulo del menú y el de sus opciones a partir de la geometría de
    /// la última vista. Se ancla a la fila: debajo si cabe y si no, encima; siempre dentro
    /// del panel.
    fn layout_menu(&mut self) {
        self.menu_rect = Rect::default();
        self.menu_rects.clear();
        let Some((row, kind)) = self.menu.as_ref().map(|menu| (menu.row, menu.kind)) else {
            return;
        };
        let options = menu_options(kind);
        let (view_w, view_h) = self.view_size;
        if options.is_empty() || view_w <= 0.0 || view_h <= 0.0 || self.list_rect.w <= 0.0 {
            return;
        }
        let Some((top, bottom)) = result_bounds(&self.entries, row, self.row_h) else {
            return;
        };
        let row_top = self.list_rect.y - self.list.scroll + top;
        let row_bottom = self.list_rect.y - self.list.scroll + bottom;
        let width = MENU_W.min((view_w - MENU_MARGIN * 2.0).max(0.0));
        if width <= 0.0 {
            return;
        }
        let height = MENU_PAD * 2.0 + options.len() as f32 * MENU_ITEM_H;
        let max_x = (view_w - MENU_MARGIN - width).max(MENU_MARGIN);
        let x = (self.list_rect.x + 40.0).clamp(MENU_MARGIN, max_x);
        let below = row_bottom + MENU_GAP;
        let above = row_top - MENU_GAP - height;
        let y = if below + height <= view_h - MENU_MARGIN {
            below
        } else if above >= MENU_MARGIN {
            above
        } else {
            (view_h - MENU_MARGIN - height).max(MENU_MARGIN)
        };
        let rect = Rect::new(x, y, width, height);
        self.menu_rect = rect;
        for (index, option) in options.iter().enumerate() {
            self.menu_rects.push((
                *option,
                Rect::new(
                    rect.x + MENU_PAD,
                    rect.y + MENU_PAD + index as f32 * MENU_ITEM_H,
                    (rect.w - MENU_PAD * 2.0).max(0.0),
                    MENU_ITEM_H,
                ),
            ));
        }
    }

    /// Dibuja el menú de acciones encima de la lista y registra sus regiones después de
    /// las de la lista para que tengan prioridad.
    fn draw_menu(&mut self, painter: &mut Painter<'_>, theme: &Theme) -> Result<()> {
        let Some(kind) = self.menu.as_ref().map(|menu| menu.kind) else {
            return Ok(());
        };
        let rect = self.menu_rect;
        if rect.w <= 0.0 || rect.h <= 0.0 || self.menu_rects.is_empty() {
            return Ok(());
        }
        // Sombra suave, tarjeta y borde.
        painter.rounded_rect(
            Rect::new(rect.x + 1.0, rect.y + 3.0, (rect.w - 2.0).max(0.0), rect.h),
            MENU_RADIUS,
            Rgba(0, 0, 0, 70),
        )?;
        painter.rounded_rect(rect, MENU_RADIUS, theme.card)?;
        painter.round_rect_stroke(rect, MENU_RADIUS, 1.0, theme.border)?;
        for (option, item) in &self.menu_rects {
            let icon = Rect::new(
                item.x + 10.0,
                item.y + (item.h - MENU_ICON) / 2.0,
                MENU_ICON,
                MENU_ICON,
            );
            painter.icon(option.glyph(), icon, 14.0, theme.accent, Align::Center)?;
            let text_x = icon.x + icon.w + 9.0;
            let text_w = (item.x + item.w - 10.0 - text_x).max(0.0);
            let label = option.label(kind);
            painter.text(
                &label,
                Rect::new(text_x, item.y, text_w, item.h),
                TextStyle::new(MENU_FONT, 600, theme.text, Align::Left),
            )?;
            painter.region_with(ACTION_ID, *item, option.extra());
        }
        Ok(())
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
    let suggestions = t_or(
        "search.suggestions",
        "Prueba con el nombre de una app, un archivo o un ajuste",
    );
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
    let hint = t_or("search.empty_hint", "Prueba con otra palabra");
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
    let title_rect = Rect::new(text_x, mid - 21.0, text_w, 20.0);
    let subtitle_rect = Rect::new(text_x, mid + 1.0, text_w, 18.0);
    painter.text(
        &result.title,
        title_rect,
        TextStyle::new(13.5, 600, theme.text, Align::Left),
    )?;
    let subtitle = if result.subtitle.trim().is_empty() {
        kind_label(result.kind)
    } else {
        result.subtitle.clone()
    };
    painter.text(
        &subtitle,
        subtitle_rect,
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
            Some(PanelAction::Open("C:\\alpha.lnk".into()))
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
        panel.set_filter(SearchFilter::Files);
        panel
    }

    #[test]
    fn clic_en_archivo_abre_menu_y_cada_opcion_devuelve_su_accion() {
        let mut panel = panel_mixto();
        panel.set_query("x");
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
        assert!(panel.set_filter(SearchFilter::Files));
        abrir(&mut panel);
        panel.set_query("file");
        assert!(!panel.menu_open());

        abrir(&mut panel);
        assert!(panel.char_input('a'));
        assert_eq!(panel.query(), "filea");
        assert!(!panel.menu_open());

        panel.set_query("file");
        abrir(&mut panel);
        assert!(panel.paste("x"));
        assert_eq!(panel.query(), "filex");
        assert!(!panel.menu_open());

        // Las flechas cierran el menú y mueven la selección.
        panel.set_query("file");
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
}

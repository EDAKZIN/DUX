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

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use dux_contracts::search::{SearchKind, SearchResult};
use dux_ui::input::{Key, TextField};
use dux_ui::list::ListState;
use dux_ui::{Align, Painter, Rect, Result, Rgba, TextStyle, Theme};

use crate::index::Wake;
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

/// Cada cuánto se pide reconstruir en segundo plano los índices de archivos y apps al
/// volver a buscar; así aparecen los archivos y accesos nuevos sin reiniciar.
const INDEX_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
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

/// Consulta enviada al hilo de búsqueda.
struct SearchRequest {
    epoch: u64,
    query: String,
    limit: usize,
}

/// Respuesta del hilo de búsqueda; `epoch` descarta resultados de consultas viejas e
/// `index_version` es la versión de los índices en segundo plano usada al consultar.
struct SearchResponse {
    epoch: u64,
    index_version: u64,
    results: Vec<SearchResult>,
}

/// Hilo único de consulta: agrupa las teclas pendientes y solo busca la más reciente.
/// Descarta el resultado si mientras buscaba llegó una consulta nueva.
fn search_worker(
    service: Arc<SearchService>,
    requests: Receiver<SearchRequest>,
    responses: Sender<SearchResponse>,
    wake: Arc<Wake>,
) {
    let mut request = match requests.recv() {
        Ok(request) => request,
        Err(_) => return,
    };
    loop {
        while let Ok(newer) = requests.try_recv() {
            request = newer;
        }
        let index_version = service.index_version();
        let results = service.query(&request.query, request.limit);
        match requests.try_recv() {
            Ok(newer) => {
                request = newer;
                continue;
            }
            Err(TryRecvError::Empty) => {
                let _ = responses.send(SearchResponse {
                    epoch: request.epoch,
                    index_version,
                    results,
                });
                wake.notify();
            }
            Err(TryRecvError::Disconnected) => {
                let _ = responses.send(SearchResponse {
                    epoch: request.epoch,
                    index_version,
                    results,
                });
                wake.notify();
                return;
            }
        }
        request = match requests.recv() {
            Ok(request) => request,
            Err(_) => return,
        };
    }
}

/// Panel de búsqueda unificada. Mantiene el foco en la caja de texto, el filtro activo y
/// una selección en la lista; la app redibuja tras cada evento.
pub struct SearchPanel {
    service: Arc<SearchService>,
    /// Envío de consultas al hilo de búsqueda; `None` si no se pudo crear el hilo.
    request_tx: Option<Sender<SearchRequest>>,
    /// Respuestas del hilo de búsqueda, recogidas en `tick`.
    response_rx: Receiver<SearchResponse>,
    /// Callback que despierta al hilo de UI al llegar resultados o publicarse un índice.
    wake: Arc<Wake>,
    /// Última consulta emitida; solo se aplican respuestas de esta época.
    epoch: u64,
    /// Verdadero mientras haya una consulta enviada sin respuesta aplicada.
    searching: bool,
    /// Versión de los índices en segundo plano ya reflejada en `all_results`.
    index_version: u64,
    /// Momento del último refresco de índices pedido al servicio.
    last_index_refresh: Option<Instant>,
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
        let service = Arc::new(service);
        let wake = Arc::new(Wake::default());
        let (request_tx, request_rx) = mpsc::channel();
        let (response_tx, response_rx) = mpsc::channel();
        let worker_service = Arc::clone(&service);
        let worker_wake = Arc::clone(&wake);
        let spawned = thread::Builder::new()
            .name("dux-search-query".into())
            .spawn(move || search_worker(worker_service, request_rx, response_tx, worker_wake));
        let request_tx = if spawned.is_ok() {
            Some(request_tx)
        } else {
            None
        };
        Self {
            service,
            request_tx,
            response_rx,
            wake,
            epoch: 0,
            searching: false,
            index_version: 0,
            last_index_refresh: None,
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

    /// Callback que despierta el hilo de UI cuando hay resultados nuevos o cambia un
    /// índice en segundo plano; la app debe llamar a [`SearchPanel::tick`] al despertar.
    pub fn set_waker(&mut self, waker: impl Fn() + Send + Sync + 'static) {
        let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(waker);
        self.wake.set(Arc::clone(&waker));
        self.service.set_index_waker(move || waker());
    }

    /// Pide reconstruir en segundo plano los índices de archivos y apps; los resultados se
    /// repiten solos cuando termina (`tick`). No bloquea.
    pub fn refresh_indexes(&mut self) {
        self.service.refresh_indexes();
        self.last_index_refresh = Some(Instant::now());
    }

    /// Verdadero si hay una consulta esperando resultados o un índice por publicarse.
    pub fn wants_ticks(&self) -> bool {
        if self.field.edit.text().trim().is_empty() {
            return false;
        }
        self.searching
            || self.service.is_indexing()
            || self.service.index_version() != self.index_version
    }

    /// Recoge resultados del hilo de búsqueda y repite la consulta si cambió algún
    /// índice en segundo plano. Devuelve si la vista cambió.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        while let Ok(response) = self.response_rx.try_recv() {
            if response.epoch == self.epoch && self.searching {
                self.all_results = response.results;
                self.index_version = response.index_version;
                self.searching = false;
                self.rebuild_visible();
                changed = true;
            }
        }
        if self.field.edit.text().trim().is_empty() {
            self.index_version = self.service.index_version();
            return changed;
        }
        if self.service.index_version() != self.index_version {
            self.refresh_results();
            changed = true;
        }
        changed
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
        let query = self.field.edit.text().to_string();
        self.epoch = self.epoch.wrapping_add(1);
        self.pending = None;
        self.close_menu();
        self.list.scroll = 0.0;
        self.list.selected = (!self.results.is_empty()).then_some(0);
        if query.trim().is_empty() {
            self.searching = false;
            self.index_version = self.service.index_version();
            self.all_results.clear();
            self.rebuild_visible();
            return;
        }
        if self
            .last_index_refresh
            .is_none_or(|at| at.elapsed() >= INDEX_REFRESH_INTERVAL)
        {
            self.refresh_indexes();
        }
        let Some(request_tx) = &self.request_tx else {
            // Respaldo si no se pudo crear el hilo de búsqueda.
            self.index_version = self.service.index_version();
            self.all_results = self.service.query(&query, QUERY_LIMIT);
            self.searching = false;
            self.rebuild_visible();
            return;
        };
        self.searching = true;
        self.index_version = self.service.index_version();
        let _ = request_tx.send(SearchRequest {
            epoch: self.epoch,
            query,
            limit: QUERY_LIMIT,
        });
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
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

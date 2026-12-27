//! Panel de Herramientas: catalogo de tarjetas con categorias y busqueda, y vista de
//! herramienta con formulario, ejecucion y resultado.
//!
//! Identidad visual: cada categoria tiene un color de acento suave y un glifo; la ficha de
//! cada tarjeta y de la cabecera de la herramienta usan ese color con una variante de
//! luminosidad (85/100/115 %) derivada de un hash FNV del id, y el tema claro lo oscurece
//! ~62 % (`ink`). Solo se tiñen fichas, iconos de categoria, estrella favorita y una barra
//! pequena en la tarjeta; el resto del panel sigue monocromo y de vidrio.
//!
//! Regiones propias: `tools.search`, `tools.search_clear`, `tools.chip` (categorias),
//! `tools.item` (tarjetas), `tools.fav`, `tools.filters_clear`, `tools.back`,
//! `tools.execute`, `tools.cancel`, `tools.preview`, `tools.copy`, `tools.open`,
//! `tools.raw_toggle`, `tools.file` y `tools.folder`. Las del formulario las registra
//! `FormState` (`form.*`).
//!
//! Flujo unico: formulario arriba y resultado debajo en la misma vista. Las herramientas
//! `Live`/`Instant` se ejecutan solas tras un debounce y no muestran «Ejecutar» ni
//! «Limpiar»; las `Manual` muestran «Ejecutar» solo cuando el formulario es valido y
//! atenuan el resultado anterior si se editan campos.

use dux_contracts::result::{
    BarsView, CodeView, ColorView, DiffView, FilesView, KeyValuesView, PaletteView, ResultView,
    SpeedTestView, StatsView, TableView,
};
use dux_contracts::tool::{
    Category, FieldKind, RunMode, ToolDescriptor, ToolField, ToolInput, ToolOutput,
};
use dux_core::{i18n, logging, storage};
use dux_platform::dialog;
use dux_preview::{PreviewKind, PreviewRequest, PreviewValues};
use dux_tools::ToolRegistry;
use dux_ui::form::{FormAction, FormState, PickKind, VK_BACK};
use dux_ui::input::{Key, TextField};
use dux_ui::kit;
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle, arc_point};
use dux_ui::widgets;
use dux_ui::{Result, Rgba, Theme};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

pub const SEARCH_ID: &str = "tools.search";
pub const SEARCH_CLEAR_ID: &str = "tools.search_clear";
pub const CHIP_ID: &str = "tools.chip";
pub const ITEM_ID: &str = "tools.item";
pub const FAV_ID: &str = "tools.fav";
pub const FILTERS_CLEAR_ID: &str = "tools.filters_clear";
pub const EXECUTE_ID: &str = "tools.execute";
pub const CANCEL_ID: &str = "tools.cancel";
pub const COPY_ID: &str = "tools.copy";
/// Accion primaria del resultado: abre el archivo o la carpeta de salida.
pub const OPEN_ID: &str = "tools.open";
pub const BACK_ID: &str = "tools.back";
pub const FILE_ID: &str = "tools.file";
pub const FOLDER_ID: &str = "tools.folder";
/// Conmutador `Vista | Texto` de la cabecera del resultado.
pub const RAW_TOGGLE_ID: &str = "tools.raw_toggle";
/// Region clicable de cada tecla del teclado en pantalla; `extra` es el índice de la tecla.
pub const KEYPAD_ID: &str = "tools.keypad";
/// Boton "Vista previa" de la barra de acciones: abre la ventana externa de vista previa.
pub const PREVIEW_ID: &str = "tools.preview";

const PAD: f32 = 12.0;
const HEADER_Y: f32 = 8.0;
const HEADER_H: f32 = 34.0;
const CONTENT_TOP: f32 = 52.0;
/// Espacio extra bajo la cabecera cuando se muestra la barra con "Vista previa".
const PREVIEW_BAR_H: f32 = 34.0;
const PREVIEW_BAR_BTN_H: f32 = 30.0;
const FOOTER_H: f32 = 34.0;
const SEARCH_W: f32 = 252.0;
const SIDEBAR_W: f32 = 136.0;
const SIDEBAR_GAP: f32 = 10.0;
const SIDEBAR_ITEM_H: f32 = 23.0;
const CARD_MIN_W: f32 = 196.0;
const CARD_H: f32 = 64.0;
const CARD_GAP: f32 = 8.0;
const SCROLLBAR_W: f32 = 8.0;
const LINK_H: f32 = 22.0;
const LINK_GAP: f32 = 2.0;
const LINKS_LABEL_H: f32 = 14.0;
/// Alto de la fila de enlaces compactos (fichas) en cuerpos bajos.
const COMPACT_LINKS_H: f32 = 24.0;
const LINE_H: f32 = 19.0;
const RESULT_FONT: f32 = 12.5;
const MAX_RESULT_LINES: usize = 8;
const MAX_WRAP_LINES: usize = 320;
const RECENT_LIMIT: usize = 12;
const MAX_LINKS: usize = 4;
/// Alto de los botones de la cabecera del resultado (abrir, copiar y conmutador).
const RESULT_BUTTON_H: f32 = 26.0;
/// Alto del boton de icono (copiar compacto).
const RESULT_ICON_BTN: f32 = 28.0;
/// Ancho del glifo y separacion glifo-texto en los botones del resultado.
const RESULT_ICON_W: f32 = 12.0;
const RESULT_ICON_GAP: f32 = 5.0;

/// Debounce de las herramientas `Live` (teclear o cambiar un campo).
const LIVE_DEBOUNCE: Duration = Duration::from_millis(150);
/// Debounce de las herramientas `Instant` (elegir archivo o cambiar un campo).
const INSTANT_DEBOUNCE: Duration = Duration::from_millis(300);
/// Separacion entre el formulario y el resultado en la vista unica.
const SECTION_GAP: f32 = 8.0;
/// Ancho minimo para repartir formulario (izquierda) y resultado (derecha) en dos columnas.
const TWO_COL_MIN_W: f32 = 480.0;
/// Alto minimo reservado al bloque de formulario cuando hay resultado.
const FORM_PANE_MIN_H: f32 = 56.0;
/// Alto minimo reservado al bloque de resultado cuando hay formulario.
const RESULT_PANE_MIN_H: f32 = 64.0;
/// Alto de la cabecera del resultado (insignia, titulo y acciones).
const RESULT_HEADER_H: f32 = 30.0;
/// Fraccion maxima del cuerpo que ocupa el formulario cuando ya hay resultado.
const FORM_MAX_FRAC: f32 = 0.40;
/// Medidas del layout vertical de `FormState` (para estimar su alto natural).
const FORM_PAD_TOP: f32 = 4.0;
const FORM_PAD_BOTTOM: f32 = 12.0;
const FORM_LABEL_H: f32 = 18.0;
const FORM_HINT_H: f32 = 16.0;
const FORM_CONTROL_H: f32 = 38.0;
const FORM_MULTILINE_H: f32 = 132.0;
const FORM_FIELD_GAP: f32 = 12.0;

// Medidas y textos del teclado en pantalla de las calculadoras (en DIP).
/// Campo de expresion que edita el teclado.
const KEYPAD_FIELD: &str = "expression";
/// Separacion entre el formulario y el teclado cuando van lado a lado.
const KEYPAD_GAP: f32 = 12.0;
/// Ancho minimo reservado al formulario cuando el teclado va a su derecha.
const KEYPAD_MIN_FORM_W: f32 = 170.0;
/// Ancho minimo del area para colocar el teclado junto al formulario; si no, va debajo.
const KEYPAD_SIDE_MIN_W: f32 = 400.0;
const KEYPAD_KEY_H_MIN: f32 = 24.0;
const KEYPAD_KEY_H_MAX: f32 = 32.0;
const KEYPAD_RADIUS: f32 = 8.0;

/// Accion que ejecuta cada tecla del teclado en pantalla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeypadAction {
    Insert(&'static str),
    Backspace,
    Clear,
    Execute,
}

/// Tecla del teclado en pantalla: etiqueta visible y accion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeypadKey {
    label: &'static str,
    action: KeypadAction,
}

/// Descripcion de un teclado: filas de teclas y medidas preferidas.
struct KeypadSpec {
    rows: &'static [&'static [KeypadKey]],
    key_w: f32,
    min_key_w: f32,
    gap: f32,
}

const fn ins(label: &'static str, text: &'static str) -> KeypadKey {
    KeypadKey {
        label,
        action: KeypadAction::Insert(text),
    }
}

const KEY_BACK: KeypadKey = KeypadKey {
    label: "⌫",
    action: KeypadAction::Backspace,
};
const KEY_CLEAR: KeypadKey = KeypadKey {
    label: "C",
    action: KeypadAction::Clear,
};
const KEY_EQUALS: KeypadKey = KeypadKey {
    label: "=",
    action: KeypadAction::Execute,
};

const KEYPAD_BASIC_ROWS: &[&[KeypadKey]] = &[
    &[
        ins("7", "7"),
        ins("8", "8"),
        ins("9", "9"),
        ins("÷", "÷"),
        KEY_BACK,
    ],
    &[
        ins("4", "4"),
        ins("5", "5"),
        ins("6", "6"),
        ins("×", "×"),
        KEY_CLEAR,
    ],
    &[
        ins("1", "1"),
        ins("2", "2"),
        ins("3", "3"),
        ins("−", "−"),
        ins("(", "("),
    ],
    &[
        ins("0", "0"),
        ins(".", "."),
        KEY_EQUALS,
        ins("+", "+"),
        ins(")", ")"),
    ],
    &[ins("%", "%"), ins("^", "^")],
];

const KEYPAD_SCIENTIFIC_ROWS: &[&[KeypadKey]] = &[
    &[
        ins("sin", "sin("),
        ins("cos", "cos("),
        ins("tan", "tan("),
        ins("asin", "asin("),
        ins("acos", "acos("),
        ins("atan", "atan("),
        ins("√", "sqrt("),
    ],
    &[
        ins("7", "7"),
        ins("8", "8"),
        ins("9", "9"),
        ins("÷", "÷"),
        ins("ln", "ln("),
        ins("log", "log("),
        ins("π", "pi"),
    ],
    &[
        ins("4", "4"),
        ins("5", "5"),
        ins("6", "6"),
        ins("×", "×"),
        ins("e", "e"),
        ins("(", "("),
        ins(")", ")"),
    ],
    &[
        ins("1", "1"),
        ins("2", "2"),
        ins("3", "3"),
        ins("−", "−"),
        ins("x^y", "^"),
        ins("%", "%"),
        KEY_BACK,
    ],
    &[
        ins("0", "0"),
        ins(".", "."),
        KEY_EQUALS,
        ins("+", "+"),
        KEY_CLEAR,
        ins("abs", "abs("),
        ins("cbrt", "cbrt("),
    ],
];

const KEYPAD_BASIC: KeypadSpec = KeypadSpec {
    rows: KEYPAD_BASIC_ROWS,
    key_w: 50.0,
    min_key_w: 32.0,
    gap: 5.0,
};
const KEYPAD_SCIENTIFIC: KeypadSpec = KeypadSpec {
    rows: KEYPAD_SCIENTIFIC_ROWS,
    key_w: 44.0,
    min_key_w: 30.0,
    gap: 4.0,
};

/// Teclado correspondiente a la herramienta abierta (solo las dos calculadoras).
fn keypad_spec(tool_id: &str) -> Option<&'static KeypadSpec> {
    match tool_id {
        "calc.basic" => Some(&KEYPAD_BASIC),
        "calc.scientific" => Some(&KEYPAD_SCIENTIFIC),
        _ => None,
    }
}

/// Tecla con el indice lineal indicado (orden de filas y columnas).
fn keypad_key_at(spec: &KeypadSpec, index: usize) -> Option<KeypadKey> {
    spec.rows
        .iter()
        .flat_map(|row| row.iter())
        .nth(index)
        .copied()
}

/// Reparto del area del formulario entre los campos y el teclado.
#[derive(Clone, Copy, Debug, Default)]
struct KeypadLayout {
    /// Zona disponible para `FormState::draw`.
    form: Rect,
    /// Caja que ocupa el teclado (dentro del area del formulario).
    keypad: Rect,
    key_w: f32,
    key_h: f32,
    gap: f32,
    /// Verdadero si el teclado va a la derecha del formulario.
    beside: bool,
}

/// Calcula el reparto: teclado a la derecha si el ancho lo permite; si no, debajo.
fn keypad_layout(spec: &KeypadSpec, area: Rect) -> KeypadLayout {
    let cols = spec
        .rows
        .iter()
        .map(|row| row.len())
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let rows = spec.rows.len().max(1) as f32;
    let gap = spec.gap;
    if !area.w.is_finite() || !area.h.is_finite() || area.w <= 0.0 || area.h <= 0.0 {
        return KeypadLayout {
            form: area,
            keypad: Rect::new(area.x, area.y, 0.0, 0.0),
            key_w: 0.0,
            key_h: 0.0,
            gap,
            beside: false,
        };
    }
    let natural_w = cols * spec.key_w + (cols - 1.0) * gap;
    let min_w = cols * spec.min_key_w + (cols - 1.0) * gap;
    if area.w >= KEYPAD_SIDE_MIN_W {
        let budget = natural_w.min((area.w - KEYPAD_MIN_FORM_W - KEYPAD_GAP).max(min_w));
        let key_w = ((budget - (cols - 1.0) * gap) / cols).clamp(spec.min_key_w, spec.key_w);
        let kp_w = cols * key_w + (cols - 1.0) * gap;
        let avail_h = (area.h - 8.0).max(0.0);
        let key_h =
            ((avail_h - (rows - 1.0) * gap) / rows).clamp(KEYPAD_KEY_H_MIN, KEYPAD_KEY_H_MAX);
        let kp_h = rows * key_h + (rows - 1.0) * gap;
        let form_w = (area.w - kp_w - KEYPAD_GAP).max(0.0);
        KeypadLayout {
            form: Rect::new(area.x, area.y, form_w, area.h),
            keypad: Rect::new(
                area.x + (area.w - kp_w).max(0.0),
                area.y + ((area.h - kp_h) / 2.0).max(0.0),
                kp_w,
                kp_h,
            ),
            key_w,
            key_h,
            gap,
            beside: true,
        }
    } else {
        let key_w =
            ((area.w - (cols - 1.0) * gap) / cols).clamp(16.0_f32.min(spec.key_w), spec.key_w);
        let kp_w = cols * key_w + (cols - 1.0) * gap;
        let key_h = ((area.h * 0.45 - (rows - 1.0) * gap) / rows).clamp(16.0, 26.0);
        let kp_h = rows * key_h + (rows - 1.0) * gap;
        let visible_h = kp_h.min(area.h);
        let form_h = (area.h - kp_h - 6.0).max(0.0);
        KeypadLayout {
            form: Rect::new(area.x, area.y, area.w, form_h),
            keypad: Rect::new(
                area.x + ((area.w - kp_w) / 2.0).max(0.0),
                area.y + area.h - visible_h,
                kp_w,
                visible_h,
            ),
            key_w,
            key_h,
            gap,
            beside: false,
        }
    }
}

// Medidas de las vistas de resultado (en DIP).
const SECTION_TITLE_H: f32 = 18.0;
const SECTION_TITLE_GAP: f32 = 4.0;
const STATS_GAP: f32 = 8.0;
const STATS_HERO_H: f32 = 90.0;
const STATS_CARD_H: f32 = 66.0;
const STATS_HERO_H_SMALL: f32 = 74.0;
const STATS_CARD_H_SMALL: f32 = 58.0;
/// Por debajo de este ancho las tarjetas KPI usan alturas compactas para caber mejor.
const STATS_COMPACT_BREAK: f32 = 480.0;
const STATS_MIN_COMPACT_W: f32 = 132.0;
const STATS_WIDE_MIN: f32 = 320.0;
const STATS_MAX_COLS: usize = 4;
/// Ancho minimo para colocar los dos medidores de velocidad lado a lado; por debajo se apilan.
const SPEED_SIDE_MIN: f32 = 340.0;
/// Separacion horizontal entre los medidores y entre las tarjetas KPI.
const SPEED_GAP: f32 = 10.0;
/// Separacion vertical entre la fila de medidores y las tarjetas KPI.
const SPEED_ROW_GAP: f32 = 8.0;
/// Alto de cada tarjeta KPI compacta (latencia y servidor).
const SPEED_KPI_H: f32 = 40.0;
/// Separacion vertical entre las tarjetas KPI cuando se apilan.
const SPEED_KPI_GAP: f32 = 6.0;
/// Ancho minimo para poner latencia y servidor en la misma fila.
const SPEED_KPI_SIDE_MIN: f32 = 420.0;
/// Altos minimo y maximo de la fila de medidores.
const SPEED_GAUGE_MIN_H: f32 = 96.0;
const SPEED_GAUGE_MAX_H: f32 = 196.0;
/// Alto de cada medidor apilado en anchos estrechos: fraccion del ancho con topes.
const SPEED_STACK_FRAC: f32 = 0.52;
const SPEED_STACK_MIN_H: f32 = 108.0;
const SPEED_STACK_MAX_H: f32 = 148.0;
const BAR_ROW_H: f32 = 44.0;
const TABLE_ROW_H: f32 = 26.0;
const TABLE_HEADER_H: f32 = 26.0;
const FILES_FOLDER_H: f32 = 30.0;

/// Paleta pastel local de 10 tonos apagados, solo para barras (color para datos).
const CHART_PALETTE: [Rgba; 10] = [
    Rgba(0x7D, 0xD3, 0xFC, 255),
    Rgba(0x86, 0xEF, 0xAC, 255),
    Rgba(0xFC, 0xD3, 0x4D, 255),
    Rgba(0xC4, 0xB5, 0xFD, 255),
    Rgba(0xF9, 0xA8, 0xD4, 255),
    Rgba(0xFD, 0xBA, 0x74, 255),
    Rgba(0x5E, 0xEA, 0xD4, 255),
    Rgba(0xFC, 0xA5, 0xA5, 255),
    Rgba(0x93, 0xC5, 0xFD, 255),
    Rgba(0xCB, 0xD5, 0xE1, 255),
];

/// Tamano maximo (en bytes) de un archivo de texto que se carga al soltarlo.
const MAX_DROPPED_TEXT_BYTES: u64 = 4 * 1024 * 1024;
/// Bytes iniciales que se inspeccionan en busca de NUL para detectar binarios.
const DROPPED_BINARY_PROBE: usize = 8 * 1024;
/// Claves de campos `Text` auxiliares (patrones, nombres, sustituciones...) que no
/// representan el contenido de entrada al soltar un archivo.
const AUXILIARY_TEXT_KEYS: &[&str] = &[
    "name",
    "pattern",
    "find",
    "replace",
    "search",
    "query",
    "key",
    "prefix",
    "suffix",
    "from",
    "to",
    "from_tz",
    "to_tz",
    "start",
    "end",
    "extension",
    "from_ext",
    "to_ext",
];

const ICON_TOOLS: &str = "\u{E90F}";
const ICON_ALL: &str = "\u{E71D}";
const ICON_SEARCH: &str = "\u{E721}";
const ICON_BACK: &str = "\u{E76B}";
const ICON_CLOSE: &str = "\u{E711}";
const ICON_STAR: &str = "\u{E734}";
const ICON_STAR_FILLED: &str = "\u{E735}";
const ICON_FILE: &str = "\u{E8A5}";
const ICON_FOLDER: &str = "\u{E8B7}";
/// Ojo abierto: boton "Vista previa".
const ICON_EYE: &str = "\u{E890}";
/// Abrir archivo (mismo glifo que usan otros paneles para "Abrir").
const ICON_OPEN: &str = "\u{E8A7}";
/// Carpeta abierta: "Abrir carpeta".
const ICON_FOLDER_OPEN: &str = "\u{E838}";
/// Copiar al portapapeles.
const ICON_COPY: &str = "\u{E8C8}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_ERROR: &str = "\u{E783}";
const ICON_TEXT: &str = "\u{E8D2}";
const ICON_CODE: &str = "\u{E943}";
const ICON_CALC: &str = "\u{E8EF}";
const ICON_IMAGE: &str = "\u{EB9F}";
const ICON_AUDIO: &str = "\u{E8D6}";
const ICON_VIDEO: &str = "\u{E714}";
const ICON_GLOBE: &str = "\u{E774}";
const ICON_CLOCK: &str = "\u{E916}";
const ICON_MISC: &str = "\u{E7C3}";

/// Paleta local de acento por categoría (tema oscuro). Tonos suaves que solo tiñen la
/// ficha y el acento de la herramienta; el resto del panel sigue monocromo y de vidrio.
const CATEGORY_PALETTE: [(Category, Rgba); 10] = [
    (Category::Text, Rgba(0x9D, 0xB8, 0xFF, 255)),
    (Category::Dev, Rgba(0xC4, 0xB5, 0xFD, 255)),
    (Category::Calc, Rgba(0xFC, 0xD3, 0x4D, 255)),
    (Category::Files, Rgba(0x7D, 0xD3, 0xFC, 255)),
    (Category::Image, Rgba(0xF9, 0xA8, 0xD4, 255)),
    (Category::Audio, Rgba(0x86, 0xEF, 0xAC, 255)),
    (Category::Video, Rgba(0xFD, 0xBA, 0x74, 255)),
    (Category::Pdf, Rgba(0xFC, 0xA5, 0xA5, 255)),
    (Category::Network, Rgba(0x5E, 0xEA, 0xD4, 255)),
    (Category::Misc, Rgba(0xCB, 0xD5, 0xE1, 255)),
];

/// Luminosidad (en %) de las tres variantes por herramienta dentro de su categoría.
const VARIANT_PERCENTS: [u16; 3] = [85, 100, 115];
/// Alfa del fondo de la ficha (20 %) y de su borde (35 %).
const BADGE_FILL_ALPHA: u8 = 51;
const BADGE_BORDER_ALPHA: u8 = 89;

/// Accion que la app debe ejecutar tras un clic del panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolsAction {
    Copy(String),
    Open(String),
}

/// Peticion de ejecucion que el panel entrega a la app.
#[derive(Clone, Debug)]
pub struct ToolRunRequest {
    pub id: &'static str,
    pub title: String,
    pub input: ToolInput,
    /// Numero de ejecucion; la app lo devuelve con el resultado para descartar los viejos.
    pub run_id: u64,
}

/// Ultimo resultado completado de una herramienta, con la clave de la entrada que lo produjo.
struct ToolResult {
    tool_id: &'static str,
    key: Option<u64>,
    output: std::result::Result<ToolOutput, String>,
}

/// Ejecucion en curso en la app.
struct RunningRun {
    tool_id: &'static str,
    run_id: u64,
    key: Option<u64>,
    fraction: Option<f32>,
    message: Option<String>,
}

/// Ultimo recuento de paginas PDF calculado, junto a la ruta y su fecha de
/// modificacion. Evita recargar el motor PDF en cada repintado si el archivo no cambia.
#[derive(Default)]
struct PageCountCache {
    entry: Option<(PathBuf, Option<u64>, Option<usize>)>,
}

impl PageCountCache {
    /// Devuelve el recuento guardado para `path` si la ruta y `mtime` coinciden; si no,
    /// lo calcula con `compute` (tambien cachea el fallo como `None`).
    fn page_count(
        &mut self,
        path: &Path,
        mtime: Option<u64>,
        compute: impl FnOnce(&Path) -> Option<usize>,
    ) -> Option<usize> {
        if let Some((cached_path, cached_mtime, count)) = &self.entry
            && cached_path == path
            && *cached_mtime == mtime
        {
            return *count;
        }
        let count = compute(path);
        self.entry = Some((path.to_path_buf(), mtime, count));
        count
    }
}

/// Estado del panel de Herramientas.
pub struct ToolsPanel {
    descriptors: Vec<ToolDescriptor>,
    categories_present: Vec<Category>,
    owner: Option<HWND>,
    favorites: Vec<String>,
    favorites_dirty: bool,
    recent: Vec<String>,
    recent_path: PathBuf,
    /// Herramienta abierta; `None` muestra el catalogo.
    selected_id: Option<&'static str>,
    filtered: Vec<&'static str>,
    search: TextField,
    search_focused: bool,
    category_filter: Option<Category>,
    form: Option<FormState>,
    /// Ultimo resultado completado de la herramienta abierta.
    result: Option<ToolResult>,
    /// Ejecucion en curso.
    running: Option<RunningRun>,
    /// Siguiente numero de ejecucion.
    run_seq: u64,
    /// Momento en que vence el debounce de una herramienta automatica.
    auto_deadline: Option<Instant>,
    /// Clave de la entrada que se ejecutara al vencer `auto_deadline`.
    pending_key: Option<u64>,
    /// La ejecucion en curso quedo obsoleta por un cambio de campos (se ignora su resultado).
    stale_running: bool,
    phase: f32,
    run_request: Option<ToolRunRequest>,
    /// Peticion de vista previa pendiente (la app abre la ventana externa).
    preview_request: Option<PreviewRequest>,
    /// Recuento de paginas PDF cacheado por ruta y fecha de modificacion.
    page_count_cache: PageCountCache,
    cancel_requested: bool,
    cancel_supported: bool,
    regions: Vec<Region>,
    link_targets: Vec<String>,
    result_scroll: f32,
    result_max_scroll: f32,
    /// Alto visible del área con scroll del resultado (para RePág/AvPág).
    result_page: f32,
    /// Muestra el texto plano aunque la herramienta traiga vista tipada.
    show_raw: bool,
    grid_scroll: f32,
    grid_max_scroll: f32,
    grid_rect: Rect,
    sidebar_rect: Rect,
    form_area: Rect,
    result_area: Rect,
    pointer: (f32, f32),
    pointer_seen: bool,
}

impl ToolsPanel {
    /// Crea el panel; `favorites` viene de la configuracion y los recientes del archivo JSON.
    pub fn new(
        registry: &ToolRegistry,
        favorites: Vec<String>,
        recent_path: PathBuf,
        owner: Option<HWND>,
    ) -> Self {
        let descriptors = registry.descriptors();
        let categories_present: Vec<Category> = Category::ALL
            .iter()
            .copied()
            .filter(|category| {
                descriptors
                    .iter()
                    .any(|descriptor| descriptor.categories.contains(category))
            })
            .collect();
        let recent = load_recent(&recent_path);
        let mut panel = Self {
            descriptors,
            categories_present,
            owner,
            favorites,
            favorites_dirty: false,
            recent,
            recent_path,
            selected_id: None,
            filtered: Vec::new(),
            search: TextField::new(true),
            search_focused: false,
            category_filter: None,
            form: None,
            result: None,
            running: None,
            run_seq: 0,
            auto_deadline: None,
            pending_key: None,
            stale_running: false,
            phase: 0.0,
            run_request: None,
            preview_request: None,
            page_count_cache: PageCountCache::default(),
            cancel_requested: false,
            cancel_supported: false,
            regions: Vec::new(),
            link_targets: Vec::new(),
            result_scroll: 0.0,
            result_max_scroll: 0.0,
            result_page: 0.0,
            show_raw: false,
            grid_scroll: 0.0,
            grid_max_scroll: 0.0,
            grid_rect: Rect::default(),
            sidebar_rect: Rect::default(),
            form_area: Rect::default(),
            result_area: Rect::default(),
            pointer: (0.0, 0.0),
            pointer_seen: false,
        };
        panel.refresh_filtered();
        panel
    }

    /// Abre una herramienta por id (por ejemplo desde Buscar); limpia filtros si hace falta.
    pub fn select_tool(&mut self, id: &str) -> bool {
        let Some(descriptor) = self
            .descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .copied()
        else {
            return false;
        };
        if !self.filtered.contains(&descriptor.id) {
            self.search.edit.set_text("");
            self.category_filter = None;
            self.refresh_filtered();
        }
        self.open_tool(descriptor.id);
        true
    }

    /// Rellena la herramienta abierta con los archivos soltados sobre la isla (arrastrar y
    /// soltar). Si la herramienta tiene campos de ruta (`File`/`Folder`/`SaveFile` toman
    /// `paths[0]` y `Files` suma todas las rutas soltadas a las que ya tuviera el campo,
    /// sin duplicar y con `\n` entre ellas), se rellena el primero de ellos. Si no los
    /// tiene, el primer archivo soltado se lee como texto y se carga en el campo de
    /// contenido que elige [`content_field`] (el primer `Multiline` o, si no hay, el primer
    /// `Text` que no sea una clave auxiliar); asi los formateadores, conversores y
    /// utilidades de texto aceptan un archivo igual que si se pegara su contenido. El
    /// archivo debe ser de texto y de hasta 4 MiB ([`read_dropped_text`]); no se ejecuta la
    /// herramienta, solo se rellena el campo y el llamador repinta.
    ///
    /// Devuelve `false` sin tocar nada si no llegan rutas, no hay herramienta abierta, no
    /// hay campo de archivo ni de contenido, o el archivo no se puede leer, es binario o
    /// supera el limite. Si la herramienta es automatica, el cambio programa su ejecucion;
    /// si es manual, el resultado anterior queda marcado como desactualizado.
    pub fn accept_dropped_paths(&mut self, paths: &[String]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        if let Some(field) = descriptor
            .fields
            .iter()
            .find(|field| is_path_field(field.kind))
        {
            let value = match field.kind {
                FieldKind::Files(_) => {
                    // Acumula: lo soltado se suma a lo que ya tuviera el campo, sin duplicar
                    // (mismo archivo con otro uso de mayusculas o barra) y en orden.
                    let existing = self
                        .form
                        .as_ref()
                        .and_then(|form| form.value(field.key))
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let mut keys: Vec<String> = existing
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .map(str::to_string)
                        .collect();
                    let before = keys.len();
                    for path in paths {
                        let path = path.trim();
                        if path.is_empty() || keys.iter().any(|key| same_path(key, path)) {
                            continue;
                        }
                        keys.push(path.to_string());
                    }
                    // Sin archivos nuevos no se toca el formulario ni se marca desactualizado.
                    if !existing.is_empty() && keys.len() == before {
                        return false;
                    }
                    keys.join("\n")
                }
                _ => paths
                    .first()
                    .map(|path| path.trim().to_string())
                    .unwrap_or_default(),
            };
            if value.is_empty() {
                return false;
            }
            let Some(form) = &mut self.form else {
                return false;
            };
            form.set_value(field.key, value);
            self.on_form_changed();
            return true;
        }

        // Sin campos de ruta: el primer archivo soltado se carga como texto en el campo
        // de contenido de la herramienta.
        let Some(field) = content_field(&descriptor) else {
            return false;
        };
        let Some(path) = paths
            .iter()
            .map(|path| path.trim())
            .find(|path| !path.is_empty())
        else {
            return false;
        };
        let Some(content) = read_dropped_text(path, MAX_DROPPED_TEXT_BYTES) else {
            return false;
        };
        let Some(form) = &mut self.form else {
            return false;
        };
        form.set_value(field.key, content);
        self.on_form_changed();
        true
    }

    /// Devuelve la peticion de ejecucion pendiente y la consume.
    pub fn take_run_request(&mut self) -> Option<ToolRunRequest> {
        self.run_request.take()
    }

    /// Devuelve la peticion de vista previa pendiente y la consume (la app abre la ventana).
    pub fn take_preview_request(&mut self) -> Option<PreviewRequest> {
        self.preview_request.take()
    }

    /// Vuelca en el formulario los valores devueltos por la ventana de vista previa.
    /// Devuelve `true` si cambio algun campo.
    pub fn apply_preview_values(&mut self, values: PreviewValues) -> bool {
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let Some(form) = self.form.as_mut() else {
            return false;
        };
        let mut updates: Vec<(&'static str, String)> = Vec::new();
        match values {
            PreviewValues::None => {}
            PreviewValues::ImageCrop {
                x,
                y,
                width,
                height,
            } => {
                if descriptor.id == "image.crop" {
                    for (key, value) in [("x", x), ("y", y), ("width", width), ("height", height)] {
                        updates.push((key, value.to_string()));
                    }
                }
            }
            PreviewValues::TimeRange { start_ms, end_ms } => {
                if matches!(descriptor.id, "video.trim" | "video.to_gif" | "audio.trim") {
                    updates.push(("start", format_preview_time(start_ms)));
                    updates.push(("end", format_preview_time(end_ms)));
                }
            }
            PreviewValues::PdfPages { pages } => match descriptor.id {
                "pdf.extract_pages" => updates.push(("pages", format_pages(&pages))),
                "pdf.reorder_pages" => updates.push(("order", format_order(&pages))),
                "pdf.remove_pages" => {
                    if let Some(total) = form
                        .value("file")
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .and_then(|path| dux_preview::pdf_page_count(Path::new(path)).ok())
                    {
                        let removed: Vec<usize> =
                            (0..total).filter(|index| !pages.contains(index)).collect();
                        updates.push(("pages", format_pages(&removed)));
                    }
                }
                _ => {}
            },
            PreviewValues::PdfMergeFiles { files } => {
                if descriptor.id == "pdf.merge" && !files.is_empty() {
                    updates.push(("files", files.join("\n")));
                }
            }
        }
        let mut changed = false;
        for (key, value) in updates {
            if form.value(key) != Some(value.as_str()) {
                form.set_value(key, value);
                changed = true;
            }
        }
        if changed {
            self.on_form_changed();
        }
        changed
    }

    /// Favoritos modificados desde el ultimo aviso (para guardarlos en config.toml).
    pub fn take_favorites_change(&mut self) -> Option<Vec<String>> {
        if self.favorites_dirty {
            self.favorites_dirty = false;
            Some(self.favorites.clone())
        } else {
            None
        }
    }

    /// Habilita el boton "Cancelar" durante la ejecucion (gancho para la app: debe
    /// consumir [`Self::take_cancel_request`] y cancelar la tarea en su gestor).
    #[allow(dead_code)]
    pub fn set_cancel_supported(&mut self, supported: bool) {
        self.cancel_supported = supported;
    }

    /// Verdadero una sola vez tras pulsar "Cancelar" en una ejecucion activa.
    #[allow(dead_code)]
    pub fn take_cancel_request(&mut self) -> bool {
        std::mem::take(&mut self.cancel_requested)
    }

    pub fn set_progress(&mut self, fraction: Option<f32>, message: Option<String>) {
        if let Some(running) = &mut self.running {
            running.fraction = fraction.map(|value| value.clamp(0.0, 1.0));
            if message.is_some() {
                running.message = message;
            }
        }
    }

    /// Cierra la ejecucion en curso solo si corresponde al `run_id` de la peticion viva.
    /// Los resultados de ejecuciones antiguas o canceladas se ignoran y devuelve `false`.
    pub fn set_result_for(
        &mut self,
        run_id: u64,
        result: std::result::Result<ToolOutput, String>,
    ) -> bool {
        let Some(running) = self.running.as_ref() else {
            return false;
        };
        if running.run_id != run_id {
            return false;
        }
        let Some(running) = self.running.take() else {
            return false;
        };
        if self.selected_id != Some(running.tool_id) {
            return false;
        }
        // Un cambio de campos ya reemplazo esta entrada por otra pendiente: no pisar.
        if self.stale_running
            || self
                .pending_key
                .is_some_and(|pending| Some(pending) != running.key)
        {
            return false;
        }
        self.result = Some(ToolResult {
            tool_id: running.tool_id,
            key: running.key,
            output: result,
        });
        self.reset_result_scroll();
        self.show_raw = false;
        true
    }

    /// Atajo de pruebas y vistas previas: completa la ejecucion en curso o, si no hay
    /// ninguna, deja el resultado en la herramienta abierta. La app usa `set_result_for`.
    #[allow(dead_code)]
    pub fn set_result(&mut self, result: std::result::Result<ToolOutput, String>) -> bool {
        if let Some(run_id) = self.running.as_ref().map(|running| running.run_id) {
            return self.set_result_for(run_id, result);
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let key = self.current_key(&descriptor);
        self.result = Some(ToolResult {
            tool_id: descriptor.id,
            key,
            output: result,
        });
        self.reset_result_scroll();
        self.show_raw = false;
        true
    }

    /// Verdadero si hay un campo del formulario o la busqueda con foco de texto.
    pub fn is_typing(&self) -> bool {
        if self.search_focused && self.selected_id.is_none() {
            return true;
        }
        self.form
            .as_ref()
            .is_some_and(|form| form.focused().is_some())
    }

    /// Enciende o apaga el cursor de la busqueda y del formulario (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.search.blink_on = on;
        if let Some(form) = &mut self.form {
            form.set_blink(on);
        }
    }

    pub fn wants_ticks(&self) -> bool {
        self.running.is_some() || self.auto_deadline.is_some()
    }

    pub fn tick(&mut self) {
        if self.running.is_some() {
            self.phase = (self.phase + 0.12) % 1.0;
        }
        if let Some(deadline) = self.auto_deadline
            && Instant::now() >= deadline
        {
            self.auto_deadline = None;
            let Some(descriptor) = self.selected_descriptor() else {
                return;
            };
            if descriptor.run_mode == RunMode::Manual {
                self.pending_key = None;
                return;
            }
            if self.stale_running {
                // La ejecucion anterior ya no vale: se descarta su resultado.
                self.running = None;
                self.stale_running = false;
            }
            if !self.launch_run(true) {
                self.pending_key = None;
            }
        }
    }

    /// Registra la posicion del puntero y devuelve `true` si cambio la region bajo
    /// el puntero (para que la app repinte el hover). Usa las regiones del ultimo dibujo.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let before = self.hover_region();
        self.pointer = (x, y);
        self.pointer_seen = true;
        self.hover_region() != before
    }

    /// Region mas superficial bajo el puntero segun el ultimo dibujo.
    fn hover_region(&self) -> Option<Region> {
        if !self.pointer_seen {
            return None;
        }
        self.regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(self.pointer.0, self.pointer.1))
            .copied()
    }

    fn descriptor(&self, id: &str) -> Option<ToolDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .copied()
    }

    fn selected_descriptor(&self) -> Option<ToolDescriptor> {
        self.selected_id.and_then(|id| self.descriptor(id))
    }

    fn is_result_view(&self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.result
            .as_ref()
            .is_some_and(|result| result.tool_id == id)
    }

    fn is_running_view(&self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.running
            .as_ref()
            .is_some_and(|running| running.tool_id == id)
    }

    fn result_text(&self) -> Option<String> {
        match &self.result {
            Some(ToolResult {
                output: Ok(output), ..
            }) => output.text.clone().filter(|text| !text.is_empty()),
            _ => None,
        }
    }

    /// Vuelve al inicio del resultado y olvida su alto desplazable.
    fn reset_result_scroll(&mut self) {
        self.result_scroll = 0.0;
        self.result_max_scroll = 0.0;
        self.result_page = 0.0;
    }

    /// Vista tipada que se está pintando ahora (None si no hay o se muestra texto plano).
    fn active_view(&self) -> Option<&ResultView> {
        match &self.result {
            Some(ToolResult {
                output: Ok(output), ..
            }) if !self.show_raw => output.view.as_ref(),
            _ => None,
        }
    }

    /// Paso de línea del resultado: mono en Código/Diff, 24 DIP en vistas y 19 en texto.
    fn result_line_step(&self) -> f32 {
        match self.active_view() {
            Some(ResultView::Code(_) | ResultView::Diff(_)) => kit::CODE_LINE_H,
            Some(_) => 24.0,
            None => LINE_H,
        }
    }

    fn result_is_line_view(&self) -> bool {
        matches!(
            self.active_view(),
            Some(ResultView::Code(_) | ResultView::Diff(_))
        )
    }

    /// Paso de RePág/AvPág: alto visible menos una línea (cuantizado en vistas por líneas).
    fn result_page_step(&self) -> f32 {
        let line = self.result_line_step();
        let page = (self.result_page - line).max(line);
        if self.result_is_line_view() {
            ((page / line).floor().max(1.0)) * line
        } else {
            page
        }
    }

    /// Desplaza el resultado `delta` px (negativo sube) con `clamp_scroll` y dice si cambió.
    fn scroll_result_by(&mut self, delta: f32) -> bool {
        let page = self.result_page;
        let next = if page > 0.0 {
            kit::clamp_scroll(
                self.result_scroll + delta,
                self.result_max_scroll + page,
                page,
            )
        } else {
            (self.result_scroll + delta).clamp(0.0, self.result_max_scroll.max(0.0))
        };
        let changed = (next - self.result_scroll).abs() > f32::EPSILON;
        self.result_scroll = next;
        changed
    }

    /// Lleva el resultado a una posición concreta (Inicio/Fin) y dice si cambió.
    fn scroll_result_to(&mut self, target: f32) -> bool {
        let next = target.clamp(0.0, self.result_max_scroll.max(0.0));
        let changed = (next - self.result_scroll).abs() > f32::EPSILON;
        self.result_scroll = next;
        changed
    }

    fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|item| item == id)
    }

    fn is_hovered(&self, rect: Rect) -> bool {
        self.pointer_seen && rect.contains(self.pointer.0, self.pointer.1)
    }

    fn refresh_filtered(&mut self) {
        let query = self.search.edit.text().trim().to_lowercase();
        self.filtered = filter_catalog(
            &self.descriptors,
            &self.favorites,
            &self.recent,
            &query,
            self.category_filter,
            &|key| i18n::t(key),
        );
        if self.grid_rect.w > 0.0 {
            let cols = grid_columns(
                (self.grid_rect.w - SCROLLBAR_W).max(0.0),
                CARD_MIN_W,
                CARD_GAP,
            );
            let (_, max_scroll) = grid_metrics(
                self.filtered.len(),
                cols,
                CARD_H,
                CARD_GAP,
                self.grid_rect.h,
            );
            self.grid_max_scroll = max_scroll;
            self.grid_scroll = self.grid_scroll.clamp(0.0, max_scroll);
        }
    }

    /// Clave de la entrada actual del formulario (None si no hay herramienta o formulario).
    fn current_key(&self, descriptor: &ToolDescriptor) -> Option<u64> {
        let form = self.form.as_ref()?;
        let input = form.to_input(descriptor);
        Some(input_key(descriptor, &input))
    }

    /// Reacciona a cualquier cambio de valores del formulario: en `Manual` deja el
    /// resultado como desactualizado; en `Live`/`Instant` programa (o cancela) la
    /// ejecucion automatica con su debounce.
    fn on_form_changed(&mut self) {
        let Some(descriptor) = self.selected_descriptor() else {
            return;
        };
        let Some(form) = &self.form else {
            return;
        };
        if descriptor.run_mode == RunMode::Manual {
            self.auto_deadline = None;
            self.pending_key = None;
            return;
        }
        if !auto_form_valid(&descriptor, form) {
            // Entrada vacia o invalida: no se ejecuta y se descarta lo anterior.
            self.auto_deadline = None;
            self.pending_key = None;
            if self.running.is_some() {
                self.cancel_requested = true;
                self.running = None;
            }
            self.stale_running = false;
            self.result = None;
            self.reset_result_scroll();
            self.show_raw = false;
            return;
        }
        let Some(key) = self.current_key(&descriptor) else {
            return;
        };
        let running_same =
            self.running.as_ref().is_some_and(|running| {
                running.tool_id == descriptor.id && running.key == Some(key)
            }) && !self.stale_running;
        let done_same = self
            .result
            .as_ref()
            .is_some_and(|result| result.tool_id == descriptor.id && result.key == Some(key));
        if running_same {
            self.auto_deadline = None;
            self.pending_key = None;
            return;
        }
        if done_same && self.running.is_none() {
            self.auto_deadline = None;
            self.pending_key = None;
            return;
        }
        let debounce = if descriptor.run_mode == RunMode::Live {
            LIVE_DEBOUNCE
        } else {
            INSTANT_DEBOUNCE
        };
        self.auto_deadline = Some(Instant::now() + debounce);
        self.pending_key = Some(key);
        if self.is_running_view() && !self.stale_running {
            // Cancela la ejecucion anterior; su resultado se ignorara al llegar.
            self.cancel_requested = true;
            self.stale_running = true;
        }
    }

    fn open_tool(&mut self, id: &'static str) {
        let Some(descriptor) = self.descriptor(id) else {
            return;
        };
        if self.running.is_some() {
            self.cancel_requested = true;
        }
        self.running = None;
        self.result = None;
        self.auto_deadline = None;
        self.pending_key = None;
        self.stale_running = false;
        self.selected_id = Some(id);
        self.form = Some(FormState::new(&descriptor));
        self.search_focused = false;
        self.reset_result_scroll();
        self.show_raw = false;
        // Las herramientas Live con valores por defecto validos arrancan solas.
        self.on_form_changed();
    }

    /// Cierra la herramienta y vuelve al catalogo conservando busqueda y categoria.
    fn back_to_catalog(&mut self) {
        if self.running.is_some() {
            self.cancel_requested = true;
        }
        self.running = None;
        self.result = None;
        self.auto_deadline = None;
        self.pending_key = None;
        self.stale_running = false;
        self.selected_id = None;
        self.form = None;
        self.search_focused = false;
        self.reset_result_scroll();
        self.show_raw = false;
    }

    fn toggle_favorite(&mut self, id: &'static str) {
        if let Some(position) = self.favorites.iter().position(|item| item == id) {
            self.favorites.remove(position);
        } else {
            self.favorites.insert(0, id.to_string());
        }
        self.favorites_dirty = true;
        self.refresh_filtered();
    }

    fn record_recent(&mut self, id: &'static str) {
        self.recent.retain(|item| item != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(RECENT_LIMIT);
        if let Err(error) = storage::save(&self.recent_path, &self.recent) {
            logging::warn(&format!(
                "tools: no se pudieron guardar los recientes: {error}"
            ));
        }
    }

    /// Ejecuta ahora la herramienta abierta si su formulario es valido. En `Manual` es la
    /// accion de «Ejecutar»; en `Live`/`Instant` fuerza la ejecucion sin esperar al debounce
    /// (Enter, «=» del teclado o pruebas).
    fn execute_selected(&mut self) {
        let Some(descriptor) = self.selected_descriptor() else {
            return;
        };
        self.launch_run(descriptor.run_mode.is_auto());
    }

    /// Lanza (o no) una ejecucion segun el modo; devuelve si se encolo una peticion.
    fn launch_run(&mut self, auto: bool) -> bool {
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let input = {
            let Some(form) = &self.form else {
                return false;
            };
            let valid = if auto {
                auto_form_valid(&descriptor, form)
            } else {
                manual_form_valid(&descriptor, form)
            };
            if !valid {
                return false;
            }
            form.to_input(&descriptor)
        };
        let key = input_key(&descriptor, &input);
        if auto {
            if self
                .running
                .as_ref()
                .is_some_and(|running| running.tool_id == descriptor.id && running.key == Some(key))
                && !self.stale_running
            {
                self.auto_deadline = None;
                self.pending_key = None;
                return false;
            }
            if self
                .result
                .as_ref()
                .is_some_and(|result| result.tool_id == descriptor.id && result.key == Some(key))
                && self.running.is_none()
                && !self.stale_running
            {
                self.auto_deadline = None;
                self.pending_key = None;
                return false;
            }
        } else if self.is_running_view() {
            return false;
        }
        let title = i18n::t(descriptor.name_key);
        self.run_seq += 1;
        let run_id = self.run_seq;
        self.run_request = Some(ToolRunRequest {
            id: descriptor.id,
            title,
            input,
            run_id,
        });
        self.running = Some(RunningRun {
            tool_id: descriptor.id,
            run_id,
            key: Some(key),
            fraction: None,
            message: None,
        });
        self.auto_deadline = None;
        self.pending_key = None;
        self.stale_running = false;
        self.cancel_requested = false;
        self.phase = 0.0;
        self.record_recent(descriptor.id);
        // Los recientes cambian el orden del catalogo; la herramienta abierta no se toca.
        self.refresh_filtered();
        self.search_focused = false;
        true
    }

    fn register(&mut self, id: &'static str, rect: Rect, extra: u64) {
        self.regions.push(Region { id, rect, extra });
    }

    fn draw_footer_button(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        id: &'static str,
        rect: Rect,
        label: &str,
        primary: bool,
    ) -> Result<()> {
        draw_pill(painter, theme, rect, label, primary, self.is_hovered(rect))?;
        self.register(id, rect, 0);
        Ok(())
    }

    /// Dibuja el panel embebido en la isla: catalogo o herramienta abierta.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        let (width, height) = (size.0.max(0.0), size.1.max(0.0));
        self.regions.clear();
        self.link_targets.clear();
        self.grid_rect = Rect::default();
        self.sidebar_rect = Rect::default();
        self.form_area = Rect::default();
        self.result_area = Rect::default();
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        if self.selected_id.is_some() {
            self.draw_tool(painter, theme, width, height)
        } else {
            self.draw_catalog(painter, theme, width, height)
        }
    }

    /// Catalogo: cabecera con contador y busqueda, categorias a la izquierda y
    /// cuadricula de tarjetas con favoritos y recientes primero.
    fn draw_catalog(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Result<()> {
        let field_theme = glass_field_theme(theme);
        let bare = bare_field_theme(&field_theme);

        let badge = Rect::new(PAD, HEADER_Y + 3.0, 28.0, 28.0);
        widgets::icon_badge(painter, badge, ICON_TOOLS, theme.accent, 14.0)?;

        let search_w = SEARCH_W.min((width * 0.42).clamp(170.0, SEARCH_W));
        let search = Rect::new(
            (width - PAD - search_w).max(0.0),
            HEADER_Y,
            search_w,
            HEADER_H,
        );
        let title_x = PAD + 38.0;
        let title_right = (search.x - 12.0).max(title_x);

        // Titulo y contador (filtradas/total) en una ficha tenue.
        let count_text = if self.filtered.len() == self.descriptors.len() {
            self.descriptors.len().to_string()
        } else {
            format!("{}/{}", self.filtered.len(), self.descriptors.len())
        };
        let count_w = (painter.measure_text(&count_text, 10.5, 600) + 14.0).max(26.0);
        let title_full = i18n::t("tools.panel.title");
        let title_avail = (title_right - title_x).max(0.0);
        let full_w = painter.measure_text(&title_full, 16.0, 700);
        let (title_text, title_w) = if full_w + 8.0 + count_w <= title_avail {
            (title_full, full_w)
        } else {
            let fitted = fit_text(
                painter,
                &title_full,
                16.0,
                700,
                (title_avail - count_w - 8.0).max(0.0),
            );
            let fitted_w = painter.measure_text(&fitted, 16.0, 700);
            (fitted, fitted_w)
        };
        painter.text(
            &title_text,
            Rect::new(title_x, HEADER_Y, title_avail, HEADER_H),
            TextStyle::new(16.0, 700, theme.text, Align::Left),
        )?;
        let chip_x = title_x + title_w + 8.0;
        if chip_x + count_w <= title_right + 0.5 {
            let chip = Rect::new(chip_x, HEADER_Y + 8.0, count_w, 18.0);
            painter.rounded_rect(chip, 9.0, theme.glass)?;
            painter.round_rect_stroke(chip, 9.0, 1.0, theme.border)?;
            painter.text(
                &count_text,
                chip,
                TextStyle::new(10.5, 600, theme.muted, Align::Center),
            )?;
        }

        // Caja de busqueda prominente con lupa y boton de limpiar.
        if search.w > 80.0 {
            painter.rounded_rect(search, 10.0, field_theme.card)?;
            if self.search_focused {
                painter.round_rect_stroke(search, 10.0, 1.5, theme.accent)?;
            } else {
                painter.round_rect_stroke(search, 10.0, 1.0, theme.border)?;
            }
            painter.icon(
                ICON_SEARCH,
                Rect::new(search.x + 10.0, search.y, 14.0, search.h),
                13.0,
                if self.search_focused {
                    theme.text
                } else {
                    theme.muted
                },
                Align::Left,
            )?;
            let has_clear = !self.search.edit.is_empty();
            let right_inset = if has_clear { 28.0 } else { 10.0 };
            let field_rect = Rect::new(
                search.x + 30.0,
                search.y + 2.0,
                (search.w - 30.0 - right_inset).max(0.0),
                (search.h - 4.0).max(0.0),
            );
            let placeholder = i18n::t("tools.panel.search_placeholder");
            self.search.draw(
                painter,
                &bare,
                SEARCH_ID,
                field_rect,
                self.search_focused,
                Some(&placeholder),
            )?;
            self.register(SEARCH_ID, search, 0);
            if has_clear {
                let clear = Rect::new(
                    search.x + search.w - 27.0,
                    search.y + (search.h - 22.0) / 2.0,
                    22.0,
                    22.0,
                );
                let hover = self.is_hovered(clear);
                if hover {
                    painter.rounded_rect(clear, 11.0, theme.glass_hover)?;
                }
                painter.icon(
                    ICON_CLOSE,
                    clear,
                    9.5,
                    if hover { theme.text } else { theme.muted },
                    Align::Center,
                )?;
                self.register(SEARCH_CLEAR_ID, clear, 0);
            }
        }

        let content_h = (height - CONTENT_TOP - PAD).max(0.0);
        if content_h <= 20.0 {
            return Ok(());
        }

        // Categorias como filtros laterales con icono, nombre y conteo.
        let sidebar_w = SIDEBAR_W.min((width - PAD * 2.0 - 160.0).max(0.0));
        let sidebar = Rect::new(PAD, CONTENT_TOP, sidebar_w, content_h);
        self.sidebar_rect = sidebar;
        if sidebar.w > 60.0 {
            let mut items: Vec<(Option<Category>, String, usize)> =
                Vec::with_capacity(self.categories_present.len() + 1);
            items.push((None, i18n::t("tools.panel.all"), self.descriptors.len()));
            for category in &self.categories_present {
                let count = self
                    .descriptors
                    .iter()
                    .filter(|descriptor| descriptor.categories.contains(category))
                    .count();
                items.push((Some(*category), i18n::t(category.key()), count));
            }
            for (index, (category, label, count)) in items.iter().enumerate() {
                let y = sidebar.y + index as f32 * SIDEBAR_ITEM_H;
                if y + SIDEBAR_ITEM_H > sidebar.y + sidebar.h + 0.5 {
                    break;
                }
                let rect = Rect::new(sidebar.x, y, sidebar.w, SIDEBAR_ITEM_H);
                let active = *category == self.category_filter;
                let hover = self.is_hovered(rect);
                let accent =
                    category.map_or(theme.accent, |item| category_accent(item, theme.is_light));
                if active {
                    let fill = if category.is_some() {
                        accent.with_alpha(40)
                    } else {
                        theme.accent_soft
                    };
                    painter.rounded_rect(rect, 8.0, fill)?;
                } else if hover {
                    painter.rounded_rect(rect, 8.0, theme.glass)?;
                }
                let weight = if active { 600 } else { 500 };
                painter.icon(
                    category.map_or(ICON_ALL, category_icon),
                    Rect::new(rect.x + 8.0, rect.y, 14.0, rect.h),
                    12.5,
                    if active || hover {
                        accent
                    } else {
                        accent.with_alpha(150)
                    },
                    Align::Left,
                )?;
                let label_w = (rect.w - 54.0).max(0.0);
                let fitted = fit_text(painter, label, 11.5, weight, label_w);
                let color = if active || hover {
                    theme.text
                } else {
                    theme.muted
                };
                painter.text(
                    &fitted,
                    Rect::new(rect.x + 28.0, rect.y, label_w, rect.h),
                    TextStyle::new(11.5, weight, color, Align::Left),
                )?;
                painter.text(
                    &count.to_string(),
                    Rect::new(rect.x + rect.w - 26.0, rect.y, 18.0, rect.h),
                    TextStyle::new(10.0, 500, theme.muted_faint, Align::Right),
                )?;
                self.register(CHIP_ID, rect, index as u64);
            }
        }

        // Cuadricula de tarjetas.
        let grid_x = sidebar.x + sidebar.w + SIDEBAR_GAP;
        let grid = Rect::new(
            grid_x,
            CONTENT_TOP,
            (width - grid_x - PAD).max(0.0),
            content_h,
        );
        self.grid_rect = grid;
        if grid.w <= 40.0 {
            return Ok(());
        }
        let cards_w = (grid.w - SCROLLBAR_W).max(0.0);
        let cols = grid_columns(cards_w, CARD_MIN_W, CARD_GAP);
        let card_w = ((cards_w - CARD_GAP * (cols as f32 - 1.0)) / cols as f32).max(0.0);
        let (rows, max_scroll) = grid_metrics(self.filtered.len(), cols, CARD_H, CARD_GAP, grid.h);
        self.grid_max_scroll = max_scroll;
        self.grid_scroll = self.grid_scroll.clamp(0.0, max_scroll);

        if self.filtered.is_empty() {
            return self.draw_empty_catalog(painter, theme, grid);
        }

        painter.push_clip(grid);
        let step = CARD_H + CARD_GAP;
        let first_row = (self.grid_scroll / step).floor() as usize;
        let last_row = (((self.grid_scroll + grid.h) / step).ceil() as usize).min(rows);
        for row in first_row..last_row {
            let y = grid.y + row as f32 * step - self.grid_scroll;
            if y + CARD_H < grid.y - 0.5 || y > grid.y + grid.h + 0.5 {
                continue;
            }
            for col in 0..cols {
                let Some(id) = self.filtered.get(row * cols + col).copied() else {
                    break;
                };
                let x = grid.x + col as f32 * (card_w + CARD_GAP);
                let card = Rect::new(x, y, card_w, CARD_H);
                self.draw_card(painter, theme, card, row * cols + col, id)?;
            }
        }
        painter.pop_clip();

        if max_scroll > 0.0 {
            let content_h = rows as f32 * CARD_H + rows.saturating_sub(1) as f32 * CARD_GAP;
            let track = Rect::new(grid.x + grid.w - 4.0, grid.y, 4.0, grid.h);
            painter.rounded_rect(track, 2.0, theme.glass)?;
            let thumb_h = (grid.h * grid.h / content_h).clamp(24.0_f32.min(grid.h), grid.h);
            let thumb_y = grid.y + (grid.h - thumb_h) * (self.grid_scroll / max_scroll);
            painter.rounded_rect(
                Rect::new(track.x, thumb_y, 4.0, thumb_h),
                2.0,
                theme.muted.with_alpha(110),
            )?;
        }
        Ok(())
    }

    fn draw_empty_catalog(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        grid: Rect,
    ) -> Result<()> {
        let cx = grid.x + grid.w / 2.0;
        let cy = grid.y + grid.h / 2.0;
        let badge = Rect::new(cx - 22.0, (cy - 64.0).max(grid.y + 2.0), 44.0, 44.0);
        widgets::icon_badge(painter, badge, ICON_SEARCH, theme.muted, 18.0)?;
        let title = i18n::t("tools.panel.empty");
        painter.text(
            &title,
            Rect::new(grid.x, cy - 10.0, grid.w, 20.0),
            TextStyle::new(13.0, 600, theme.text, Align::Center),
        )?;
        let hint = fit_text(
            painter,
            &i18n::t("tools.panel.empty_hint"),
            11.0,
            400,
            (grid.w - 24.0).max(0.0),
        );
        painter.text(
            &hint,
            Rect::new(grid.x, cy + 12.0, grid.w, 16.0),
            TextStyle::new(11.0, 400, theme.muted, Align::Center),
        )?;
        let label = i18n::t("tools.panel.clear_filters");
        let w = (painter.measure_text(&label, 12.0, 600) + 32.0).max(104.0);
        let rect = Rect::new(cx - w / 2.0, cy + 38.0, w, 30.0);
        draw_pill(painter, theme, rect, &label, false, self.is_hovered(rect))?;
        self.register(FILTERS_CLEAR_ID, rect, 0);
        Ok(())
    }

    fn draw_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        card: Rect,
        index: usize,
        id: &'static str,
    ) -> Result<()> {
        let Some(descriptor) = self.descriptor(id) else {
            return Ok(());
        };
        let accent = descriptor_accent(&descriptor, theme.is_light);
        let hover = self.is_hovered(card);
        painter.rounded_rect(
            card,
            12.0,
            if hover {
                theme.glass_hover
            } else {
                theme.glass
            },
        )?;
        painter.round_rect_stroke(
            card,
            12.0,
            1.0,
            if hover {
                accent.with_alpha(110)
            } else {
                theme.border
            },
        )?;
        let badge = Rect::new(card.x + 10.0, card.y + (CARD_H - 30.0) / 2.0, 30.0, 30.0);
        draw_badge(painter, badge, descriptor_icon(&descriptor), accent, 14.0)?;
        let text_x = card.x + 48.0;
        let name_w = (card.w - 48.0 - 32.0).max(0.0);
        let name = fit_text(painter, &i18n::t(descriptor.name_key), 12.5, 600, name_w);
        painter.text(
            &name,
            Rect::new(text_x, card.y + 9.0, name_w, 18.0),
            TextStyle::new(12.5, 600, theme.text, Align::Left),
        )?;
        // Descripcion en hasta dos lineas; si no cabe, termina en puntos suspensivos.
        let desc_w = (card.w - 48.0 - 10.0).max(0.0);
        if desc_w > 12.0 {
            let description = i18n::t(descriptor.description_key);
            let (mut lines, truncated) = wrap_lines(&description, desc_w, 2, &|candidate| {
                painter.measure_text(candidate, 10.5, 400)
            });
            if truncated && let Some(last) = lines.last_mut() {
                *last = fit_text(painter, &format!("{last}…"), 10.5, 400, desc_w);
            }
            for (index, line) in lines.iter().enumerate() {
                painter.text(
                    line,
                    Rect::new(text_x, card.y + 29.0 + index as f32 * 14.0, desc_w, 14.0),
                    TextStyle::new(10.5, 400, theme.muted, Align::Left),
                )?;
            }
        }
        // Estrella de favorito en la esquina; se registra despues de la tarjeta para ganar el clic.
        let star = Rect::new(card.x + card.w - 30.0, card.y + 7.0, 24.0, 24.0);
        let favorite = self.is_favorite(id);
        let star_hover = self.is_hovered(star);
        if star_hover {
            painter.rounded_rect(star, 7.0, theme.glass_hover)?;
        }
        painter.icon(
            if favorite {
                ICON_STAR_FILLED
            } else {
                ICON_STAR
            },
            star,
            12.5,
            if favorite {
                accent
            } else if star_hover {
                theme.text
            } else {
                theme.muted_faint
            },
            Align::Center,
        )?;
        self.register(ITEM_ID, card, index as u64);
        self.register(FAV_ID, star, index as u64);
        Ok(())
    }

    /// Dibuja el teclado en pantalla dentro de `clip` y registra cada tecla como
    /// `tools.keypad` con `extra` = indice lineal de la tecla.
    fn draw_keypad(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        clip: Rect,
        layout: KeypadLayout,
        spec: &'static KeypadSpec,
    ) -> Result<()> {
        let keypad = layout.keypad;
        if keypad.w <= 0.0
            || keypad.h <= 0.0
            || layout.key_w <= 0.0
            || layout.key_h <= 0.0
            || clip.w <= 0.0
            || clip.h <= 0.0
        {
            return Ok(());
        }
        painter.push_clip(clip);
        if layout.beside {
            let sep_x = keypad.x - KEYPAD_GAP / 2.0;
            painter.rounded_rect(
                Rect::new(sep_x - 0.5, clip.y + 4.0, 1.0, (clip.h - 8.0).max(0.0)),
                0.5,
                theme.line,
            )?;
        }
        let mut index = 0usize;
        let mut y = keypad.y;
        for row in spec.rows {
            let row_w =
                row.len() as f32 * layout.key_w + row.len().saturating_sub(1) as f32 * layout.gap;
            let mut x = keypad.x + ((keypad.w - row_w) / 2.0).max(0.0);
            for key in *row {
                let rect = Rect::new(x, y, layout.key_w, layout.key_h);
                if rect.y >= clip.y - 0.5
                    && rect.y + rect.h <= clip.y + clip.h + 0.5
                    && rect.x >= clip.x - 0.5
                    && rect.x + rect.w <= clip.x + clip.w + 0.5
                {
                    self.draw_keypad_key(painter, theme, rect, *key)?;
                    self.register(KEYPAD_ID, rect, index as u64);
                }
                index += 1;
                x += layout.key_w + layout.gap;
            }
            y += layout.key_h + layout.gap;
        }
        painter.pop_clip();
        Ok(())
    }

    /// Pinta una tecla: vidrio con borde, hover con `glass_hover` y realce suave en `=`.
    fn draw_keypad_key(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        key: KeypadKey,
    ) -> Result<()> {
        let hovered = self.is_hovered(rect);
        let execute = matches!(key.action, KeypadAction::Execute);
        let fill = if hovered {
            theme.glass_hover
        } else if execute {
            theme.accent_soft
        } else {
            theme.glass_strong
        };
        painter.rounded_rect(rect, KEYPAD_RADIUS, fill)?;
        let border = if hovered {
            theme.text.with_alpha(70)
        } else if execute {
            theme.accent.with_alpha(110)
        } else {
            theme.border
        };
        painter.round_rect_stroke(rect, KEYPAD_RADIUS, 1.0, border)?;
        let font = if key.label.chars().count() > 2 {
            11.0
        } else {
            13.0
        };
        painter.text(
            key.label,
            rect,
            TextStyle::new(font, 600, theme.text, Align::Center),
        )
    }

    /// Aplica una tecla del teclado de la calculadora abierta.
    fn press_keypad(&mut self, index: usize) {
        let Some(tool_id) = self.selected_id else {
            return;
        };
        let Some(spec) = keypad_spec(tool_id) else {
            return;
        };
        let Some(key) = keypad_key_at(spec, index) else {
            return;
        };
        if matches!(key.action, KeypadAction::Execute) {
            self.execute_selected();
            return;
        }
        let before = self
            .selected_descriptor()
            .and_then(|descriptor| self.current_key(&descriptor));
        self.search_focused = false;
        match key.action {
            KeypadAction::Insert(text) => {
                if let Some(form) = &mut self.form {
                    form.insert_text(KEYPAD_FIELD, text);
                }
            }
            KeypadAction::Backspace => {
                if let Some(form) = &mut self.form {
                    form.focus_field(KEYPAD_FIELD);
                    form.key(VK_BACK, false, false);
                }
            }
            KeypadAction::Clear => {
                if let Some(form) = &mut self.form {
                    form.focus_field(KEYPAD_FIELD);
                    form.set_value(KEYPAD_FIELD, "");
                }
            }
            KeypadAction::Execute => {}
        }
        let after = self
            .selected_descriptor()
            .and_then(|descriptor| self.current_key(&descriptor));
        if before != after {
            self.on_form_changed();
        }
    }

    /// Herramienta abierta: cabecera con volver, ficha, nombre (20/700) y estrella; si hay
    /// un archivo previsualizable, barra de acciones con "Vista previa" bajo la cabecera;
    /// cuerpo unico con formulario arriba y resultado debajo; pie con Ejecutar (Manual)
    /// o Cancelar mientras hay una ejecucion en curso.
    fn draw_tool(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Result<()> {
        let Some(descriptor) = self.selected_descriptor() else {
            self.back_to_catalog();
            return Ok(());
        };
        let field_theme = glass_field_theme(theme);
        if self.form.is_none() {
            self.form = Some(FormState::new(&descriptor));
        }
        let favorite = self.is_favorite(descriptor.id);
        let accent = descriptor_accent(&descriptor, theme.is_light);

        // Boton "Volver" al catalogo.
        let back_label = i18n::t("tools.panel.back");
        let back_w = (painter.measure_text(&back_label, 12.0, 600) + 38.0).max(74.0);
        let back = Rect::new(PAD, HEADER_Y, back_w, 32.0);
        let back_hover = self.is_hovered(back);
        painter.rounded_rect(
            back,
            16.0,
            if back_hover {
                theme.glass_hover
            } else {
                theme.glass_strong
            },
        )?;
        painter.round_rect_stroke(back, 16.0, 1.0, theme.border)?;
        painter.icon(
            ICON_BACK,
            Rect::new(back.x + 9.0, back.y, 12.0, back.h),
            11.0,
            if back_hover { theme.text } else { theme.muted },
            Align::Left,
        )?;
        painter.text(
            &back_label,
            Rect::new(back.x + 24.0, back.y, (back.w - 32.0).max(0.0), back.h),
            TextStyle::new(12.0, 600, theme.text, Align::Left),
        )?;
        self.register(BACK_ID, back, 0);

        // Ficha, nombre y estrella de favorito (sin descripcion: vive en el catalogo).
        let star = Rect::new((width - PAD - 32.0).max(0.0), HEADER_Y + 1.0, 32.0, 32.0);
        let badge = Rect::new(back.x + back.w + 10.0, HEADER_Y - 2.0, 36.0, 36.0);
        let text_x = badge.x + badge.w + 10.0;
        let text_w = (star.x - 10.0 - text_x).max(0.0);
        draw_badge(painter, badge, descriptor_icon(&descriptor), accent, 16.0)?;
        let name = fit_text(painter, &i18n::t(descriptor.name_key), 20.0, 700, text_w);
        painter.text(
            &name,
            Rect::new(text_x, HEADER_Y - 2.0, text_w, 38.0),
            TextStyle::new(20.0, 700, theme.text, Align::Left),
        )?;
        let star_hover = self.is_hovered(star);
        if favorite {
            painter.rounded_rect(star, 10.0, accent.with_alpha(38))?;
            painter.round_rect_stroke(star, 10.0, 1.0, accent.with_alpha(110))?;
        } else {
            painter.rounded_rect(
                star,
                10.0,
                if star_hover {
                    theme.glass_hover
                } else {
                    theme.glass_strong
                },
            )?;
            painter.round_rect_stroke(star, 10.0, 1.0, theme.border)?;
        }
        painter.icon(
            if favorite {
                ICON_STAR_FILLED
            } else {
                ICON_STAR
            },
            star,
            14.0,
            if favorite {
                accent
            } else if star_hover {
                theme.text
            } else {
                theme.muted
            },
            Align::Center,
        )?;
        self.register(FAV_ID, star, 0);

        painter.hline(
            PAD,
            CONTENT_TOP - 8.0,
            (width - PAD * 2.0).max(0.0),
            1.0,
            theme.line,
        )?;

        // Barra de acciones bajo la cabecera: "Vista previa" junto al archivo elegido.
        // Se ofrece en cualquier modo (Manual, Instant o Live) si la herramienta admite
        // vista previa y hay archivo; si no, la barra no existe y la tarjeta sube.
        let preview = match self.form.as_ref() {
            Some(form) => preview_request_for(&descriptor, form, &mut self.page_count_cache),
            None => None,
        };
        let mut content_top = CONTENT_TOP;
        if let Some(request) = &preview {
            let bar_y = CONTENT_TOP - 4.0;
            let label = translate_or("tools.panel.preview", "Vista previa");
            let btn_w = (painter.measure_text(&label, 12.5, 600) + 14.0 + 6.0 + 28.0).max(112.0);
            let button = Rect::new(PAD, bar_y, btn_w, PREVIEW_BAR_BTN_H);
            let hover = self.is_hovered(button);
            let radius = PREVIEW_BAR_BTN_H / 2.0;
            painter.rounded_rect(
                button,
                radius,
                if hover {
                    theme.glass_hover
                } else {
                    theme.glass_strong
                },
            )?;
            painter.round_rect_stroke(
                button,
                radius,
                1.0,
                if hover {
                    accent.with_alpha(150)
                } else {
                    theme.border
                },
            )?;
            painter.icon(
                ICON_EYE,
                Rect::new(button.x + 13.0, button.y, 14.0, button.h),
                14.0,
                if hover { theme.text } else { accent },
                Align::Left,
            )?;
            painter.text(
                &label,
                Rect::new(
                    button.x + 33.0,
                    button.y,
                    (button.w - 43.0).max(0.0),
                    button.h,
                ),
                TextStyle::new(12.5, 600, theme.text, Align::Left),
            )?;
            self.register(PREVIEW_ID, button, 0);
            // Nombre del archivo a la derecha del boton, si sobra sitio.
            let file_name = request
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name_x = button.x + button.w + 10.0;
            let name_w = (width - PAD - name_x).max(0.0);
            if !file_name.is_empty() && name_w > 60.0 {
                let fitted = fit_text(painter, &file_name, 11.5, 500, name_w);
                painter.text(
                    &fitted,
                    Rect::new(name_x, bar_y, name_w, PREVIEW_BAR_BTN_H),
                    TextStyle::new(11.5, 500, theme.muted, Align::Left),
                )?;
            }
            content_top = CONTENT_TOP + PREVIEW_BAR_H;
        }

        let mode = descriptor.run_mode;
        let running = self.is_running_view();
        let updating = mode.is_auto() && (self.auto_deadline.is_some() || running);
        let show_footer = mode == RunMode::Manual || running;
        let footer_y = if show_footer {
            (height - PAD - FOOTER_H).max(0.0)
        } else {
            height - PAD
        };
        let card_bottom = if show_footer {
            footer_y - 8.0
        } else {
            height - PAD
        };
        let card = Rect::new(
            PAD,
            content_top,
            (width - PAD * 2.0).max(0.0),
            (card_bottom - content_top).max(0.0),
        );
        if card.w <= 40.0 || card.h <= 24.0 {
            return Ok(());
        }
        widgets::glass_card(painter, theme, card, 16.0, None)?;
        draw_card_accent(painter, card, accent)?;
        let inner = Rect::new(
            card.x + 12.0,
            card.y + 8.0,
            (card.w - 24.0).max(0.0),
            (card.h - 16.0).max(0.0),
        );
        if inner.w <= 8.0 || inner.h <= 8.0 {
            return Ok(());
        }

        let current_key = self.current_key(&descriptor);
        let result = self
            .result
            .as_ref()
            .filter(|result| result.tool_id == descriptor.id)
            .map(|result| result.output.clone());
        let has_result = result.is_some();
        let result_is_current = self
            .result
            .as_ref()
            .is_some_and(|item| item.tool_id == descriptor.id && item.key == current_key);
        let stale = has_result && mode == RunMode::Manual && !result_is_current;
        let show_result_pane =
            has_result || running || (mode.is_auto() && self.auto_deadline.is_some());
        let form_natural = form_content_height(&descriptor);

        if descriptor.fields.is_empty() {
            // Sin campos no hay panel lateral: el estado vacio, el progreso o el
            // resultado ocupan todo el ancho interior de la tarjeta.
            if show_result_pane {
                self.draw_result_pane(
                    painter,
                    theme,
                    inner,
                    &descriptor,
                    mode,
                    &result,
                    has_result,
                    running,
                    updating,
                    stale,
                    accent,
                )?;
            } else {
                self.draw_empty_state(painter, theme, inner, &descriptor, accent)?;
            }
        } else if let Some(spec) = keypad_spec(descriptor.id) {
            let layout = keypad_layout(spec, inner);
            if layout.beside {
                // Teclado a la derecha; a la izquierda, formulario arriba y resultado debajo.
                self.draw_keypad(painter, theme, inner, layout, spec)?;
                let left = layout.form;
                let (form_rect, result_rect) = if show_result_pane {
                    let limit = (left.h - SECTION_GAP - 40.0).max(FORM_PANE_MIN_H.min(left.h));
                    let max_form = (left.h * 0.45).max(FORM_PANE_MIN_H).min(limit);
                    let form_h = form_natural.min(max_form).min(left.h);
                    let form_rect = Rect::new(left.x, left.y, left.w, form_h);
                    let result_rect = Rect::new(
                        left.x,
                        left.y + form_h + SECTION_GAP,
                        left.w,
                        (left.h - form_h - SECTION_GAP).max(0.0),
                    );
                    (form_rect, Some(result_rect))
                } else {
                    (left, None)
                };
                self.draw_form_pane(painter, theme, &field_theme, &descriptor, form_rect, accent)?;
                if let Some(result_rect) = result_rect {
                    self.draw_divider(
                        painter,
                        theme,
                        left.x,
                        form_rect.y + form_rect.h + SECTION_GAP / 2.0,
                        left.w,
                    )?;
                    self.draw_result_pane(
                        painter,
                        theme,
                        result_rect,
                        &descriptor,
                        mode,
                        &result,
                        has_result,
                        running,
                        updating,
                        stale,
                        accent,
                    )?;
                }
            } else if show_result_pane {
                // Estrecho: formulario y teclado arriba; resultado debajo.
                let limit = (inner.h - RESULT_PANE_MIN_H - SECTION_GAP)
                    .max(FORM_PANE_MIN_H)
                    .min(inner.h);
                let top_h = (form_natural + 130.0).min(inner.h * 0.62).min(limit);
                let top = Rect::new(inner.x, inner.y, inner.w, top_h);
                let top_layout = keypad_layout(spec, top);
                self.draw_form_pane(
                    painter,
                    theme,
                    &field_theme,
                    &descriptor,
                    top_layout.form,
                    accent,
                )?;
                self.draw_keypad(painter, theme, top, top_layout, spec)?;
                let result_rect = Rect::new(
                    inner.x,
                    inner.y + top_h + SECTION_GAP,
                    inner.w,
                    (inner.h - top_h - SECTION_GAP).max(0.0),
                );
                self.draw_divider(
                    painter,
                    theme,
                    inner.x,
                    inner.y + top_h + SECTION_GAP / 2.0,
                    inner.w,
                )?;
                self.draw_result_pane(
                    painter,
                    theme,
                    result_rect,
                    &descriptor,
                    mode,
                    &result,
                    has_result,
                    running,
                    updating,
                    stale,
                    accent,
                )?;
            } else {
                self.draw_form_pane(
                    painter,
                    theme,
                    &field_theme,
                    &descriptor,
                    layout.form,
                    accent,
                )?;
                self.draw_keypad(painter, theme, inner, layout, spec)?;
            }
        } else {
            // Dos columnas si el ancho lo permite: formulario a la izquierda y resultado a
            // la derecha. Las herramientas automaticas mantienen las columnas desde el
            // inicio para que el resultado no desplace el formulario al aparecer.
            let two_columns = inner.w >= TWO_COL_MIN_W && (mode.is_auto() || show_result_pane);
            if two_columns {
                let form_w = (inner.w * 0.40)
                    .clamp(220.0, 280.0)
                    .min((inner.w - SECTION_GAP - 160.0).max(120.0));
                let form_rect = Rect::new(inner.x, inner.y, form_w, inner.h);
                let result_rect = Rect::new(
                    inner.x + form_w + SECTION_GAP,
                    inner.y,
                    (inner.w - form_w - SECTION_GAP).max(0.0),
                    inner.h,
                );
                self.draw_form_pane(painter, theme, &field_theme, &descriptor, form_rect, accent)?;
                if show_result_pane {
                    self.draw_vdivider(
                        painter,
                        theme,
                        inner.x + form_w + SECTION_GAP / 2.0,
                        inner.y,
                        inner.h,
                    )?;
                    self.draw_result_pane(
                        painter,
                        theme,
                        result_rect,
                        &descriptor,
                        mode,
                        &result,
                        has_result,
                        running,
                        updating,
                        stale,
                        accent,
                    )?;
                }
            } else if show_result_pane {
                let fields_empty = descriptor.fields.is_empty();
                let min_form = if fields_empty {
                    56.0
                } else {
                    FORM_PANE_MIN_H + 8.0
                };
                let max_form = if fields_empty {
                    92.0
                } else {
                    (inner.h * FORM_MAX_FRAC).max(FORM_PANE_MIN_H)
                };
                let limit = (inner.h - SECTION_GAP - RESULT_PANE_MIN_H).max(min_form.min(inner.h));
                let form_h = form_natural
                    .min(max_form)
                    .max(min_form.min(inner.h))
                    .min(limit)
                    .min(inner.h);
                let form_rect = Rect::new(inner.x, inner.y, inner.w, form_h);
                let result_rect = Rect::new(
                    inner.x,
                    inner.y + form_h + SECTION_GAP,
                    inner.w,
                    (inner.h - form_h - SECTION_GAP).max(0.0),
                );
                self.draw_form_pane(painter, theme, &field_theme, &descriptor, form_rect, accent)?;
                self.draw_divider(
                    painter,
                    theme,
                    inner.x,
                    inner.y + form_h + SECTION_GAP / 2.0,
                    inner.w,
                )?;
                self.draw_result_pane(
                    painter,
                    theme,
                    result_rect,
                    &descriptor,
                    mode,
                    &result,
                    has_result,
                    running,
                    updating,
                    stale,
                    accent,
                )?;
            } else {
                self.draw_form_pane(painter, theme, &field_theme, &descriptor, inner, accent)?;
            }
        }

        // Pie: Ejecutar solo en Manual con formulario valido; Cancelar mientras ejecuta.
        if show_footer {
            if running {
                if self.cancel_supported {
                    let label = i18n::t("common.cancel");
                    let w = (painter.measure_text(&label, 12.5, 600) + 36.0).max(96.0);
                    let rect = Rect::new((width - PAD - w).max(PAD), footer_y, w, FOOTER_H);
                    self.draw_footer_button(painter, theme, CANCEL_ID, rect, &label, false)?;
                }
            } else if mode == RunMode::Manual {
                let valid = self
                    .form
                    .as_ref()
                    .is_some_and(|form| manual_form_valid(&descriptor, form));
                let mut right = width - PAD;
                if valid {
                    let label = i18n::t("tools.panel.execute");
                    let w = (painter.measure_text(&label, 12.5, 600) + 38.0).max(104.0);
                    let rect = Rect::new((right - w).max(PAD), footer_y, w, FOOTER_H);
                    self.draw_footer_button(painter, theme, EXECUTE_ID, rect, &label, true)?;
                    right = rect.x - 8.0;
                }
                // Pista tenue de arrastrar y soltar cuando la herramienta acepta texto y el
                // campo de contenido esta vacio.
                let drop_hint = i18n::t("ui.form.drop_hint");
                let empty_content = content_field(&descriptor).is_some_and(|field| {
                    self.form
                        .as_ref()
                        .and_then(|form| form.value(field.key))
                        .is_none_or(|value| value.is_empty())
                });
                let hint_w = (right - PAD).max(0.0);
                if drop_hint != "ui.form.drop_hint" && empty_content && hint_w > 60.0 {
                    let hint = fit_text(painter, &drop_hint, 11.0, 500, hint_w);
                    painter.text(
                        &hint,
                        Rect::new(PAD, footer_y, hint_w, FOOTER_H),
                        TextStyle::new(11.0, 500, theme.muted_faint, Align::Left),
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Estado vacio de una herramienta sin campos: ficha y descripcion centradas, sin
    /// panel lateral ni aviso de campos.
    fn draw_empty_state(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        inner: Rect,
        descriptor: &ToolDescriptor,
        accent: Rgba,
    ) -> Result<()> {
        let description = i18n::t(descriptor.description_key);
        draw_empty_tool_state(
            painter,
            theme,
            inner,
            descriptor_icon(descriptor),
            accent,
            &description,
        )
    }

    /// Dibuja el formulario de la herramienta en `rect`. Las herramientas sin campos no
    /// pasan por aqui: su estado vacio y su resultado ocupan todo el ancho.
    fn draw_form_pane(
        &mut self,
        painter: &mut Painter<'_>,
        _theme: &Theme,
        field_theme: &Theme,
        descriptor: &ToolDescriptor,
        rect: Rect,
        _accent: Rgba,
    ) -> Result<()> {
        self.form_area = rect;
        if rect.w <= 4.0 || rect.h <= 4.0 || descriptor.fields.is_empty() {
            return Ok(());
        }
        if let Some(form) = &mut self.form {
            form.draw(painter, field_theme, descriptor, rect, &|key| i18n::t(key))
        } else {
            Ok(())
        }
    }

    fn draw_divider(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        y: f32,
        w: f32,
    ) -> Result<()> {
        if w > 4.0 {
            painter.hline(x, y, w, 1.0, theme.line)?;
        }
        Ok(())
    }

    fn draw_vdivider(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        y: f32,
        h: f32,
    ) -> Result<()> {
        if h > 4.0 {
            painter.rounded_rect(Rect::new(x - 0.5, y, 1.0, h), 0.5, theme.line)?;
        }
        Ok(())
    }

    /// Pinta la zona de resultado: resultado (con etiquetas de desactualizado o
    /// actualizando), progreso de una ejecucion manual o indicador sutil de actualizacion.
    #[allow(clippy::too_many_arguments)]
    fn draw_result_pane(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        descriptor: &ToolDescriptor,
        mode: RunMode,
        result: &Option<std::result::Result<ToolOutput, String>>,
        has_result: bool,
        running: bool,
        updating: bool,
        stale: bool,
        accent: Rgba,
    ) -> Result<()> {
        self.result_area = rect;
        if rect.w <= 4.0 || rect.h <= 2.0 {
            return Ok(());
        }
        if running && mode == RunMode::Manual {
            let (fraction, message) = match &self.running {
                Some(run) => (run.fraction, run.message.clone()),
                None => (None, None),
            };
            return self.draw_running(painter, theme, rect, fraction, message.as_deref());
        }
        if let Some(result) = result
            && has_result
        {
            return self.draw_result(painter, theme, rect, result, accent, stale, updating);
        }
        self.draw_updating_placeholder(painter, theme, rect)?;
        let _ = descriptor;
        Ok(())
    }

    /// Indicador sutil de «Actualizando…» cuando aun no hay resultado que mostrar.
    fn draw_updating_placeholder(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
    ) -> Result<()> {
        let label = translate_or("tools.panel.auto_updating", "Actualizando…");
        let block_h = 40.0;
        let top = rect.y + ((rect.h - block_h) / 2.0).max(4.0);
        let fitted = fit_text(painter, &label, 12.5, 600, (rect.w - 8.0).max(0.0));
        painter.text(
            &fitted,
            Rect::new(rect.x + 2.0, top, (rect.w - 4.0).max(0.0), 18.0),
            TextStyle::new(12.5, 600, theme.muted, Align::Left),
        )?;
        let fraction = self.running.as_ref().and_then(|run| run.fraction);
        let bar = Rect::new(rect.x + 2.0, top + 22.0, (rect.w - 4.0).min(240.0), 4.0);
        widgets::progress(painter, theme, bar, fraction, self.phase)?;
        if let Some(message) = self
            .running
            .as_ref()
            .and_then(|run| run.message.as_deref())
            .filter(|message| !message.is_empty())
            && rect.h >= 58.0
        {
            let message = fit_text(painter, message, 11.0, 400, (rect.w - 8.0).max(0.0));
            painter.text(
                &message,
                Rect::new(rect.x + 2.0, top + 30.0, (rect.w - 4.0).max(0.0), 14.0),
                TextStyle::new(11.0, 400, theme.muted_faint, Align::Left),
            )?;
        }
        Ok(())
    }

    fn draw_running(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        fraction: Option<f32>,
        message: Option<&str>,
    ) -> Result<()> {
        let inner_w = rect.w.max(0.0);
        if inner_w <= 8.0 {
            return Ok(());
        }
        let message = message.filter(|text| !text.is_empty());
        let msg_h = if message.is_some() { 18.0 } else { 0.0 };
        let bar_h = 7.0;
        let pct_h = if fraction.is_some() { 16.0 } else { 0.0 };
        let block_h = 22.0 + if msg_h > 0.0 { msg_h + 4.0 } else { 0.0 } + 12.0 + bar_h + pct_h;
        // Bloque centrado en la zona de resultado para no dejarlo pegado arriba.
        let top = rect.y + ((rect.h - block_h) * 0.5).max(2.0);
        let label = i18n::t("tools.panel.running");
        painter.text(
            &label,
            Rect::new(rect.x, top, inner_w, 22.0),
            TextStyle::new(14.5, 600, theme.text, Align::Left),
        )?;
        let mut y = top + 22.0;
        if let Some(message) = message {
            let fitted = fit_text(painter, message, 12.0, 400, inner_w);
            painter.text(
                &fitted,
                Rect::new(rect.x, y + 2.0, inner_w, msg_h),
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
            y += msg_h + 4.0;
        }
        y += 10.0;
        let bar = Rect::new(rect.x, y, inner_w, bar_h);
        if bar.y + bar.h <= rect.y + rect.h + 0.5 {
            widgets::progress(painter, theme, bar, fraction, self.phase)?;
        }
        if let Some(value) = fraction
            && bar.y + bar.h + 16.0 <= rect.y + rect.h + 0.5
        {
            let pct = format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as i32);
            painter.text(
                &pct,
                Rect::new(rect.x, bar.y + bar.h + 2.0, inner_w, 14.0),
                TextStyle::new(11.0, 600, theme.muted, Align::Right),
            )?;
        }
        Ok(())
    }

    /// Etiqueta pequena de estado del resultado (desactualizado / actualizando).
    #[allow(clippy::too_many_arguments)]
    fn draw_result_tag(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        y: f32,
        available: f32,
        text: &str,
        color: Rgba,
    ) -> Result<f32> {
        let text_w = painter.measure_text(text, 10.5, 600);
        let width = text_w + 14.0;
        if width > available || available < 24.0 {
            return Ok(0.0);
        }
        let rect = Rect::new(x, y, width, 18.0);
        painter.rounded_rect(rect, 9.0, color.with_alpha(28))?;
        painter.round_rect_stroke(rect, 9.0, 1.0, color.with_alpha(72))?;
        painter.text(text, rect, TextStyle::new(10.5, 600, color, Align::Center))?;
        let _ = theme;
        Ok(width)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_result(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        card: Rect,
        result: &std::result::Result<ToolOutput, String>,
        accent: Rgba,
        stale: bool,
        updating: bool,
    ) -> Result<()> {
        let field_theme = glass_field_theme(theme);
        let error_message: Option<&str> = result.as_ref().err().map(String::as_str);
        let cancelled_label = translate_or("tools.panel.cancelled", "Operación cancelada");
        let is_cancelled = error_message
            .is_some_and(|message| !message.is_empty() && message == cancelled_label.as_str());
        let is_error = result.is_err() && !is_cancelled;
        let accent = if is_error {
            theme.danger
        } else if is_cancelled {
            theme.muted
        } else {
            accent
        };
        let heading = if is_cancelled {
            cancelled_label
        } else {
            i18n::t(if is_error {
                "tools.panel.error"
            } else {
                "tools.panel.result"
            })
        };
        let output: Option<&ToolOutput> = result.as_ref().ok();
        let text: Option<&str> = match output {
            Some(output) => output.text.as_deref().filter(|value| !value.is_empty()),
            None => error_message.filter(|value| !value.is_empty() && !is_cancelled),
        };
        let files: &[PathBuf] = output.map(|item| item.files.as_slice()).unwrap_or(&[]);
        let folder: Option<&PathBuf> = output.and_then(|item| item.folder.as_ref());
        let view: Option<&ResultView> = if is_error {
            None
        } else {
            output.and_then(|item| item.view.as_ref())
        };
        let has_text = text.is_some_and(|value| !value.is_empty());
        let can_toggle = view.is_some() && has_text && !is_error;
        let show_view = view.is_some() && !(self.show_raw && has_text);
        self.result_max_scroll = 0.0;
        self.result_page = 0.0;

        // En columnas estrechas (resultado a la derecha o ventana pequena) las acciones
        // bajan a una segunda fila para que el titulo y las etiquetas quepan.
        let narrow = card.w < 460.0;
        let (badge_y, button_y, title_y, tag_y, sep_y, body_top) = if narrow {
            (
                card.y + 1.0,
                card.y + 27.0,
                card.y + 1.0,
                card.y + 4.0,
                card.y + 55.0,
                card.y + 59.0,
            )
        } else {
            (
                card.y + 3.0,
                card.y + 2.0,
                card.y + 2.0,
                card.y + 6.0,
                card.y + RESULT_HEADER_H + 2.0,
                card.y + RESULT_HEADER_H + 6.0,
            )
        };
        let badge = Rect::new(card.x + 2.0, badge_y, 24.0, 24.0);
        draw_badge(
            painter,
            badge,
            if is_error {
                ICON_ERROR
            } else if is_cancelled {
                ICON_CLOSE
            } else {
                ICON_CHECK
            },
            accent,
            12.0,
        )?;

        // Acciones del resultado, de derecha a izquierda: abrir archivo/carpeta (primaria),
        // copiar (secundaria) y el conmutador Vista | Texto. Un error no tiene acciones.
        // Si el resultado esta desactualizado o hay otra ejecucion en curso, las acciones
        // del resultado anterior se atenuan y "Ejecutar" queda como unica primaria.
        let dimmed = result_actions_dimmed(stale, updating);
        let open = if is_error {
            None
        } else {
            primary_open_target(output, view)
        };
        let view_label = translate_or("tools.panel.view_tab", "Vista");
        let text_label = translate_or("tools.panel.text_tab", "Texto");
        let view_w = (painter.measure_text(&view_label, 11.0, 600) + 16.0).max(46.0);
        let text_w = (painter.measure_text(&text_label, 11.0, 600) + 16.0).max(46.0);
        let toggle_w = view_w + text_w + 4.0;
        let show_copy = has_text && !is_error;
        let copy_label = i18n::t("tools.panel.copy");
        let copy_label_w =
            (painter.measure_text(&copy_label, 11.5, 600) + RESULT_ICON_W + RESULT_ICON_GAP + 22.0)
                .max(72.0);
        let open_label = open.as_ref().map(|(_, is_folder)| {
            if *is_folder {
                translate_or("tools.panel.open_folder", "Abrir carpeta")
            } else {
                translate_or("tools.panel.open", "Abrir")
            }
        });
        let open_w = open_label
            .as_ref()
            .map(|label| {
                (painter.measure_text(label, 11.5, 600) + RESULT_ICON_W + RESULT_ICON_GAP + 22.0)
                    .max(64.0)
            })
            .unwrap_or(0.0);
        // Si los botones no caben en una fila, "Copiar" pasa a solo icono.
        let heading_measure_w = painter.measure_text(&heading, 14.0, 600);
        let row_available = if narrow {
            (card.w - 4.0).max(0.0)
        } else {
            (card.w - 36.0 - heading_measure_w - 10.0).max(0.0)
        };
        let button_count =
            usize::from(can_toggle) + usize::from(show_copy) + usize::from(open.is_some());
        let gaps = button_count.saturating_sub(1) as f32 * 6.0;
        let fixed_w = (if can_toggle { toggle_w } else { 0.0 }) + open_w + gaps;
        let copy_w = if show_copy && fixed_w + copy_label_w > row_available {
            RESULT_ICON_BTN
        } else {
            copy_label_w
        };
        let copy_with_label = show_copy && copy_w > RESULT_ICON_BTN;
        let mut buttons_left = card.x + card.w - 2.0;

        // Primaria: abrir el archivo o la carpeta de salida.
        if let (Some((target, is_folder)), Some(label)) = (open, open_label.as_deref()) {
            let rect = Rect::new(buttons_left - open_w, button_y, open_w, RESULT_BUTTON_H);
            buttons_left = rect.x - 6.0;
            let kind = if dimmed {
                ResultButtonKind::Dimmed
            } else {
                ResultButtonKind::Primary
            };
            let glyph = if is_folder {
                ICON_FOLDER_OPEN
            } else {
                ICON_OPEN
            };
            let hovered = !dimmed && self.is_hovered(rect);
            draw_result_button(painter, theme, rect, label, glyph, kind, hovered)?;
            let extra = self.link_targets.len() as u64;
            self.link_targets.push(target);
            self.register(OPEN_ID, rect, extra);
        }
        // Secundaria: copiar el texto del resultado (ghost; solo icono si falta sitio).
        if show_copy {
            let rect = Rect::new(buttons_left - copy_w, button_y, copy_w, RESULT_BUTTON_H);
            buttons_left = rect.x - 6.0;
            let hovered = !dimmed && self.is_hovered(rect);
            if copy_with_label {
                let kind = if dimmed {
                    ResultButtonKind::Dimmed
                } else {
                    ResultButtonKind::Ghost
                };
                draw_result_button(painter, theme, rect, &copy_label, ICON_COPY, kind, hovered)?;
            } else {
                draw_result_glyph_button(painter, theme, rect, ICON_COPY, dimmed, hovered)?;
            }
            self.register(COPY_ID, rect, 0);
        }
        // Conmutador Vista | Texto: solo con vista tipada y texto plano.
        if can_toggle {
            let rect = Rect::new(buttons_left - toggle_w, button_y, toggle_w, RESULT_BUTTON_H);
            let hovered = self.is_hovered(rect);
            painter.rounded_rect(rect, 8.0, theme.glass)?;
            painter.round_rect_stroke(
                rect,
                8.0,
                1.0,
                if hovered {
                    theme.text.with_alpha(64)
                } else {
                    theme.border
                },
            )?;
            let view_rect = Rect::new(rect.x + 2.0, rect.y + 2.0, view_w, RESULT_BUTTON_H - 4.0);
            let text_rect = Rect::new(
                view_rect.x + view_w,
                rect.y + 2.0,
                text_w,
                RESULT_BUTTON_H - 4.0,
            );
            let (active_rect, active_label, inactive_rect, inactive_label) = if self.show_raw {
                (
                    text_rect,
                    text_label.as_str(),
                    view_rect,
                    view_label.as_str(),
                )
            } else {
                (
                    view_rect,
                    view_label.as_str(),
                    text_rect,
                    text_label.as_str(),
                )
            };
            painter.rounded_rect(active_rect, 6.0, theme.accent_soft)?;
            painter.round_rect_stroke(active_rect, 6.0, 1.0, accent.with_alpha(130))?;
            painter.text(
                active_label,
                active_rect,
                TextStyle::new(11.0, 600, theme.text, Align::Center),
            )?;
            painter.text(
                inactive_label,
                inactive_rect,
                TextStyle::new(11.0, 500, theme.muted, Align::Center),
            )?;
            self.register(RAW_TOGGLE_ID, rect, 0);
        }
        let heading_x = card.x + 34.0;
        let heading_right = if narrow {
            card.x + card.w - 2.0
        } else {
            buttons_left - 8.0
        };
        let heading_w = (heading_right - heading_x).max(0.0);
        let heading_full_w = painter.measure_text(&heading, 14.0, 600);
        let heading_fit_w = heading_full_w.min(heading_w);
        let heading_fit = fit_text(painter, &heading, 14.0, 600, heading_w);
        painter.text(
            &heading_fit,
            Rect::new(heading_x, title_y, heading_w, 26.0),
            TextStyle::new(
                14.0,
                600,
                if is_error { theme.danger } else { theme.text },
                Align::Left,
            ),
        )?;
        // Etiquetas de estado junto al titulo: resultado anterior o actualizando.
        let mut tag_x = heading_x + heading_fit_w + 8.0;
        let tag_right = heading_right;
        if updating {
            let label = translate_or("tools.panel.auto_updating", "Actualizando…");
            let used = self.draw_result_tag(
                painter,
                theme,
                tag_x,
                tag_y,
                tag_right - tag_x,
                &label,
                accent,
            )?;
            tag_x += used + 6.0;
        }
        if stale {
            let label = translate_or("tools.panel.result_stale", "Resultado anterior");
            let _ = self.draw_result_tag(
                painter,
                theme,
                tag_x,
                tag_y,
                tag_right - tag_x,
                &label,
                theme.muted,
            )?;
        }
        painter.hline(card.x, sep_y, card.w.max(0.0), 1.0, theme.line)?;
        let body_bottom = card.y + card.h - 2.0;
        if body_top >= body_bottom {
            return Ok(());
        }
        let body = Rect::new(card.x, body_top, card.w.max(0.0), body_bottom - body_top);
        // Una cancelacion no tiene cuerpo de resultado: mensaje neutro centrado.
        if is_cancelled {
            if body.w > 24.0 && body.h >= 20.0 {
                let hint = translate_or(
                    "tools.panel.cancelled_hint",
                    "Puedes ejecutar la herramienta de nuevo cuando quieras",
                );
                let fitted = fit_text(painter, &hint, 12.5, 500, (body.w - 24.0).max(0.0));
                painter.text(
                    &fitted,
                    Rect::new(body.x, body.y + (body.h - 20.0) * 0.5 - 8.0, body.w, 20.0),
                    TextStyle::new(12.5, 500, theme.muted, Align::Center),
                )?;
            }
            return Ok(());
        }

        // Resultado con vista propia. La lista de archivos integra sus propios enlaces.
        if show_view && let Some(view) = view {
            if matches!(view, ResultView::Files(_)) {
                self.draw_result_view(painter, theme, body, view, output, dimmed, accent)?;
            } else {
                let total_links = files.len() + usize::from(folder.is_some());
                // En cuerpos bajos los enlaces pasan a una sola fila de fichas para
                // dejar el máximo alto a la vista tipada.
                let compact_links = total_links > 0 && body.h < 150.0;
                let links_h = if compact_links {
                    COMPACT_LINKS_H
                } else {
                    result_links_height(total_links, MAX_LINKS)
                };
                let view_rect = if links_h > 0.0 {
                    Rect::new(body.x, body.y, body.w, (body.h - links_h - 6.0).max(0.0))
                } else {
                    body
                };
                if view_rect.h > 0.0 {
                    self.draw_result_view(painter, theme, view_rect, view, output, dimmed, accent)?;
                }
                if links_h > 0.0 && body.h > 0.0 {
                    let links_y = body.y + body.h - links_h;
                    let area = Rect::new(body.x, links_y, body.w, links_h);
                    if compact_links {
                        self.draw_result_links_compact(
                            painter, theme, area, output, accent, dimmed,
                        )?;
                    } else {
                        self.draw_result_links(
                            painter, theme, area, output, accent, MAX_LINKS, dimmed,
                        )?;
                    }
                }
            }
            return Ok(());
        }

        // Enlaces a archivos y carpeta; con texto se limita a uno para dejar sitio legible.
        let mut links: Vec<(&'static str, &'static str, String)> = Vec::new();
        for file in files {
            links.push((FILE_ID, ICON_FILE, file.to_string_lossy().into_owned()));
        }
        if let Some(folder) = &folder {
            links.push((
                FOLDER_ID,
                ICON_FOLDER,
                folder.to_string_lossy().into_owned(),
            ));
        }
        let max_shown = if has_text { 1 } else { MAX_LINKS };
        let shown = links.len().min(max_shown);
        let hidden = links.len().saturating_sub(shown);
        let links_h = if links.is_empty() {
            0.0
        } else {
            LINKS_LABEL_H
                + shown as f32 * LINK_H
                + shown.saturating_sub(1) as f32 * LINK_GAP
                + if hidden > 0 { LINK_GAP + 14.0 } else { 0.0 }
        };
        let links_y = if has_text {
            (body_bottom - links_h).max(body_top)
        } else {
            body_top
        };

        // Caja de texto enmarcada con ajuste de linea, scroll y barra fina.
        self.result_max_scroll = 0.0;
        if has_text || links.is_empty() {
            let box_bottom = if links.is_empty() {
                body_bottom
            } else {
                (links_y - 6.0).max(body_top)
            };
            let box_rect = Rect::new(
                card.x,
                body_top,
                card.w.max(0.0),
                (box_bottom - body_top).max(0.0),
            );
            if box_rect.h > 16.0 {
                painter.rounded_rect(box_rect, 10.0, field_theme.card)?;
                painter.round_rect_stroke(
                    box_rect,
                    10.0,
                    1.0,
                    if is_error {
                        theme.danger.with_alpha(110)
                    } else {
                        theme.line
                    },
                )?;
                let inner = Rect::new(
                    box_rect.x + 10.0,
                    box_rect.y + 7.0,
                    (box_rect.w - 20.0).max(0.0),
                    (box_rect.h - 14.0).max(0.0),
                );
                let text_rect = Rect::new(inner.x, inner.y, (inner.w - 10.0).max(0.0), inner.h);
                if let Some(text) = text.filter(|value| !value.is_empty())
                    && text_rect.w > 8.0
                    && text_rect.h >= LINE_H
                {
                    self.result_page = text_rect.h;
                    let (lines, _truncated) =
                        wrap_lines(text, text_rect.w, MAX_WRAP_LINES, &|candidate| {
                            painter.measure_text(candidate, RESULT_FONT, 400)
                        });
                    let fits = ((text_rect.h / LINE_H).floor() as usize).clamp(1, MAX_RESULT_LINES);
                    let max_scroll = lines.len().saturating_sub(fits) as f32 * LINE_H;
                    self.result_max_scroll = max_scroll;
                    self.result_scroll = self.result_scroll.clamp(0.0, max_scroll);
                    let first = (self.result_scroll / LINE_H).floor() as usize;
                    let color = if is_error { theme.danger } else { theme.text };
                    painter.push_clip(text_rect);
                    for (offset, line) in lines.iter().skip(first).take(fits).enumerate() {
                        painter.text(
                            line,
                            Rect::new(
                                text_rect.x,
                                text_rect.y + offset as f32 * LINE_H,
                                text_rect.w,
                                LINE_H,
                            ),
                            TextStyle::new(RESULT_FONT, 400, color, Align::Left),
                        )?;
                    }
                    painter.pop_clip();
                    if max_scroll > 0.0 {
                        let track_h = fits as f32 * LINE_H;
                        let content_h = lines.len() as f32 * LINE_H;
                        let thumb =
                            (track_h * track_h / content_h).clamp(24.0_f32.min(track_h), track_h);
                        let y = text_rect.y + (track_h - thumb) * (self.result_scroll / max_scroll);
                        let scroll_x = (text_rect.x + text_rect.w + 4.0).min(card.x + card.w - 8.0);
                        painter.rounded_rect(
                            Rect::new(scroll_x, y, 3.5, thumb),
                            1.75,
                            theme.muted.with_alpha(110),
                        )?;
                    }
                } else if !has_text && links.is_empty() {
                    let hint = i18n::t("tools.panel.no_result");
                    let hint = fit_text(painter, &hint, 12.0, 500, (inner.w - 12.0).max(0.0));
                    painter.text(
                        &hint,
                        Rect::new(inner.x, inner.y, (inner.w - 12.0).max(0.0), 20.0),
                        TextStyle::new(12.0, 500, theme.muted, Align::Left),
                    )?;
                }
            }
        }

        if !links.is_empty() && links_h > 0.0 {
            let label = if files.is_empty() && folder.is_some() {
                i18n::t("tools.panel.folder")
            } else {
                i18n::t("tools.panel.files")
            };
            painter.text(
                &label,
                Rect::new(card.x + 2.0, links_y, (card.w - 4.0).max(0.0), 14.0),
                TextStyle::new(10.5, 600, theme.muted, Align::Left),
            )?;
            let mut y = links_y + LINKS_LABEL_H;
            for (id, glyph, target) in links.into_iter().take(shown) {
                let row = Rect::new(card.x, y, card.w.max(0.0), LINK_H);
                let hover = !dimmed && self.is_hovered(row);
                painter.rounded_rect(
                    row,
                    7.0,
                    if hover {
                        theme.glass_hover
                    } else {
                        theme.glass
                    },
                )?;
                painter.round_rect_stroke(
                    row,
                    7.0,
                    1.0,
                    if dimmed {
                        theme.line
                    } else if hover {
                        theme.text.with_alpha(52)
                    } else {
                        theme.border
                    },
                )?;
                let (glyph_color, text_color) = if dimmed {
                    (theme.muted_faint, theme.muted)
                } else {
                    (accent, theme.text)
                };
                painter.icon(
                    glyph,
                    Rect::new(row.x + 8.0, row.y, 14.0, row.h),
                    12.0,
                    glyph_color,
                    Align::Left,
                )?;
                let path_w = (row.w - 32.0).max(0.0);
                let fitted = fit_text(painter, &target, 11.5, 500, path_w);
                painter.text(
                    &fitted,
                    Rect::new(row.x + 26.0, row.y, path_w, row.h),
                    TextStyle::new(11.5, 500, text_color, Align::Left),
                )?;
                let extra = self.link_targets.len() as u64;
                self.link_targets.push(target);
                self.register(id, row, extra);
                y += LINK_H + LINK_GAP;
            }
            if hidden > 0 {
                painter.text(
                    &format!("+{hidden}"),
                    Rect::new(card.x + 2.0, y, (card.w - 4.0).max(0.0), 14.0),
                    TextStyle::new(10.5, 500, theme.muted_faint, Align::Left),
                )?;
            }
        }
        Ok(())
    }

    /// Dibuja el resultado de una vista tipada sobre `rect` y actualiza el scroll máximo.
    /// `dimmed` atenúa las acciones/lista de un resultado desactualizado o en actualización;
    /// `accent` es el acento pastel de la herramienta para los datos que lo admiten.
    #[allow(clippy::too_many_arguments)]
    fn draw_result_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &ResultView,
        output: Option<&ToolOutput>,
        dimmed: bool,
        accent: Rgba,
    ) -> Result<()> {
        if rect.w <= 1.0 || rect.h <= 1.0 {
            self.result_scroll = 0.0;
            self.result_max_scroll = 0.0;
            self.result_page = 0.0;
            return Ok(());
        }
        match view {
            ResultView::Stats(view) => self.draw_stats_view(painter, theme, rect, view, accent),
            ResultView::SpeedTest(view) => self.draw_speed_view(painter, theme, rect, view),
            ResultView::Bars(view) => self.draw_bars_view(painter, theme, rect, view),
            ResultView::KeyValues(view) => self.draw_key_values_result(painter, theme, rect, view),
            ResultView::Table(view) => self.draw_table_view(painter, theme, rect, view),
            ResultView::Code(view) => self.draw_code_result_view(painter, theme, rect, view),
            ResultView::Diff(view) => self.draw_diff_result_view(painter, theme, rect, view),
            ResultView::Files(view) => {
                self.draw_files_view(painter, theme, rect, view, output, dimmed)
            }
            ResultView::Color(view) => self.draw_color_view(painter, theme, rect, view),
            ResultView::Palette(view) => self.draw_palette_view(painter, theme, rect, view),
        }
    }

    fn draw_stats_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &StatsView,
        accent: Rgba,
    ) -> Result<()> {
        let layout = stats_layout(view, rect.w);
        let content_h = layout.content_h;
        let scroll = kit::clamp_scroll(self.result_scroll, content_h, rect.h);
        self.result_max_scroll = (content_h - rect.h).max(0.0);
        self.result_page = rect.h;
        self.result_scroll = scroll;
        if layout.slots.is_empty() {
            return self.draw_view_empty(painter, theme, rect, kit::GLYPH_FILE);
        }
        painter.push_clip(rect);
        for slot in &layout.slots {
            let Some(item) = view.items.get(slot.index) else {
                continue;
            };
            let card_rect = Rect::new(
                rect.x + slot.rect.x,
                rect.y + slot.rect.y - scroll,
                slot.rect.w,
                slot.rect.h,
            );
            if card_rect.y + card_rect.h < rect.y || card_rect.y > rect.y + rect.h {
                continue;
            }
            let mut card = kit::StatCard::new(&item.label, &item.value);
            card.unit = item.unit.as_deref();
            card.detail = item.detail.as_deref();
            card.compact = !slot.hero;
            // Punto de acento de la herramienta solo en el dato héroe.
            card.dot = slot.hero.then_some(accent);
            kit::stat_card(painter, theme, card_rect, &card)?;
        }
        painter.pop_clip();
        draw_scroll_thumb(painter, theme, rect, content_h, scroll)?;
        Ok(())
    }

    fn draw_speed_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &SpeedTestView,
    ) -> Result<()> {
        let layout = speed_test_layout(view, rect.w, rect.h);
        let content_h = layout.content_h;
        let scroll = kit::clamp_scroll(self.result_scroll, content_h, rect.h);
        self.result_max_scroll = (content_h - rect.h).max(0.0);
        self.result_page = rect.h;
        self.result_scroll = scroll;
        let offset =
            |slot: Rect| Rect::new(rect.x + slot.x, rect.y + slot.y - scroll, slot.w, slot.h);
        painter.push_clip(rect);
        let download_label = i18n::t("tools.network.speed_test.out.download");
        let upload_label = i18n::t("tools.network.speed_test.out.upload");
        let download = non_negative(view.download_mbps);
        let upload = non_negative(view.upload_mbps);
        draw_speed_gauge(
            painter,
            theme,
            offset(layout.download),
            download,
            speed_gauge_max(download),
            &download_label,
            theme.load,
        )?;
        // La subida usa el acento del tema (claro en oscuro, tinta en claro) para
        // distinguirse del arco de bajada.
        draw_speed_gauge(
            painter,
            theme,
            offset(layout.upload),
            upload,
            speed_gauge_max(upload),
            &upload_label,
            theme.accent,
        )?;

        let latency_label = i18n::t("tools.network.speed_test.out.latency");
        let latency_value = format!("{:.1}", non_negative(view.latency_ms));
        draw_speed_kpi(
            painter,
            theme,
            offset(layout.latency),
            ICON_CLOCK,
            &latency_label,
            &latency_value,
            Some("ms"),
        )?;

        if let (Some(server), Some(server_rect)) = (
            view.server
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty()),
            layout.server,
        ) {
            let server_label = i18n::t("tools.network.speed_test.out.server");
            draw_speed_kpi(
                painter,
                theme,
                offset(server_rect),
                ICON_GLOBE,
                &server_label,
                server,
                None,
            )?;
        }
        painter.pop_clip();
        Ok(())
    }

    fn draw_bars_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &BarsView,
    ) -> Result<()> {
        let mut list_rect = rect;
        if let Some(title) = view
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
        {
            draw_section_title(painter, theme, rect.x, rect.y, rect.w, title)?;
            let step = SECTION_TITLE_H + SECTION_TITLE_GAP;
            list_rect.y += step;
            list_rect.h = (list_rect.h - step).max(0.0);
        }
        if view.rows.is_empty() {
            return self.draw_view_empty(painter, theme, list_rect, kit::GLYPH_FILE);
        }
        // Tarjeta contenedora que se ajusta al contenido si cabe; si no, llena el alto.
        let content_h = view.rows.len() as f32 * BAR_ROW_H + 8.0;
        let card = Rect::new(
            list_rect.x,
            list_rect.y,
            list_rect.w,
            content_h.min(list_rect.h),
        );
        if card.w > 8.0 && card.h > 8.0 {
            painter.rounded_rect(card, 12.0, theme.card)?;
            painter.round_rect_stroke(card, 12.0, 1.0, theme.border)?;
        }
        let inner = Rect::new(
            card.x + 12.0,
            card.y + 4.0,
            (card.w - 24.0).max(0.0),
            (card.h - 8.0).max(0.0),
        );
        if inner.w <= 0.0 || inner.h <= 0.0 {
            self.result_max_scroll = 0.0;
            self.result_page = 0.0;
            self.result_scroll = 0.0;
            return Ok(());
        }
        let rows: Vec<kit::BarRow> = view
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| kit::BarRow {
                label: &row.label,
                value: &row.value,
                frac: row.frac,
                color: chart_color(index, theme),
            })
            .collect();
        let layout =
            kit::draw_bar_list(painter, theme, inner, &rows, BAR_ROW_H, self.result_scroll)?;
        self.result_max_scroll = (layout.content_h - inner.h).max(0.0);
        self.result_page = inner.h;
        self.result_scroll = layout.scroll;
        Ok(())
    }

    fn draw_key_values_result(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &KeyValuesView,
    ) -> Result<()> {
        let has_rows = view.groups.iter().any(|group| !group.rows.is_empty());
        if !has_rows {
            return self.draw_view_empty(painter, theme, rect, kit::GLYPH_FILE);
        }
        let rows: Vec<Vec<kit::KeyValueRow>> = view
            .groups
            .iter()
            .map(|group| {
                group
                    .rows
                    .iter()
                    .map(|row| kit::KeyValueRow {
                        key: &row.key,
                        value: &row.value,
                        mono: row.mono,
                    })
                    .collect()
            })
            .collect();
        let groups: Vec<kit::KeyValueGroup> = view
            .groups
            .iter()
            .zip(rows.iter())
            .map(|(group, rows)| kit::KeyValueGroup {
                title: &group.title,
                rows: rows.as_slice(),
            })
            .collect();
        let layout = kit::draw_key_values(painter, theme, rect, &groups, self.result_scroll)?;
        self.result_max_scroll = (layout.content_h - rect.h).max(0.0);
        self.result_page = rect.h;
        self.result_scroll = kit::clamp_scroll(self.result_scroll, layout.content_h, rect.h);
        Ok(())
    }

    fn draw_table_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &TableView,
    ) -> Result<()> {
        if view.columns.is_empty() || view.rows.is_empty() {
            return self.draw_view_empty(painter, theme, rect, kit::GLYPH_FILE);
        }
        // Cada columna recibe un peso proporcional a su contenido real; las columnas
        // numéricas se alinean a la derecha y la primera queda destacada en el kit.
        let weights = table_column_weights(painter, view);
        let columns: Vec<kit::TableColumn> = view
            .columns
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let weight = weights.get(index).copied().unwrap_or(1.0);
                let mut column = kit::TableColumn::fraction(title.clone(), weight);
                if view.mono_columns.contains(&index) {
                    column = column.mono();
                }
                if column_is_numeric(view, index) {
                    column = column.right();
                }
                column
            })
            .collect();
        let mut table = kit::TableSpec::new(columns);
        table.rows = view.rows.clone();
        table.row_h = TABLE_ROW_H;
        table.header_h = TABLE_HEADER_H;
        table.hover_row = None;
        table.zebra = true;
        let layout = kit::draw_table(painter, theme, rect, &table, self.result_scroll)?;
        let rows_h = (layout.content_h - TABLE_HEADER_H).max(0.0);
        let body_h = (rect.h - 4.0 - TABLE_HEADER_H).max(0.0);
        self.result_max_scroll = (rows_h - body_h).max(0.0);
        self.result_page = body_h;
        self.result_scroll = layout.scroll;
        Ok(())
    }

    fn draw_code_result_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &CodeView,
    ) -> Result<()> {
        if kit::code_lines(&view.source).is_empty() {
            return self.draw_view_empty(painter, theme, rect, kit::GLYPH_FILE);
        }
        let title = view
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty());
        let scroll_lines = (self.result_scroll / kit::CODE_LINE_H).round().max(0.0) as usize;
        let layout = kit::draw_code_view_titled(
            painter,
            theme,
            rect,
            title,
            &view.source,
            scroll_lines,
            None,
            None,
        )?;
        let capacity = kit::code_view_capacity(rect.h, title.is_some());
        self.result_max_scroll =
            layout.total_lines.saturating_sub(capacity) as f32 * kit::CODE_LINE_H;
        self.result_page = if capacity > 0 {
            capacity as f32 * kit::CODE_LINE_H
        } else {
            rect.h
        };
        self.result_scroll = layout.scroll as f32 * kit::CODE_LINE_H;
        Ok(())
    }

    fn draw_diff_result_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &DiffView,
    ) -> Result<()> {
        let title = view
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty());
        let model = kit::DiffModel::from_unified(&view.unified)
            .with_header(title)
            .with_line_numbers();
        if model.lines.is_empty() {
            return self.draw_view_empty(painter, theme, rect, kit::GLYPH_FILE);
        }
        let scroll_lines = (self.result_scroll / kit::CODE_LINE_H).round().max(0.0) as usize;
        let layout = kit::draw_diff_view(painter, theme, rect, &model, scroll_lines)?;
        let capacity = kit::diff_view_capacity(rect.h, true);
        self.result_max_scroll = layout.max_scroll as f32 * kit::CODE_LINE_H;
        self.result_page = capacity.max(1) as f32 * kit::CODE_LINE_H;
        self.result_scroll = layout.scroll as f32 * kit::CODE_LINE_H;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_files_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &FilesView,
        output: Option<&ToolOutput>,
        dimmed: bool,
    ) -> Result<()> {
        let output_files: &[PathBuf] = output.map(|item| item.files.as_slice()).unwrap_or(&[]);
        let extras: Vec<String> = output_files
            .iter()
            .skip(view.items.len())
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let mut rows: Vec<kit::FileRow> = view
            .items
            .iter()
            .map(|item| {
                let glyph = item
                    .glyph
                    .as_deref()
                    .filter(|glyph| !glyph.is_empty())
                    .or(Some(kit::file_glyph(&item.name)));
                // El detalle "1,2 MB · PNG" se reparte como en un gestor de archivos:
                // tamaño a la derecha y tipo debajo del nombre.
                let (detail, right) = split_file_detail(&item.detail);
                kit::FileRow {
                    name: &item.name,
                    detail,
                    glyph,
                    selected: false,
                    right,
                }
            })
            .collect();
        for name in &extras {
            rows.push(kit::FileRow::new(name, ""));
        }
        let folder = output
            .and_then(|item| {
                item.folder
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
            })
            .or_else(|| {
                view.folder
                    .clone()
                    .filter(|folder| !folder.trim().is_empty())
            });
        let folder_h = if folder.is_some() {
            FILES_FOLDER_H + 6.0
        } else {
            0.0
        };
        let list_area = Rect::new(rect.x, rect.y, rect.w, (rect.h - folder_h).max(0.0));
        let mut folder_y = rect.y + rect.h - FILES_FOLDER_H;
        if rows.is_empty() {
            self.result_max_scroll = 0.0;
            self.result_scroll = 0.0;
            self.result_page = list_area.h;
            if folder.is_none() {
                return self.draw_view_empty(painter, theme, rect, kit::GLYPH_FILE);
            }
            self.draw_view_empty(painter, theme, list_area, kit::GLYPH_FILE)?;
        } else {
            let content_h = rows.len() as f32 * kit::FILE_ROW_H;
            let pad = 4.0;
            let card_h = (content_h + pad * 2.0).min(list_area.h);
            let card = Rect::new(list_area.x, list_area.y, list_area.w, card_h);
            if folder.is_some() && content_h + pad * 2.0 < list_area.h {
                // Si hay sitio de sobra, la carpeta va pegada a la lista en vez de al fondo.
                folder_y = list_area.y + card_h + 6.0;
            }
            if card.h > 2.0 && card.w > 2.0 {
                painter.rounded_rect(card, 12.0, theme.card)?;
                painter.round_rect_stroke(
                    card,
                    12.0,
                    1.0,
                    if dimmed { theme.line } else { theme.border },
                )?;
            }
            let inner = Rect::new(
                list_area.x + pad,
                list_area.y + pad,
                (list_area.w - pad * 2.0).max(0.0),
                (list_area.h - pad * 2.0).max(0.0),
            );
            let scroll = kit::clamp_scroll(self.result_scroll, content_h, inner.h);
            let hover =
                if !dimmed && self.pointer_seen && inner.contains(self.pointer.0, self.pointer.1) {
                    let index = ((self.pointer.1 - inner.y + scroll) / kit::FILE_ROW_H).floor();
                    (index >= 0.0 && (index as usize) < rows.len()).then_some(index as usize)
                } else {
                    None
                };
            // Resultado atenuado (desactualizado o actualizando): lista en tono apagado.
            let list_theme = if dimmed {
                let mut derived = *theme;
                derived.text = theme.muted;
                derived.muted = theme.muted_faint;
                derived.accent = theme.muted;
                derived.accent_soft = theme.glass;
                derived
            } else {
                *theme
            };
            let layout =
                kit::draw_file_list_state(painter, &list_theme, inner, &rows, scroll, hover)?;

            // Cada fila que corresponde a un archivo de salida abre ese archivo al pulsarla.
            let clickable = output_files.len().min(rows.len());
            for (index, path) in output_files.iter().enumerate().take(clickable) {
                let row_top = inner.y - scroll + index as f32 * kit::FILE_ROW_H;
                let top = row_top.max(inner.y);
                let bottom = (row_top + kit::FILE_ROW_H).min(inner.y + inner.h);
                if bottom - top < 4.0 || inner.w <= 0.0 {
                    continue;
                }
                let target = path.to_string_lossy().into_owned();
                let extra = self.link_targets.len() as u64;
                self.link_targets.push(target);
                self.register(FILE_ID, Rect::new(card.x, top, card.w, bottom - top), extra);
            }
            self.result_max_scroll = (content_h - inner.h).max(0.0);
            self.result_page = inner.h;
            self.result_scroll = layout.scroll;
        }

        if let Some(folder) = folder {
            let row = Rect::new(rect.x, folder_y, rect.w, FILES_FOLDER_H);
            if row.w > 8.0 && row.h > 4.0 {
                let hovered = !dimmed && self.is_hovered(row);
                painter.rounded_rect(
                    row,
                    8.0,
                    if hovered {
                        theme.glass_hover
                    } else {
                        theme.glass
                    },
                )?;
                painter.round_rect_stroke(
                    row,
                    8.0,
                    1.0,
                    if dimmed {
                        theme.line
                    } else if hovered {
                        theme.text.with_alpha(52)
                    } else {
                        theme.border
                    },
                )?;
                let (folder_icon, folder_label, folder_text) = if dimmed {
                    (theme.muted_faint, theme.muted_faint, theme.muted)
                } else {
                    (theme.muted, theme.muted, theme.text)
                };
                painter.icon(
                    ICON_FOLDER,
                    Rect::new(row.x + 8.0, row.y, 16.0, row.h),
                    13.0,
                    folder_icon,
                    Align::Left,
                )?;
                let label = i18n::t("tools.panel.folder");
                let trailing = 24.0;
                let label_max = (row.w - 30.0 - trailing - 8.0 - 30.0).max(0.0);
                let label_w = (painter.measure_text(&label, 11.5, 500) + 2.0).min(label_max);
                let fitted_label = fit_text(painter, &label, 11.5, 500, label_w);
                painter.text(
                    &fitted_label,
                    Rect::new(row.x + 30.0, row.y, label_w, row.h),
                    TextStyle::new(11.5, 500, folder_label, Align::Left),
                )?;
                let path_x = row.x + 30.0 + label_w + 8.0;
                let path_w = (row.x + row.w - 10.0 - trailing - path_x).max(0.0);
                if path_w > 4.0 {
                    let fitted_path = fit_text(painter, &folder, 11.5, 500, path_w);
                    painter.text(
                        &fitted_path,
                        Rect::new(path_x, row.y, path_w, row.h),
                        TextStyle::new(11.5, 500, folder_text, Align::Left),
                    )?;
                }
                // Indicador de acción a la derecha: abrir la carpeta.
                painter.icon(
                    ICON_FOLDER_OPEN,
                    Rect::new(row.x + row.w - 26.0, row.y, 16.0, row.h),
                    13.0,
                    folder_icon,
                    Align::Center,
                )?;
                let extra = self.link_targets.len() as u64;
                self.link_targets.push(folder);
                self.register(FOLDER_ID, row, extra);
            }
        }
        Ok(())
    }

    fn draw_color_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &ColorView,
    ) -> Result<()> {
        if rect.w <= 8.0 || rect.h <= 8.0 {
            self.result_max_scroll = 0.0;
            self.result_page = 0.0;
            self.result_scroll = 0.0;
            return Ok(());
        }
        let color = Rgba(view.red, view.green, view.blue, 255);
        let swatch_color = kit::ColorSwatch {
            color,
            label: None,
            hex: None,
            border_needed: false,
        };
        let stacked = rect.w < 260.0;
        let (swatch_rect, hex_rect, info_rect) = if stacked {
            // Muy estrecho: muestra arriba y tabla de valores debajo.
            let block_h = ((rect.h * 0.32).clamp(52.0, 96.0)).min((rect.h - 44.0).max(24.0));
            let swatch_w = (rect.w * 0.58).clamp(64.0, rect.w);
            let swatch_rect = Rect::new(rect.x, rect.y, swatch_w, block_h);
            let hex_rect = Rect::new(
                rect.x + swatch_w + 10.0,
                rect.y + (block_h - 20.0) * 0.5,
                (rect.w - swatch_w - 10.0).max(0.0),
                20.0,
            );
            let info_top = rect.y + block_h + 10.0;
            let info_rect = Rect::new(
                rect.x,
                info_top,
                rect.w,
                (rect.y + rect.h - info_top).max(0.0),
            );
            (swatch_rect, hex_rect, info_rect)
        } else {
            // Muestra grande a la izquierda (con su hex debajo) y tabla a la derecha.
            let gap = if rect.w < 340.0 { 10.0 } else { 16.0 };
            let hex_h = 20.0;
            let avail_h = (rect.h - hex_h - 3.0).max(24.0);
            let max_swatch_w = (rect.w - gap - 150.0).max(72.0);
            let swatch_w = (rect.w * 0.30).clamp(92.0, 156.0).min(max_swatch_w);
            let block_h = avail_h.min(swatch_w * 1.22).max(24.0);
            let swatch_rect = Rect::new(rect.x, rect.y, swatch_w, block_h);
            let hex_rect = Rect::new(rect.x, rect.y + block_h + 3.0, swatch_w, hex_h);
            let info_rect = Rect::new(
                rect.x + swatch_w + gap,
                rect.y,
                (rect.w - swatch_w - gap).max(0.0),
                rect.h,
            );
            (swatch_rect, hex_rect, info_rect)
        };
        kit::draw_color_swatch(painter, theme, swatch_rect, &swatch_color)?;
        if !view.hex.trim().is_empty() && hex_rect.w > 16.0 {
            let fitted = fit_mono_text(painter, &view.hex, 12.0, 600, hex_rect.w);
            painter.text(
                &fitted,
                hex_rect,
                TextStyle::mono(12.0, 600, theme.text, Align::Left),
            )?;
        }
        let hex_label = i18n::t("tools.dev.color.convert.out.hex");
        let rgb_label = i18n::t("tools.dev.color.convert.out.rgb");
        let hsl_label = i18n::t("tools.dev.color.convert.out.hsl");
        let mut rows: Vec<kit::KeyValueRow> = Vec::with_capacity(3 + view.extra.len());
        rows.push(kit::KeyValueRow {
            key: &hex_label,
            value: &view.hex,
            mono: true,
        });
        rows.push(kit::KeyValueRow {
            key: &rgb_label,
            value: &view.rgb,
            mono: true,
        });
        if let Some(hsl) = view.hsl.as_deref().filter(|value| !value.is_empty()) {
            rows.push(kit::KeyValueRow {
                key: &hsl_label,
                value: hsl,
                mono: true,
            });
        }
        for row in &view.extra {
            rows.push(kit::KeyValueRow {
                key: &row.key,
                value: &row.value,
                mono: row.mono,
            });
        }
        let groups = [kit::KeyValueGroup {
            title: "",
            rows: &rows,
        }];
        if info_rect.h <= 4.0 || info_rect.w <= 8.0 {
            self.result_max_scroll = 0.0;
            self.result_page = 0.0;
            self.result_scroll = 0.0;
            return Ok(());
        }
        let layout = kit::draw_key_values(painter, theme, info_rect, &groups, self.result_scroll)?;
        self.result_max_scroll = (layout.content_h - info_rect.h).max(0.0);
        self.result_page = info_rect.h;
        self.result_scroll = kit::clamp_scroll(self.result_scroll, layout.content_h, info_rect.h);
        Ok(())
    }

    fn draw_palette_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        view: &PaletteView,
    ) -> Result<()> {
        let mut grid_rect = rect;
        if let Some(title) = view
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
        {
            draw_section_title(painter, theme, rect.x, rect.y, rect.w, title)?;
            let step = SECTION_TITLE_H + SECTION_TITLE_GAP;
            grid_rect.y += step;
            grid_rect.h = (grid_rect.h - step).max(0.0);
        }
        if view.colors.is_empty() {
            return self.draw_view_empty(painter, theme, grid_rect, kit::GLYPH_FILE);
        }
        let cols = palette_columns(grid_rect.w);
        let grid_h = kit::palette_grid_height(view.colors.len(), grid_rect.w, cols);
        let scroll = kit::clamp_scroll(self.result_scroll, grid_h, grid_rect.h);
        self.result_max_scroll = (grid_h - grid_rect.h).max(0.0);
        self.result_page = grid_rect.h;
        self.result_scroll = scroll;
        if grid_rect.h <= 0.0 || grid_rect.w <= 4.0 {
            return Ok(());
        }
        let samples: Vec<(Rgba, String, f32)> = view
            .colors
            .iter()
            .map(|color| {
                (
                    Rgba(color.rgb[0], color.rgb[1], color.rgb[2], 255),
                    color.hex.clone(),
                    color.percent,
                )
            })
            .collect();
        painter.push_clip(grid_rect);
        kit::draw_palette_grid(
            painter,
            theme,
            Rect::new(grid_rect.x, grid_rect.y - scroll, grid_rect.w, grid_rect.h),
            &samples,
            cols,
        )?;
        painter.pop_clip();
        draw_scroll_thumb(painter, theme, grid_rect, grid_h, scroll)?;
        Ok(())
    }

    /// Estado vacío común de las vistas tipadas sin datos (mismo glifo, título y centrado).
    fn draw_view_empty(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        glyph: &str,
    ) -> Result<()> {
        self.result_max_scroll = 0.0;
        self.result_page = rect.h;
        self.result_scroll = 0.0;
        if rect.w <= 8.0 || rect.h <= 8.0 {
            return Ok(());
        }
        let title = translate_or("tools.panel.no_data", "Sin datos que mostrar");
        let state = kit::EmptyState {
            glyph,
            title: &title,
            description: "",
            action_label: None,
        };
        let _ = kit::draw_empty_state(painter, theme, rect, &state)?;
        Ok(())
    }

    /// Pinta la lista de enlaces a archivos/carpeta de un resultado dentro de `area`.
    #[allow(clippy::too_many_arguments)]
    fn draw_result_links(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        area: Rect,
        output: Option<&ToolOutput>,
        accent: Rgba,
        max_shown: usize,
        dimmed: bool,
    ) -> Result<()> {
        let files: &[PathBuf] = output.map(|item| item.files.as_slice()).unwrap_or(&[]);
        let folder: Option<&PathBuf> = output.and_then(|item| item.folder.as_ref());
        let mut links: Vec<(&'static str, &'static str, String)> = Vec::new();
        for file in files {
            links.push((FILE_ID, ICON_FILE, file.to_string_lossy().into_owned()));
        }
        if let Some(folder) = folder {
            links.push((
                FOLDER_ID,
                ICON_FOLDER,
                folder.to_string_lossy().into_owned(),
            ));
        }
        let total = links.len();
        if total == 0 || area.w <= 0.0 {
            return Ok(());
        }
        let shown = total.min(max_shown);
        let hidden = total.saturating_sub(shown);
        let label = if files.is_empty() && folder.is_some() {
            i18n::t("tools.panel.folder")
        } else {
            i18n::t("tools.panel.files")
        };
        painter.text(
            &label,
            Rect::new(area.x + 2.0, area.y, area.w, 14.0),
            TextStyle::new(10.5, 600, theme.muted, Align::Left),
        )?;
        let mut y = area.y + LINKS_LABEL_H;
        for (id, glyph, target) in links.into_iter().take(shown) {
            let row = Rect::new(area.x, y, area.w, LINK_H);
            let hover = !dimmed && self.is_hovered(row);
            painter.rounded_rect(
                row,
                7.0,
                if hover {
                    theme.glass_hover
                } else {
                    theme.glass
                },
            )?;
            painter.round_rect_stroke(
                row,
                7.0,
                1.0,
                if dimmed {
                    theme.line
                } else if hover {
                    theme.text.with_alpha(52)
                } else {
                    theme.border
                },
            )?;
            let (glyph_color, text_color) = if dimmed {
                (theme.muted_faint, theme.muted)
            } else {
                (accent, theme.text)
            };
            painter.icon(
                glyph,
                Rect::new(row.x + 8.0, row.y, 14.0, row.h),
                12.0,
                glyph_color,
                Align::Left,
            )?;
            let path_w = (row.w - 32.0).max(0.0);
            let fitted = fit_text(painter, &target, 11.5, 500, path_w);
            painter.text(
                &fitted,
                Rect::new(row.x + 26.0, row.y, path_w, row.h),
                TextStyle::new(11.5, 500, text_color, Align::Left),
            )?;
            let extra = self.link_targets.len() as u64;
            self.link_targets.push(target);
            self.register(id, row, extra);
            y += LINK_H + LINK_GAP;
        }
        if hidden > 0 {
            painter.text(
                &format!("+{hidden}"),
                Rect::new(area.x + 2.0, y, area.w, 14.0),
                TextStyle::new(10.5, 500, theme.muted_faint, Align::Left),
            )?;
        }
        Ok(())
    }

    /// Enlaces en una sola fila de fichas para cuerpos bajos: archivo por su nombre y
    /// carpeta como "Abrir carpeta". Conserva las mismas regiones y destinos que la lista.
    fn draw_result_links_compact(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        area: Rect,
        output: Option<&ToolOutput>,
        accent: Rgba,
        dimmed: bool,
    ) -> Result<()> {
        if area.w <= 16.0 || area.h <= 6.0 {
            return Ok(());
        }
        let files: &[PathBuf] = output.map(|item| item.files.as_slice()).unwrap_or(&[]);
        let folder: Option<&PathBuf> = output.and_then(|item| item.folder.as_ref());
        // (region, glifo, texto visible, destino)
        let mut links: Vec<(&'static str, &'static str, String, String)> = Vec::new();
        for file in files {
            let target = file.to_string_lossy().into_owned();
            let label = file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| target.clone());
            links.push((FILE_ID, ICON_FILE, label, target));
        }
        if let Some(folder) = folder {
            let target = folder.to_string_lossy().into_owned();
            let label = translate_or("tools.panel.open_folder", "Abrir carpeta");
            links.push((FOLDER_ID, ICON_FOLDER_OPEN, label, target));
        }
        let total = links.len();
        if total == 0 {
            return Ok(());
        }
        let shown = total.min(MAX_LINKS);
        let hidden = total.saturating_sub(shown);
        let gap = 6.0;
        let hidden_w = if hidden > 0 { 24.0 } else { 0.0 };
        let usable = (area.w - hidden_w - gap * shown.saturating_sub(1) as f32).max(0.0);
        let chip_w = usable / shown as f32;
        let chip_h = area.h.min(COMPACT_LINKS_H);
        let y = area.y + ((area.h - chip_h) * 0.5).max(0.0);
        for (index, (id, glyph, label, target)) in links.into_iter().take(shown).enumerate() {
            let x = area.x + index as f32 * (chip_w + gap);
            let chip = Rect::new(x, y, chip_w, chip_h);
            if chip.w <= 8.0 || chip.h <= 4.0 {
                continue;
            }
            let hover = !dimmed && self.is_hovered(chip);
            painter.rounded_rect(
                chip,
                7.0,
                if hover {
                    theme.glass_hover
                } else {
                    theme.glass
                },
            )?;
            painter.round_rect_stroke(
                chip,
                7.0,
                1.0,
                if dimmed {
                    theme.line
                } else if hover {
                    theme.text.with_alpha(52)
                } else {
                    theme.border
                },
            )?;
            let (glyph_color, text_color) = if dimmed {
                (theme.muted_faint, theme.muted)
            } else {
                (accent, theme.text)
            };
            painter.icon(
                glyph,
                Rect::new(chip.x + 7.0, chip.y, 13.0, chip.h),
                12.0,
                glyph_color,
                Align::Left,
            )?;
            let label_w = (chip.w - 26.0).max(0.0);
            if label_w > 6.0 {
                let fitted = fit_text(painter, &label, 11.5, 500, label_w);
                painter.text(
                    &fitted,
                    Rect::new(chip.x + 23.0, chip.y, label_w, chip.h),
                    TextStyle::new(11.5, 500, text_color, Align::Left),
                )?;
            }
            let extra = self.link_targets.len() as u64;
            self.link_targets.push(target);
            self.register(id, chip, extra);
        }
        if hidden > 0 {
            painter.text(
                &format!("+{hidden}"),
                Rect::new(area.x + area.w - 20.0, area.y, 20.0, area.h),
                TextStyle::new(10.5, 600, theme.muted_faint, Align::Right),
            )?;
        }
        Ok(())
    }

    fn pick_path(&mut self, field_key: &'static str, kind: PickKind) {
        let Some(descriptor) = self.selected_descriptor() else {
            return;
        };
        let Some(field) = descriptor
            .fields
            .iter()
            .find(|field| field.key == field_key)
        else {
            return;
        };
        let title = i18n::t(field.label_key);
        let owned_filters = filters_for_field(field);
        let filters: Vec<(&str, &[&str])> = owned_filters
            .iter()
            .map(|(name, extensions)| (name.as_str(), extensions.as_slice()))
            .collect();
        let owner = self.owner;
        let picked: Option<String> = match kind {
            PickKind::OpenFile => dialog::open_file(owner, &title, &filters)
                .map(|path| path.to_string_lossy().into_owned()),
            PickKind::OpenFiles => {
                let files = dialog::open_files(owner, &title, &filters);
                if files.is_empty() {
                    None
                } else {
                    Some(
                        files
                            .iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                }
            }
            PickKind::Folder => {
                dialog::pick_folder(owner, &title).map(|path| path.to_string_lossy().into_owned())
            }
            PickKind::SaveFile => dialog::save_file(owner, &title, &filters, None)
                .map(|path| path.to_string_lossy().into_owned()),
        };
        if let Some(value) = picked
            && let Some(form) = &mut self.form
        {
            form.set_value(field_key, value);
        }
    }

    pub fn click(&mut self, x: f32, y: f32) -> Option<ToolsAction> {
        self.pointer = (x, y);
        self.pointer_seen = true;
        let hit = self
            .regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied();
        if let Some(region) = hit {
            match region.id {
                SEARCH_ID => {
                    self.search_focused = true;
                    if let Some(form) = &mut self.form {
                        form.click(-1000.0, -1000.0);
                    }
                }
                SEARCH_CLEAR_ID => {
                    self.search.edit.set_text("");
                    self.search_focused = true;
                    self.grid_scroll = 0.0;
                    self.refresh_filtered();
                }
                CHIP_ID => {
                    let index = region.extra as usize;
                    self.category_filter = if index == 0 {
                        None
                    } else {
                        self.categories_present.get(index - 1).copied()
                    };
                    self.grid_scroll = 0.0;
                    self.refresh_filtered();
                }
                ITEM_ID => {
                    if let Some(id) = self.filtered.get(region.extra as usize).copied() {
                        self.open_tool(id);
                    }
                }
                FAV_ID => {
                    let id = match self.selected_id {
                        Some(id) => Some(id),
                        None => self.filtered.get(region.extra as usize).copied(),
                    };
                    if let Some(id) = id {
                        self.toggle_favorite(id);
                    }
                }
                FILTERS_CLEAR_ID => {
                    self.search.edit.set_text("");
                    self.category_filter = None;
                    self.grid_scroll = 0.0;
                    self.refresh_filtered();
                }
                BACK_ID => self.back_to_catalog(),
                EXECUTE_ID => self.execute_selected(),
                PREVIEW_ID => {
                    if let Some(descriptor) = self.selected_descriptor() {
                        let request = match self.form.as_ref() {
                            Some(form) => {
                                preview_request_for(&descriptor, form, &mut self.page_count_cache)
                            }
                            None => None,
                        };
                        self.preview_request = request;
                    }
                }
                KEYPAD_ID => self.press_keypad(region.extra as usize),
                CANCEL_ID => {
                    if self.cancel_supported && self.is_running_view() {
                        self.cancel_requested = true;
                    }
                }
                RAW_TOGGLE_ID => {
                    if self.is_result_view() {
                        self.show_raw = !self.show_raw;
                        self.reset_result_scroll();
                    }
                }
                COPY_ID => {
                    if self.is_result_view()
                        && let Some(text) = self.result_text()
                    {
                        return Some(ToolsAction::Copy(text));
                    }
                }
                OPEN_ID | FILE_ID | FOLDER_ID => {
                    if let Some(target) = self.link_targets.get(region.extra as usize) {
                        return Some(ToolsAction::Open(target.clone()));
                    }
                }
                _ => {}
            }
            return None;
        }

        // Formulario (siempre editable en la vista unica, tambien con resultado visible).
        if self.selected_id.is_some() && self.form_area.contains(x, y) {
            self.search_focused = false;
            let before = self
                .selected_descriptor()
                .and_then(|descriptor| self.current_key(&descriptor));
            let action = self.form.as_mut().and_then(|form| form.click(x, y));
            match action {
                Some(FormAction::PickPath { field, kind }) => self.pick_path(field, kind),
                Some(FormAction::ClearField { field }) => {
                    // El × del campo de ruta: se limpia el valor y la proxima vista lo repinta.
                    if let Some(form) = &mut self.form {
                        form.set_value(field, "");
                    }
                }
                _ => {}
            }
            let after = self
                .selected_descriptor()
                .and_then(|descriptor| self.current_key(&descriptor));
            if before != after {
                self.on_form_changed();
            }
            return None;
        }

        // Clic en zona vacia: quitar foco.
        self.search_focused = false;
        if let Some(form) = &mut self.form {
            form.click(-1000.0, -1000.0);
        }
        None
    }

    fn catalog_key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if !self.search_focused {
            return false;
        }
        if vk == 0x1B {
            // Escape limpia la busqueda o suelta el foco sin cerrar la isla.
            if self.search.edit.is_empty() {
                self.search_focused = false;
            } else {
                self.search.edit.set_text("");
                self.grid_scroll = 0.0;
                self.refresh_filtered();
            }
            return true;
        }
        if vk == 0x0D && !ctrl {
            // Enter abre la primera coincidencia.
            if let Some(id) = self.filtered.first().copied() {
                self.open_tool(id);
            }
            return true;
        }
        let changed = if ctrl {
            match vk {
                0x41 => {
                    self.search.edit.select_all();
                    false
                }
                0x5A => {
                    if shift {
                        self.search.edit.redo()
                    } else {
                        self.search.edit.undo()
                    }
                }
                0x59 => self.search.edit.redo(),
                _ => map_edit_key(vk).is_some_and(|key| self.search.edit.key(key, ctrl, shift)),
            }
        } else {
            map_edit_key(vk).is_some_and(|key| self.search.edit.key(key, ctrl, shift))
        };
        if changed {
            self.grid_scroll = 0.0;
            self.refresh_filtered();
        }
        changed
    }

    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if self.selected_id.is_none() {
            return self.catalog_key(vk, ctrl, shift);
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let before = self.current_key(&descriptor);
        let form_handled = self
            .form
            .as_mut()
            .is_some_and(|form| form.key(vk, ctrl, shift));
        if form_handled {
            let after = self.current_key(&descriptor);
            if before != after {
                self.on_form_changed();
            }
            return true;
        }
        let focused = self.form.as_ref().and_then(|form| form.focused());
        if vk == 0x1B {
            // Escape sin desplegable abierto vuelve al catalogo.
            self.back_to_catalog();
            return true;
        }
        if vk == 0x0D && !ctrl && form_focused_can_submit(&descriptor, focused) {
            self.execute_selected();
            return true;
        }
        if self.is_result_view() {
            match vk {
                0x26 => return self.scroll_result_by(-self.result_line_step()),
                0x28 => return self.scroll_result_by(self.result_line_step()),
                0x21 => return self.scroll_result_by(-self.result_page_step()),
                0x22 => return self.scroll_result_by(self.result_page_step()),
                0x24 => return self.scroll_result_to(0.0),
                0x23 => return self.scroll_result_to(self.result_max_scroll),
                _ => {}
            }
        }
        false
    }

    pub fn char_input(&mut self, ch: char) -> bool {
        if self.search_focused && self.selected_id.is_none() {
            let changed = self.search.edit.insert_char(ch);
            if changed {
                self.grid_scroll = 0.0;
                self.refresh_filtered();
            }
            return changed;
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let before = self.current_key(&descriptor);
        let changed = self.form.as_mut().is_some_and(|form| form.char_input(ch));
        if changed {
            let after = self.current_key(&descriptor);
            if before != after {
                self.on_form_changed();
            }
        }
        changed
    }

    pub fn wheel(&mut self, delta: i32) -> bool {
        let (px, py) = self.pointer;
        if self.selected_id.is_none() {
            if self.sidebar_rect.contains(px, py) {
                return false;
            }
            return self.scroll_catalog(delta);
        }
        if self.form_area.h > 0.0 && self.form_area.contains(px, py) {
            return self
                .form
                .as_mut()
                .is_some_and(|form| form.wheel(delta, self.form_area.h));
        }
        if self.is_result_view() {
            let step = if self.result_is_line_view() {
                (delta as f32 / 120.0 * 3.0).round() * kit::CODE_LINE_H
            } else if self.active_view().is_some() {
                delta as f32 / 120.0 * 60.0
            } else {
                delta as f32 / 120.0 * LINE_H * 3.0
            };
            return self.scroll_result_by(-step);
        }
        if self.form_area.h > 0.0
            && let Some(form) = &mut self.form
        {
            return form.wheel(delta, self.form_area.h);
        }
        false
    }

    fn scroll_catalog(&mut self, delta: i32) -> bool {
        let step = delta as f32 / 120.0 * (CARD_H + CARD_GAP);
        let next = (self.grid_scroll - step).clamp(0.0, self.grid_max_scroll);
        let changed = (next - self.grid_scroll).abs() > f32::EPSILON;
        self.grid_scroll = next;
        changed
    }

    pub fn paste(&mut self, text: &str) -> bool {
        if self.search_focused && self.selected_id.is_none() {
            let changed = self.search.edit.paste(text);
            if changed {
                self.grid_scroll = 0.0;
                self.refresh_filtered();
            }
            return changed;
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let before = self.current_key(&descriptor);
        let changed = self.form.as_mut().is_some_and(|form| form.paste(text));
        if changed {
            let after = self.current_key(&descriptor);
            if before != after {
                self.on_form_changed();
            }
        }
        changed
    }

    pub fn copy(&self) -> Option<String> {
        if self.search_focused && self.selected_id.is_none() {
            return self.search.edit.copy();
        }
        if let Some(form) = &self.form
            && let Some(text) = form.copy()
        {
            return Some(text);
        }
        if self.is_result_view() {
            return self.result_text();
        }
        None
    }
}

/// Hash FNV-1a 64 de la herramienta y todos sus valores: identifica una entrada para no
/// repetir ejecuciones automaticas ni confundir resultados viejos con nuevos.
fn input_key(descriptor: &ToolDescriptor, input: &ToolInput) -> u64 {
    fn push(hash: &mut u64, bytes: &[u8]) {
        for byte in bytes {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    push(&mut hash, descriptor.id.as_bytes());
    for field in descriptor.fields {
        push(&mut hash, field.key.as_bytes());
        push(&mut hash, &[0x1f]);
        push(&mut hash, input.text(field.key).as_bytes());
        push(&mut hash, &[0x1e]);
    }
    hash
}

/// Verdadero si el campo incumple el formulario (obligatorio vacio o valor mal formado).
fn field_invalid(field: &ToolField, value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return field.required;
    }
    match field.kind {
        FieldKind::Number => trimmed
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .is_none(),
        FieldKind::Integer => trimmed.parse::<i64>().is_err(),
        FieldKind::Choice(choices) => !choices.iter().any(|choice| choice.value == trimmed),
        _ => false,
    }
}

/// Validez para pulsar «Ejecutar» (Manual): obligatorios completos y numeros bien formados.
fn manual_form_valid(descriptor: &ToolDescriptor, form: &FormState) -> bool {
    descriptor.fields.iter().all(|field| {
        let value = form.value(field.key).unwrap_or("");
        !field_invalid(field, value)
    })
}

/// Validez para la ejecucion automatica (Live/Instant): ademas exige que la herramienta
/// tenga campos, que no haya rutas vacias y que al menos un campo tenga contenido.
fn auto_form_valid(descriptor: &ToolDescriptor, form: &FormState) -> bool {
    if descriptor.fields.is_empty() {
        return false;
    }
    let mut any_value = false;
    for field in descriptor.fields {
        let value = form.value(field.key).unwrap_or("");
        if field_invalid(field, value) {
            return false;
        }
        let trimmed = value.trim();
        if is_path_field(field.kind) && trimmed.is_empty() {
            return false;
        }
        if !trimmed.is_empty() {
            any_value = true;
        }
    }
    any_value
}

/// Alto natural del formulario (mismo reparto vertical que `FormState`), para reservar
/// solo lo necesario en la vista unica.
fn form_content_height(descriptor: &ToolDescriptor) -> f32 {
    let mut height = FORM_PAD_TOP;
    for field in descriptor.fields {
        height += FORM_LABEL_H;
        if field.hint_key.is_some_and(|key| !key.is_empty()) {
            height += FORM_HINT_H;
        }
        height += match field.kind {
            FieldKind::Multiline => FORM_MULTILINE_H,
            _ => FORM_CONTROL_H,
        } + FORM_FIELD_GAP;
    }
    height + FORM_PAD_BOTTOM
}

/// Orden y filtro del catalogo: favoritos, recientes y el resto; filtra por categoria y
/// por texto en nombre traducido, descripcion o id.
fn filter_catalog(
    descriptors: &[ToolDescriptor],
    favorites: &[String],
    recent: &[String],
    query: &str,
    category: Option<Category>,
    translate: &dyn Fn(&str) -> String,
) -> Vec<&'static str> {
    let mut order: Vec<&'static str> = Vec::new();
    for id in favorites.iter().chain(recent.iter()) {
        if let Some(descriptor) = descriptors.iter().find(|item| item.id == id.as_str())
            && !order.contains(&descriptor.id)
        {
            order.push(descriptor.id);
        }
    }
    for descriptor in descriptors {
        if !order.contains(&descriptor.id) {
            order.push(descriptor.id);
        }
    }
    let query = query.trim().to_lowercase();
    order
        .into_iter()
        .filter(|id| {
            let Some(descriptor) = descriptors.iter().find(|item| item.id == *id) else {
                return false;
            };
            if let Some(wanted) = category
                && !descriptor.categories.contains(&wanted)
            {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            translate(descriptor.name_key)
                .to_lowercase()
                .contains(&query)
                || translate(descriptor.description_key)
                    .to_lowercase()
                    .contains(&query)
                || descriptor.id.to_lowercase().contains(&query)
        })
        .collect()
}

/// Columnas de la cuadricula segun el ancho disponible (1 a 4).
fn grid_columns(width: f32, min_card: f32, gap: f32) -> usize {
    if width <= 0.0 || min_card <= 0.0 || gap < 0.0 {
        return 1;
    }
    (((width + gap) / (min_card + gap)).floor() as usize).clamp(1, 4)
}

/// Filas y desplazamiento maximo de la cuadricula.
fn grid_metrics(count: usize, cols: usize, card_h: f32, gap: f32, view_h: f32) -> (usize, f32) {
    let cols = cols.max(1);
    let rows = count.div_ceil(cols);
    if rows == 0 {
        return (0, 0.0);
    }
    let content = rows as f32 * card_h + rows.saturating_sub(1) as f32 * gap;
    let max_scroll = (content - view_h.max(0.0)).max(0.0);
    (rows, max_scroll)
}

/// Prefijo mas largo de `word` que cabe en `width` (al menos un caracter).
fn split_to_width<'a>(
    word: &'a str,
    width: f32,
    measure: &dyn Fn(&str) -> f32,
) -> (&'a str, &'a str) {
    let mut cut = 0usize;
    for (index, ch) in word.char_indices() {
        let end = index + ch.len_utf8();
        if measure(&word[..end]) <= width {
            cut = end;
        } else {
            break;
        }
    }
    if cut == 0 {
        cut = word.chars().next().map_or(0, char::len_utf8);
    }
    word.split_at(cut)
}

/// Ajusta `text` a `width` en lineas visuales; corta palabras largas y respeta lineas
/// vacias. Devuelve las lineas y si se omitio el resto por superar `max_lines`.
fn wrap_lines(
    text: &str,
    width: f32,
    max_lines: usize,
    measure: &dyn Fn(&str) -> f32,
) -> (Vec<String>, bool) {
    let mut out: Vec<String> = Vec::new();
    if width <= 0.0 || max_lines == 0 {
        return (out, !text.is_empty());
    }
    for raw in text.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut current = String::new();
        for word in line.split(' ') {
            let mut rest = word;
            loop {
                let candidate = if current.is_empty() {
                    rest.to_string()
                } else {
                    format!("{current} {rest}")
                };
                if measure(&candidate) <= width {
                    current = candidate;
                    break;
                }
                if !current.is_empty() {
                    if out.len() >= max_lines {
                        return (out, true);
                    }
                    out.push(std::mem::take(&mut current));
                    continue;
                }
                let (head, tail) = split_to_width(rest, width, measure);
                if out.len() >= max_lines {
                    return (out, true);
                }
                out.push(head.to_string());
                if tail.is_empty() {
                    break;
                }
                rest = tail;
            }
        }
        if !current.is_empty() {
            if out.len() >= max_lines {
                return (out, true);
            }
            out.push(current);
        } else if line.is_empty() {
            if out.len() >= max_lines {
                return (out, true);
            }
            out.push(String::new());
        }
    }
    (out, false)
}

fn category_icon(category: Category) -> &'static str {
    match category {
        Category::Text => ICON_TEXT,
        Category::Dev => ICON_CODE,
        Category::Calc => ICON_CALC,
        Category::Files => ICON_FOLDER,
        Category::Image => ICON_IMAGE,
        Category::Audio => ICON_AUDIO,
        Category::Video => ICON_VIDEO,
        Category::Pdf => ICON_FILE,
        Category::Network => ICON_GLOBE,
        Category::Misc => ICON_MISC,
    }
}

/// Icono de la primera categoria de la herramienta (o la ficha generica).
fn descriptor_icon(descriptor: &ToolDescriptor) -> &'static str {
    descriptor
        .categories
        .first()
        .map_or(ICON_TOOLS, |category| category_icon(*category))
}

/// Color base de una categoria en tema oscuro.
fn category_color(category: Category) -> Rgba {
    CATEGORY_PALETTE
        .iter()
        .find(|(item, _)| *item == category)
        .map_or(Rgba(0xCB, 0xD5, 0xE1, 255), |(_, color)| *color)
}

/// Tinta legible del color: en tema claro lo oscurece ~62 % (conserva el 38 %) y lo deja
/// opaco; en tema oscuro devuelve el color tal cual.
fn ink(color: Rgba, is_light: bool) -> Rgba {
    if is_light {
        Rgba(
            (u16::from(color.0) * 38 / 100) as u8,
            (u16::from(color.1) * 38 / 100) as u8,
            (u16::from(color.2) * 38 / 100) as u8,
            255,
        )
    } else {
        color.with_alpha(255)
    }
}

/// Escala la luminosidad de un color en `percent` % (85, 100 o 115).
fn shade(color: Rgba, percent: u16) -> Rgba {
    let channel = |value: u8| ((u16::from(value) * percent / 100).min(255)) as u8;
    Rgba(
        channel(color.0),
        channel(color.1),
        channel(color.2),
        color.3,
    )
}

/// Hash FNV-1a de 32 bits del id de la herramienta.
fn id_hash(id: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in id.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

/// Variante de luminosidad (0..3) derivada del id: da matiz propio dentro de la categoria.
fn tool_variant(id: &str) -> usize {
    (id_hash(id) % VARIANT_PERCENTS.len() as u32) as usize
}

/// Acento de una categoria ya adaptado al tema.
fn category_accent(category: Category, is_light: bool) -> Rgba {
    ink(category_color(category), is_light)
}

/// Acento de una herramienta: color de su primera categoria con la variante de luminosidad
/// que le toca por id (85/100/115 %) y oscurecido en tema claro.
fn descriptor_accent(descriptor: &ToolDescriptor, is_light: bool) -> Rgba {
    let category = descriptor
        .categories
        .first()
        .copied()
        .unwrap_or(Category::Misc);
    let base = shade(
        category_color(category),
        VARIANT_PERCENTS[tool_variant(descriptor.id)],
    );
    ink(base, is_light)
}

/// Ficha de icono con identidad: fondo del color al 20 %, borde al 35 %, radio 10-11 e
/// icono centrado en el color.
fn draw_badge(
    painter: &mut Painter<'_>,
    rect: Rect,
    glyph: &str,
    color: Rgba,
    glyph_size: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let side = rect.w.min(rect.h);
    let radius = (side * 0.35).clamp(10.0, 11.0).min(side / 2.0);
    painter.rounded_rect(rect, radius, color.with_alpha(BADGE_FILL_ALPHA))?;
    painter.round_rect_stroke(rect, radius, 1.0, color.with_alpha(BADGE_BORDER_ALPHA))?;
    painter.icon(glyph, rect, glyph_size, color, Align::Center)
}

/// Acento pequeno de tarjeta: barra vertical de 3 DIP pegada al borde izquierdo.
fn draw_card_accent(painter: &mut Painter<'_>, card: Rect, accent: Rgba) -> Result<()> {
    let bar = Rect::new(card.x, card.y + 16.0, 3.0, (card.h - 32.0).max(0.0));
    if bar.h >= 8.0 {
        painter.rounded_rect(bar, 1.5, accent.with_alpha(200))?;
    }
    Ok(())
}

/// Herramienta sin campos (overlay, accion directa): estado vacio discreto centrado con
/// su ficha y la descripcion corta; sin panel lateral ni aviso de "sin campos".
fn draw_empty_tool_state(
    painter: &mut Painter<'_>,
    theme: &Theme,
    inner: Rect,
    glyph: &str,
    accent: Rgba,
    description: &str,
) -> Result<()> {
    if inner.w <= 8.0 || inner.h <= 8.0 {
        return Ok(());
    }
    let line_h = 18.0;
    let badge_side = 44.0_f32.min((inner.h - 30.0).max(0.0));
    let text_w = (inner.w - 32.0).max(0.0);
    let max_lines = (((inner.h - badge_side - 22.0) / line_h).floor().max(0.0) as usize).min(2);
    let (mut lines, truncated) = if text_w > 8.0 && max_lines > 0 {
        wrap_lines(description, text_w, max_lines, &|candidate| {
            painter.measure_text(candidate, 13.0, 500)
        })
    } else {
        (Vec::new(), false)
    };
    if truncated && let Some(last) = lines.last_mut() {
        last.push('…');
    }
    let lines_h = lines.len() as f32 * line_h;
    let gap = if lines.is_empty() { 0.0 } else { 10.0 };
    let block_h = badge_side + gap + lines_h;
    let top = inner.y + ((inner.h - block_h) / 2.0).max(0.0);
    if badge_side >= 16.0 {
        let badge = Rect::new(
            inner.x + (inner.w - badge_side) / 2.0,
            top,
            badge_side,
            badge_side,
        );
        draw_badge(painter, badge, glyph, accent, 18.0)?;
    }
    let mut y = top + badge_side + gap;
    for line in &lines {
        painter.text(
            line,
            Rect::new(inner.x + 16.0, y, text_w, line_h),
            TextStyle::new(13.0, 500, theme.muted, Align::Center),
        )?;
        y += line_h;
    }
    Ok(())
}

/// Enter ejecuta salvo en campos multilinea (donde inserta salto de linea).
fn form_focused_can_submit(descriptor: &ToolDescriptor, focused: Option<&str>) -> bool {
    let Some(key) = focused else {
        return false;
    };
    descriptor
        .fields
        .iter()
        .any(|field| field.key == key && !matches!(field.kind, FieldKind::Multiline))
}

/// Boton en forma de pill: primario con el acento y secundario con vidrio y borde.
fn draw_pill(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    primary: bool,
    hovered: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let (fill, color) = if primary {
        (theme.accent, theme.on_accent)
    } else if hovered {
        (theme.glass_hover, theme.text)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !primary {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
    let font = if rect.h < 30.0 { 11.5 } else { 12.5 };
    painter.text(label, rect, TextStyle::new(font, 600, color, Align::Center))
}

/// Estado visual de los botones de accion del resultado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResultButtonKind {
    /// Accion principal: acento solido (abrir archivo o carpeta).
    Primary,
    /// Accion secundaria fantasma: vidrio y borde discretos (copiar).
    Ghost,
    /// Resultado desactualizado o en actualizacion: sin acento y en tono apagado.
    Dimmed,
}

/// Las acciones del resultado anterior se atenuan si esta desactualizado (Manual tras
/// editar) o si hay una actualizacion o ejecucion en curso; "Ejecutar" queda como unica
/// accion primaria.
fn result_actions_dimmed(stale: bool, updating: bool) -> bool {
    stale || updating
}

/// Boton de accion con glifo y etiqueta para la cabecera del resultado.
fn draw_result_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    glyph: &str,
    kind: ResultButtonKind,
    hovered: bool,
) -> Result<()> {
    if rect.w <= 1.0 || rect.h <= 1.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let color = match kind {
        ResultButtonKind::Primary => {
            painter.rounded_rect(rect, radius, theme.accent)?;
            theme.on_accent
        }
        ResultButtonKind::Ghost => {
            let fill = if hovered {
                theme.glass_hover
            } else {
                theme.glass
            };
            painter.rounded_rect(rect, radius, fill)?;
            painter.round_rect_stroke(
                rect,
                radius,
                1.0,
                if hovered {
                    theme.text.with_alpha(64)
                } else {
                    theme.border
                },
            )?;
            theme.text
        }
        ResultButtonKind::Dimmed => {
            painter.rounded_rect(rect, radius, theme.glass)?;
            painter.round_rect_stroke(rect, radius, 1.0, theme.line)?;
            theme.muted_faint
        }
    };
    let label_w = painter.measure_text(label, 11.5, 600);
    let content_w = (RESULT_ICON_W + RESULT_ICON_GAP + label_w).min((rect.w - 22.0).max(0.0));
    let x = rect.x + ((rect.w - content_w) / 2.0).max(6.0);
    if content_w > RESULT_ICON_W + RESULT_ICON_GAP + 8.0 {
        painter.icon(
            glyph,
            Rect::new(x, rect.y, RESULT_ICON_W, rect.h),
            12.0,
            color,
            Align::Left,
        )?;
        let label_x = x + RESULT_ICON_W + RESULT_ICON_GAP;
        let label_space = (rect.x + rect.w - label_x - 8.0).max(0.0);
        let fitted = fit_text(painter, label, 11.5, 600, label_space);
        painter.text(
            &fitted,
            Rect::new(label_x, rect.y, label_space, rect.h),
            TextStyle::new(11.5, 600, color, Align::Left),
        )?;
    } else {
        painter.icon(glyph, rect, 12.0, color, Align::Center)?;
    }
    Ok(())
}

/// Boton compacto solo con icono (Copiar cuando no cabe la etiqueta).
fn draw_result_glyph_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    glyph: &str,
    dimmed: bool,
    hovered: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = (rect.h * 0.3).min(8.0);
    let (fill, stroke, color) = if dimmed {
        (theme.glass, theme.line, theme.muted_faint)
    } else if hovered {
        (theme.glass_hover, theme.text.with_alpha(64), theme.text)
    } else {
        (theme.glass, theme.border, theme.muted)
    };
    painter.rounded_rect(rect, radius, fill)?;
    painter.round_rect_stroke(rect, radius, 1.0, stroke)?;
    painter.icon(glyph, rect, 13.0, color, Align::Center)
}

/// Destino de la accion primaria "Abrir" del resultado: la carpeta de salida si existe
/// (tambien la de la vista `Files`), el archivo si es unico, o la carpeta del primer
/// archivo si son varios. Devuelve la ruta y si es carpeta.
fn primary_open_target(
    output: Option<&ToolOutput>,
    view: Option<&ResultView>,
) -> Option<(String, bool)> {
    let files = output.map(|item| item.files.as_slice()).unwrap_or(&[]);
    let folder = output
        .and_then(|item| item.folder.as_ref())
        .map(|path| path.to_string_lossy().into_owned())
        .or_else(|| match view {
            Some(ResultView::Files(files)) => files
                .folder
                .clone()
                .filter(|folder| !folder.trim().is_empty()),
            _ => None,
        });
    if let Some(folder) = folder {
        return Some((folder, true));
    }
    match files {
        [] => None,
        [single] => Some((single.to_string_lossy().into_owned(), false)),
        [first, ..] => {
            let first = first.to_string_lossy().into_owned();
            match Path::new(&first)
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                Some(parent) => Some((parent.to_string_lossy().into_owned(), true)),
                None => Some((first, false)),
            }
        }
    }
}

/// Tema para campos de texto dentro de tarjetas de vidrio: relleno opaco derivado del
/// vidrio fuerte sobre la ventana para tapar el borde de foco pintado debajo.
fn glass_field_theme(theme: &Theme) -> Theme {
    let base = theme.window;
    let top = theme.glass_strong;
    let a = u32::from(top.3);
    let inv = 255 - a;
    let opaque = Rgba(
        ((u32::from(top.0) * a + u32::from(base.0) * inv) / 255) as u8,
        ((u32::from(top.1) * a + u32::from(base.1) * inv) / 255) as u8,
        ((u32::from(top.2) * a + u32::from(base.2) * inv) / 255) as u8,
        255,
    );
    let mut derived = *theme;
    derived.card = opaque;
    derived.track = theme.glass;
    derived
}

/// Tema sin caja para el campo de busqueda: la pinta el panel dentro de su propia pill,
/// asi que solo se conservan texto, placeholder y cursor.
fn bare_field_theme(theme: &Theme) -> Theme {
    let mut derived = *theme;
    derived.card = Rgba::TRANSPARENT;
    derived.line = Rgba::TRANSPARENT;
    derived.accent = Rgba::TRANSPARENT;
    derived
}

fn load_recent(path: &Path) -> Vec<String> {
    storage::load_or_recover::<Vec<String>>(path).data
}

/// Verdadero para los campos de ruta que se rellenan con la ruta soltada.
fn is_path_field(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::File(_) | FieldKind::Files(_) | FieldKind::Folder | FieldKind::SaveFile(_)
    )
}

/// Elige el campo donde cargar el contenido de un archivo soltado cuando la herramienta no
/// tiene campos de ruta: el primer `Multiline` (formateadores, conversores y herramientas
/// de texto lo usan para el contenido) o, si no hay, el primer `Text` que no sea una clave
/// auxiliar de [`AUXILIARY_TEXT_KEYS`] (por ejemplo el color de `dev.color.convert`).
/// Devuelve `None` si la herramienta tiene campos de ruta o no tiene campo de contenido.
fn content_field(descriptor: &ToolDescriptor) -> Option<ToolField> {
    if descriptor
        .fields
        .iter()
        .any(|field| is_path_field(field.kind))
    {
        return None;
    }
    if let Some(field) = descriptor
        .fields
        .iter()
        .find(|field| matches!(field.kind, FieldKind::Multiline))
    {
        return Some(*field);
    }
    descriptor.fields.iter().copied().find(|field| {
        matches!(field.kind, FieldKind::Text) && !AUXILIARY_TEXT_KEYS.contains(&field.key)
    })
}

/// Verdadero si dos rutas de Windows apuntan al mismo archivo ignorando mayúsculas y el
/// tipo de barra (`/` o `\`); se usa para no duplicar rutas al soltar archivos.
fn same_path(a: &str, b: &str) -> bool {
    fn normalizada(path: &str) -> String {
        path.trim().replace('/', "\\").to_lowercase()
    }
    normalizada(a) == normalizada(b)
}

/// Lee `path` como texto para cargarlo en un campo al soltar el archivo.
///
/// - Rechaza carpetas, archivos mayores que `max_bytes` (comprobado antes y durante la
///   lectura), archivos ilegibles y binarios (un byte NUL en los primeros
///   [`DROPPED_BINARY_PROBE`] bytes).
/// - Un BOM UTF-16 LE/BE indica texto UTF-16 y se decodifica con `from_utf16_lossy`
///   (admite archivos con NUL propios de UTF-16).
/// - El BOM UTF-8 se descarta; el resto se decodifica como UTF-8 estricto y, si falla, con
///   `from_utf8_lossy`. No se normalizan saltos de linea ni se recorta el contenido.
fn read_dropped_text(path: &str, max_bytes: u64) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return None;
    }
    let mut data = Vec::new();
    file.by_ref()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 > max_bytes {
        return None;
    }
    if data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) {
        let little_endian = data[0] == 0xFF;
        let units: Vec<u16> = data[2..]
            .chunks_exact(2)
            .map(|pair| {
                if little_endian {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            })
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if data[..data.len().min(DROPPED_BINARY_PROBE)].contains(&0) {
        return None;
    }
    let bytes = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&data);
    Some(match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    })
}

fn filters_for_field(field: &ToolField) -> Vec<(String, Vec<&'static str>)> {
    let filters = match field.kind {
        FieldKind::File(filters) | FieldKind::Files(filters) | FieldKind::SaveFile(filters) => {
            filters
        }
        FieldKind::Folder => &[] as &[dux_contracts::tool::FileFilter],
        _ => return Vec::new(),
    };
    filters
        .iter()
        .map(|filter| (i18n::t(filter.name_key), filter.extensions.to_vec()))
        .collect()
}

fn map_edit_key(vk: u32) -> Option<Key> {
    Some(match vk {
        0x08 => Key::Backspace,
        0x2E => Key::Delete,
        0x25 => Key::Left,
        0x27 => Key::Right,
        0x26 => Key::Up,
        0x28 => Key::Down,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x0D => Key::Enter,
        _ => return None,
    })
}

/// Campo del formulario que aporta el archivo para la vista previa y su ruta: primero
/// `file`, luego `video` (para `video.add_audio`) y, si no hay, el primer archivo no vacío
/// de `files` (que puede ser `Files` o un `Multiline` con una ruta por línea). Con `files`
/// se previsualiza el primer archivo, salvo `pdf.merge` que abre la vista de unión con
/// todas las rutas (ver [`preview_merge_files`]).
fn preview_source(form: &FormState) -> Option<&str> {
    for key in ["file", "video"] {
        if let Some(value) = form
            .value(key)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return Some(value);
        }
    }
    form.value("files")?
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
}

/// Tipo de vista previa visual según la extensión del archivo elegido. Los PDF solo se
/// abren en herramientas de PDF y en `image.pdf_extract` (entrada PDF); SVG, DOCX, TXT,
/// Markdown y demás formatos sin visor devuelven `None`.
fn preview_kind_for(descriptor: &ToolDescriptor, path: &str) -> Option<PreviewKind> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" => Some(PreviewKind::Video),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "aif" | "aiff" => {
            Some(PreviewKind::Audio)
        }
        "pdf" if descriptor.id.starts_with("pdf.") || descriptor.id == "image.pdf_extract" => {
            Some(PreviewKind::Pdf)
        }
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" => {
            Some(PreviewKind::Image)
        }
        _ => None,
    }
}

/// Fecha de modificación de `path` en nanosegundos desde la época UNIX (`None` si no se
/// puede leer, por ejemplo si el archivo no existe).
fn file_mtime_nanos(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|duration| u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX))
}

/// Recuento de páginas PDF cacheado por ruta y fecha de modificación: mientras el archivo
/// no cambie no se vuelve a cargar el motor PDF.
fn cached_pdf_page_count(cache: &mut PageCountCache, path: &Path) -> Option<usize> {
    let mtime = file_mtime_nanos(path);
    cache.page_count(path, mtime, |candidate| {
        dux_preview::pdf_page_count(candidate).ok()
    })
}

/// Petición de vista previa para la herramienta abierta, si tiene un archivo elegido y
/// admite vista previa visual. Las herramientas de recorte/organización llevan sus
/// valores actuales como `initial` y siempre se abren editables (sin campos, el rango es
/// el archivo completo o el recorte es la imagen entera); el resto abre solo como visor
/// (`PreviewValues::None`).
fn preview_request_for(
    descriptor: &ToolDescriptor,
    form: &FormState,
    cache: &mut PageCountCache,
) -> Option<PreviewRequest> {
    // Unir PDF abre la vista de unión con todas las rutas del campo `files`; con menos de
    // dos archivos no se ofrece la vista previa.
    if descriptor.id == "pdf.merge" {
        let files = preview_merge_files(form);
        if files.len() < 2 {
            return None;
        }
        let kind = preview_kind_for(descriptor, &files[0])?;
        if kind != PreviewKind::Pdf {
            return None;
        }
        return Some(PreviewRequest {
            kind: PreviewKind::PdfMerge,
            path: PathBuf::from(&files[0]),
            title: i18n::t(descriptor.name_key),
            initial: PreviewValues::PdfMergeFiles { files },
        });
    }
    let file = preview_source(form)?;
    let kind = preview_kind_for(descriptor, file)?;
    let path = PathBuf::from(file);
    let initial = match kind {
        PreviewKind::Image => {
            if descriptor.id == "image.crop" {
                let value = |key: &str| {
                    form.value(key)
                        .map(str::trim)
                        .and_then(|text| text.parse::<u32>().ok())
                };
                match (value("x"), value("y"), value("width"), value("height")) {
                    (Some(x), Some(y), Some(width), Some(height)) if width > 0 && height > 0 => {
                        PreviewValues::ImageCrop {
                            x,
                            y,
                            width,
                            height,
                        }
                    }
                    // Sin medidas completas se abre igualmente editable sobre la imagen
                    // entera, para que el recorte visual no dependa de rellenar el formulario.
                    _ => dux_preview::image_dimensions(&path)
                        .map(|(width, height)| PreviewValues::ImageCrop {
                            x: 0,
                            y: 0,
                            width,
                            height,
                        })
                        .unwrap_or(PreviewValues::None),
                }
            } else {
                PreviewValues::None
            }
        }
        PreviewKind::Video | PreviewKind::Audio => match descriptor.id {
            "video.trim" | "video.to_gif" | "audio.trim" => {
                // Siempre editable: con los campos vacíos el rango es el archivo completo
                // (`end_ms = 0` equivale a la duración en la ventana).
                let start_ms = form.value("start").and_then(parse_preview_ms).unwrap_or(0);
                let end_ms = form.value("end").and_then(parse_preview_ms).unwrap_or(0);
                PreviewValues::TimeRange { start_ms, end_ms }
            }
            _ => PreviewValues::None,
        },
        PreviewKind::Pdf => match descriptor.id {
            "pdf.extract_pages" | "pdf.remove_pages" | "pdf.reorder_pages" => {
                let total = cached_pdf_page_count(cache, &path)?;
                if total == 0 {
                    return None;
                }
                let pages: Vec<usize> = match descriptor.id {
                    "pdf.extract_pages" => {
                        let selected =
                            parse_preview_pages(form.value("pages").unwrap_or(""), total);
                        if selected.is_empty() {
                            (0..total).collect()
                        } else {
                            selected
                        }
                    }
                    "pdf.remove_pages" => {
                        let removed = parse_preview_pages(form.value("pages").unwrap_or(""), total);
                        (0..total)
                            .filter(|index| !removed.contains(index))
                            .collect()
                    }
                    _ => {
                        let order = parse_preview_pages(form.value("order").unwrap_or(""), total);
                        if order.len() == total {
                            order
                        } else {
                            (0..total).collect()
                        }
                    }
                };
                PreviewValues::PdfPages { pages }
            }
            _ => PreviewValues::None,
        },
        PreviewKind::PdfMerge => PreviewValues::None,
    };
    Some(PreviewRequest {
        kind,
        path,
        title: i18n::t(descriptor.name_key),
        initial,
    })
}

/// Rutas no vacías del campo `files` para la vista de unión de PDF (recortadas, en orden).
fn preview_merge_files(form: &FormState) -> Vec<String> {
    form.value("files")
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Convierte el texto de un campo de tiempo (`HH:MM:SS.mmm`, `MM:SS` o segundos) a ms.
fn parse_preview_ms(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    dux_tools::media::ffmpeg::parse_time(raw)
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| (seconds * 1000.0).round() as u64)
}

/// Formatea milisegundos como `HH:MM:SS.mmm` (mismo formato que usan las herramientas).
fn format_preview_time(ms: u64) -> String {
    dux_tools::media::ffmpeg::format_time(ms as f64 / 1000.0)
}

/// Interpreta una selección de páginas 1-based (`1,3-5`) dentro de `total`; devuelve
/// índices 0-based en el orden indicado y sin duplicados.
fn parse_preview_pages(text: &str, total: usize) -> Vec<usize> {
    let mut pages: Vec<usize> = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (from, to) = match part.split_once('-') {
            Some((left, right)) => (
                left.trim().parse::<usize>().ok(),
                right.trim().parse::<usize>().ok(),
            ),
            None => {
                let number = part.parse::<usize>().ok();
                (number, number)
            }
        };
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        if from == 0 || to == 0 || from > total || to > total {
            continue;
        }
        let (low, high) = if from <= to { (from, to) } else { (to, from) };
        for page in low..=high {
            let index = page - 1;
            if !pages.contains(&index) {
                pages.push(index);
            }
        }
    }
    pages
}

/// Formatea páginas 0-based como lista 1-based con rangos consecutivos (`1-3, 5`).
fn format_pages(pages: &[usize]) -> String {
    let mut sorted: Vec<usize> = pages.iter().map(|index| index + 1).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut index = 0;
    while index < sorted.len() {
        let start = sorted[index];
        let mut end = start;
        while index + 1 < sorted.len() && sorted[index + 1] == end + 1 {
            index += 1;
            end = sorted[index];
        }
        if end > start {
            parts.push(format!("{start}-{end}"));
        } else {
            parts.push(start.to_string());
        }
        index += 1;
    }
    parts.join(", ")
}

/// Formatea un orden de páginas 0-based como lista 1-based en el mismo orden (`3, 1, 2`).
fn format_order(pages: &[usize]) -> String {
    pages
        .iter()
        .map(|index| (index + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn translate_or(key: &str, fallback: &str) -> String {
    let text = i18n::t(key);
    if text == key {
        fallback.to_string()
    } else {
        text
    }
}

/// Alto de la lista de enlaces a archivos/carpeta (etiqueta, filas visibles y "+N").
fn result_links_height(total: usize, max_shown: usize) -> f32 {
    if total == 0 {
        return 0.0;
    }
    let shown = total.min(max_shown);
    let hidden = total.saturating_sub(shown);
    LINKS_LABEL_H
        + shown as f32 * LINK_H
        + shown.saturating_sub(1) as f32 * LINK_GAP
        + if hidden > 0 { LINK_GAP + 14.0 } else { 0.0 }
}

/// Fondo superior del medidor de velocidad para un valor en Mbps: 100/300/600/1000/2500
/// hasta 2500; después el siguiente múltiplo de 1000 (hasta 10 000) o de 5000.
fn speed_gauge_max(mbps: f32) -> f32 {
    let value = if mbps.is_finite() { mbps.max(0.0) } else { 0.0 };
    if value <= 100.0 {
        100.0
    } else if value <= 300.0 {
        300.0
    } else if value <= 600.0 {
        600.0
    } else if value <= 1000.0 {
        1000.0
    } else if value <= 2500.0 {
        2500.0
    } else if value <= 10_000.0 {
        ((value / 1000.0).ceil() * 1000.0).max(3000.0)
    } else {
        (value / 5000.0).ceil() * 5000.0
    }
}

/// Valores no finitos o negativos cuentan como cero (mismo criterio que el resumen).
fn non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Posiciones (en coordenadas locales del cuerpo, origen 0,0) de la vista de velocidad.
/// `download` y `upload` son las areas de los medidores de bajada y subida.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SpeedLayout {
    download: Rect,
    upload: Rect,
    latency: Rect,
    server: Option<Rect>,
    content_h: f32,
    /// `true` si los dos medidores van lado a lado (ancho suficiente).
    side_by_side: bool,
}

/// Layout puro del test de velocidad: dos medidores lado a lado si hay >= 340 DIP y
/// tarjetas KPI compactas debajo (latencia y servidor); en anchos menores los medidores
/// se apilan. El alto disponible agranda la fila de medidores hasta `SPEED_GAUGE_MAX_H`.
fn speed_test_layout(view: &SpeedTestView, width: f32, height: f32) -> SpeedLayout {
    let width = if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    };
    let height = if height.is_finite() {
        height.max(0.0)
    } else {
        0.0
    };
    if width <= 0.0 {
        return SpeedLayout::default();
    }
    let has_server = view
        .server
        .as_deref()
        .is_some_and(|server| !server.trim().is_empty());
    if width >= SPEED_SIDE_MIN {
        let col_w = ((width - SPEED_GAP) / 2.0).max(0.0);
        let kpi_side = has_server && width >= SPEED_KPI_SIDE_MIN;
        let kpi_h = if has_server {
            if kpi_side {
                SPEED_KPI_H
            } else {
                SPEED_KPI_H * 2.0 + SPEED_KPI_GAP
            }
        } else {
            SPEED_KPI_H
        };
        let ideal = (width * 0.28).clamp(SPEED_GAUGE_MIN_H, SPEED_GAUGE_MAX_H);
        let gauge_h = if height > 0.0 {
            (height - SPEED_ROW_GAP - kpi_h).clamp(SPEED_GAUGE_MIN_H, SPEED_GAUGE_MAX_H)
        } else {
            ideal
        };
        let kpi_y = gauge_h + SPEED_ROW_GAP;
        let (latency, server) = if kpi_side {
            let card_w = ((width - SPEED_GAP) / 2.0).max(0.0);
            (
                Rect::new(0.0, kpi_y, card_w, SPEED_KPI_H),
                Some(Rect::new(card_w + SPEED_GAP, kpi_y, card_w, SPEED_KPI_H)),
            )
        } else if has_server {
            (
                Rect::new(0.0, kpi_y, width, SPEED_KPI_H),
                Some(Rect::new(
                    0.0,
                    kpi_y + SPEED_KPI_H + SPEED_KPI_GAP,
                    width,
                    SPEED_KPI_H,
                )),
            )
        } else {
            (Rect::new(0.0, kpi_y, width, SPEED_KPI_H), None)
        };
        let content_h = if has_server && !kpi_side {
            kpi_y + SPEED_KPI_H * 2.0 + SPEED_KPI_GAP
        } else {
            kpi_y + SPEED_KPI_H
        };
        SpeedLayout {
            download: Rect::new(0.0, 0.0, col_w, gauge_h),
            upload: Rect::new(col_w + SPEED_GAP, 0.0, col_w, gauge_h),
            latency,
            server,
            content_h,
            side_by_side: true,
        }
    } else {
        let stack_h = (width * SPEED_STACK_FRAC).clamp(SPEED_STACK_MIN_H, SPEED_STACK_MAX_H);
        let upload_y = stack_h + SPEED_ROW_GAP;
        let kpi_y = upload_y + stack_h + SPEED_ROW_GAP;
        let latency = Rect::new(0.0, kpi_y, width, SPEED_KPI_H);
        let server = has_server
            .then(|| Rect::new(0.0, kpi_y + SPEED_KPI_H + SPEED_KPI_GAP, width, SPEED_KPI_H));
        let content_h = kpi_y
            + SPEED_KPI_H
            + if has_server {
                SPEED_KPI_H + SPEED_KPI_GAP
            } else {
                0.0
            };
        SpeedLayout {
            download: Rect::new(0.0, 0.0, width, stack_h),
            upload: Rect::new(0.0, upload_y, width, stack_h),
            latency,
            server,
            content_h,
            side_by_side: false,
        }
    }
}

/// Tarjeta KPI colocada por `stats_layout`: índice en `StatsView::items`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct StatSlot {
    index: usize,
    rect: Rect,
    /// El slot héroe se pinta grande (no compacto).
    hero: bool,
}

/// Resultado del layout de tarjetas KPI en coordenadas locales.
#[derive(Clone, Debug, Default, PartialEq)]
struct StatsLayout {
    slots: Vec<StatSlot>,
    content_h: f32,
}

/// Columnas de la rejilla de tarjetas compactas para un ancho: 1 si < 320 DIP y hasta
/// 4 columnas con un mínimo de 132 DIP por tarjeta más 8 de separación.
fn stats_columns(width: f32) -> usize {
    if !width.is_finite() || width < STATS_WIDE_MIN {
        return 1;
    }
    let cols = ((width + STATS_GAP) / (STATS_MIN_COMPACT_W + STATS_GAP)).floor() as usize;
    cols.clamp(1, STATS_MAX_COLS)
}

/// Layout puro de `Stats`: si hay un item `hero` (o uno solo) ocupa una fila completa y
/// el resto va en rejilla de tarjetas compactas; si no, rejilla uniforme. En anchos
/// menores de 480 DIP las alturas se reducen (héroe 74, tarjeta 58) para que el héroe y
/// la primera fila quepan en el cuerpo típico de 648×324; en anchos mayores son 90 y 66.
fn stats_layout(view: &StatsView, width: f32) -> StatsLayout {
    let width = if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    };
    let items = &view.items;
    if items.is_empty() || width <= 0.0 {
        return StatsLayout::default();
    }
    let (hero_h, card_h) = if width < STATS_COMPACT_BREAK {
        (STATS_HERO_H_SMALL, STATS_CARD_H_SMALL)
    } else {
        (STATS_HERO_H, STATS_CARD_H)
    };
    let hero_index = if items.len() == 1 {
        Some(0)
    } else {
        items.iter().position(|item| item.hero)
    };
    let mut slots = Vec::with_capacity(items.len());
    let content_h;
    if let Some(hero) = hero_index {
        slots.push(StatSlot {
            index: hero,
            rect: Rect::new(0.0, 0.0, width, hero_h),
            hero: true,
        });
        let mut y = hero_h;
        let rest: Vec<usize> = (0..items.len()).filter(|&index| index != hero).collect();
        if !rest.is_empty() {
            y += STATS_GAP;
            let cols = stats_columns(width).min(rest.len()).max(1);
            let rows = rest.len().div_ceil(cols);
            let card_w = ((width - STATS_GAP * (cols as f32 - 1.0)) / cols as f32).max(0.0);
            for (position, &index) in rest.iter().enumerate() {
                let row = position / cols;
                let col = position % cols;
                slots.push(StatSlot {
                    index,
                    rect: Rect::new(
                        col as f32 * (card_w + STATS_GAP),
                        y + row as f32 * (card_h + STATS_GAP),
                        card_w,
                        card_h,
                    ),
                    hero: false,
                });
            }
            y += rows as f32 * card_h + rows.saturating_sub(1) as f32 * STATS_GAP;
        }
        content_h = y;
    } else {
        let cols = stats_columns(width).min(items.len()).max(1);
        let rows = items.len().div_ceil(cols);
        let card_w = ((width - STATS_GAP * (cols as f32 - 1.0)) / cols as f32).max(0.0);
        for index in 0..items.len() {
            let row = index / cols;
            let col = index % cols;
            slots.push(StatSlot {
                index,
                rect: Rect::new(
                    col as f32 * (card_w + STATS_GAP),
                    row as f32 * (card_h + STATS_GAP),
                    card_w,
                    card_h,
                ),
                hero: false,
            });
        }
        content_h = rows as f32 * card_h + rows.saturating_sub(1) as f32 * STATS_GAP;
    }
    StatsLayout { slots, content_h }
}

/// Color de la barra `index` de la paleta pastel local, oscurecido en tema claro.
fn chart_color(index: usize, theme: &Theme) -> Rgba {
    let color = CHART_PALETTE[index % CHART_PALETTE.len()];
    if theme.is_light {
        ink(color, true)
    } else {
        color
    }
}

/// Título de sección sobre una vista (mayúsculas 10.5/600 atenuado, como las etiquetas).
fn draw_section_title(
    painter: &mut Painter<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    title: &str,
) -> Result<()> {
    if width <= 0.0 {
        return Ok(());
    }
    let fitted = fit_text(painter, &title.to_uppercase(), 10.5, 600, width);
    painter.text(
        &fitted,
        Rect::new(x, y, width, SECTION_TITLE_H),
        TextStyle::new(10.5, 600, theme.muted, Align::Left),
    )
}

/// Geometria del medidor semicircular de velocidad (arco de 220°).
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpeedGaugeGeometry {
    center: (f32, f32),
    radius: f32,
    thickness: f32,
}

/// Angulo inicial (160°) y recorrido (220°) del medidor, como el del kit.
const SPEED_GAUGE_START: f32 = 160.0;
const SPEED_GAUGE_SWEEP: f32 = 220.0;

/// Calcula centro, radio y grosor del medidor dentro de `rect`; `None` si no cabe.
fn speed_gauge_geometry(rect: Rect) -> Option<SpeedGaugeGeometry> {
    if !rect.w.is_finite() || !rect.h.is_finite() || rect.w < 24.0 || rect.h < 24.0 {
        return None;
    }
    const PAD: f32 = 2.0;
    const MARKS_H: f32 = 14.0;
    let thickness = (rect.h * 0.085).clamp(7.0, 11.0);
    let radius_w = (rect.w - PAD * 2.0 - thickness) / 2.0;
    let radius_h = (rect.h - PAD * 2.0 - thickness - MARKS_H) / 1.342;
    let radius = radius_w.min(radius_h);
    if !radius.is_finite() || radius < 12.0 {
        return None;
    }
    let block_h = PAD * 2.0 + thickness + 1.342 * radius + MARKS_H;
    let top = rect.y + ((rect.h - block_h) * 0.5).max(0.0);
    let center = (rect.x + rect.w / 2.0, top + PAD + thickness / 2.0 + radius);
    Some(SpeedGaugeGeometry {
        center,
        radius,
        thickness,
    })
}

/// Medidor semicircular con pista, arco de progreso, marcas 0 y maximo, cifra heroe,
/// unidad "Mbps" debajo y etiqueta (Bajada/Subida) en la abertura inferior.
fn draw_speed_gauge(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    value: f32,
    max: f32,
    label: &str,
    color: Rgba,
) -> Result<()> {
    let Some(SpeedGaugeGeometry {
        center,
        radius,
        thickness,
    }) = speed_gauge_geometry(rect)
    else {
        return Ok(());
    };
    let fraction = kit::gauge_sweep(value, 0.0, max);
    painter.arc(
        center,
        radius,
        SPEED_GAUGE_START,
        SPEED_GAUGE_SWEEP,
        thickness,
        theme.track,
    )?;
    if fraction > 0.0 {
        painter.arc(
            center,
            radius,
            SPEED_GAUGE_START,
            SPEED_GAUGE_SWEEP * fraction,
            thickness,
            color,
        )?;
    }

    // Marcas 0 y maximo bajo los extremos del arco.
    let start = arc_point(center, radius, SPEED_GAUGE_START);
    let end = arc_point(center, radius, SPEED_GAUGE_START + SPEED_GAUGE_SWEEP);
    let mark_w = (rect.w * 0.3).clamp(24.0, 42.0);
    let mark_y = start.1.max(end.1) + thickness / 2.0 + 2.0;
    let mark_style = TextStyle::new(10.5, 500, theme.muted_faint, Align::Center);
    let mark_min_x = (start.0 - mark_w / 2.0).clamp(rect.x, (rect.x + rect.w - mark_w).max(rect.x));
    let mark_max_x = (end.0 - mark_w / 2.0).clamp(rect.x, (rect.x + rect.w - mark_w).max(rect.x));
    let min_text = fit_text(painter, &kit::gauge_value_text(0.0), 10.5, 500, mark_w);
    let max_text = fit_text(painter, &kit::gauge_value_text(max), 10.5, 500, mark_w);
    painter.text(
        &min_text,
        Rect::new(mark_min_x, mark_y, mark_w, 12.0),
        mark_style,
    )?;
    painter.text(
        &max_text,
        Rect::new(mark_max_x, mark_y, mark_w, 12.0),
        mark_style,
    )?;

    // Cifra heroe, unidad y etiqueta apiladas dentro del arco.
    let value_size = (radius * 0.5).clamp(20.0, 34.0);
    let unit_size = if radius < 56.0 { 10.5 } else { 11.5 };
    let label_size = if radius < 56.0 { 11.5 } else { 12.5 };
    let value_cy = center.1 - radius * 0.30;
    let value_max = (radius * 1.55).max(0.0);
    let value_text = fit_text(
        painter,
        &kit::gauge_value_text(value),
        value_size,
        700,
        value_max,
    );
    let value_h = value_size + 8.0;
    painter.text(
        &value_text,
        Rect::new(
            center.0 - radius,
            value_cy - value_h / 2.0,
            radius * 2.0,
            value_h,
        ),
        TextStyle::new(value_size, 700, theme.text, Align::Center),
    )?;

    let unit_y = value_cy + value_size * 0.5 + 1.0;
    let unit_max = (radius * 1.2).max(0.0);
    let unit_text = fit_text(painter, "Mbps", unit_size, 500, unit_max);
    painter.text(
        &unit_text,
        Rect::new(center.0 - radius, unit_y, radius * 2.0, 14.0),
        TextStyle::new(unit_size, 500, theme.muted, Align::Center),
    )?;

    if !label.is_empty() {
        let label_y = unit_y + 15.0;
        let label_max = (radius * 1.35).max(0.0);
        let label_text = fit_text(painter, label, label_size, 600, label_max);
        painter.text(
            &label_text,
            Rect::new(center.0 - radius, label_y, radius * 2.0, 16.0),
            TextStyle::new(label_size, 600, theme.muted, Align::Center),
        )?;
    }
    Ok(())
}

/// Tarjeta KPI compacta del test de velocidad: icono, etiqueta atenuada y valor con
/// unidad opcional en una sola linea (Latencia / Servidor).
fn draw_speed_kpi(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    glyph: &str,
    label: &str,
    value: &str,
    unit: Option<&str>,
) -> Result<()> {
    if rect.w <= 8.0 || rect.h <= 4.0 {
        return Ok(());
    }
    painter.rounded_rect(rect, 10.0, theme.card)?;
    painter.round_rect_stroke(rect, 10.0, 1.0, theme.border)?;
    let pad = 10.0_f32.min(rect.w * 0.08);
    let icon_w = 14.0;
    painter.icon(
        glyph,
        Rect::new(rect.x + pad, rect.y, icon_w, rect.h),
        12.0,
        theme.muted,
        Align::Left,
    )?;
    let label_x = rect.x + pad + icon_w + 6.0;
    let inner_w = (rect.x + rect.w - pad - label_x).max(0.0);
    if inner_w <= 8.0 {
        return Ok(());
    }
    let label_max = (inner_w * 0.42).max(0.0);
    let label_text = fit_text(painter, label, 11.0, 600, label_max);
    let label_w = painter.measure_text(&label_text, 11.0, 600).min(label_max);
    painter.text(
        &label_text,
        Rect::new(label_x, rect.y, label_w, rect.h),
        TextStyle::new(11.0, 600, theme.muted, Align::Left),
    )?;

    let value_x = label_x + label_w + 8.0;
    let right = rect.x + rect.w - pad;
    let unit_text = unit.unwrap_or("");
    let unit_gap = if unit_text.is_empty() { 0.0 } else { 4.0 };
    let unit_w = if unit_text.is_empty() {
        0.0
    } else {
        painter.measure_text(unit_text, 11.0, 500) + unit_gap
    };
    let value_max = (right - value_x - unit_w).max(0.0);
    if value_max <= 4.0 {
        return Ok(());
    }
    let value_text = fit_text(painter, value, 13.0, 600, value_max);
    let value_w = painter.measure_text(&value_text, 13.0, 600).min(value_max);
    painter.text(
        &value_text,
        Rect::new(value_x, rect.y, value_w.max(1.0), rect.h),
        TextStyle::new(13.0, 600, theme.text, Align::Left),
    )?;
    if !unit_text.is_empty() {
        let unit_x = value_x + value_w + unit_gap;
        let unit_max = (right - unit_x).max(0.0);
        if unit_max > 4.0 {
            let fitted_unit = fit_text(painter, unit_text, 11.0, 500, unit_max);
            painter.text(
                &fitted_unit,
                Rect::new(unit_x, rect.y, unit_max, rect.h),
                TextStyle::new(11.0, 500, theme.muted, Align::Left),
            )?;
        }
    }
    Ok(())
}

/// Columnas de la rejilla de paleta según el ancho disponible: cada muestra necesita
/// ~98 DIP (hex mono + porcentaje + márgenes) para no truncar etiquetas; entre 2 y 6.
fn palette_columns(width: f32) -> usize {
    if !width.is_finite() {
        return 2;
    }
    let cols = ((width + 8.0) / 98.0).floor() as usize;
    cols.clamp(2, 6)
}

/// Anchos preferentes de cada columna de tabla según su contenido medido (título y
/// celdas), con un mínimo legible y un tope para que las columnas cortas no roben ancho.
fn table_column_weights(painter: &Painter<'_>, view: &TableView) -> Vec<f32> {
    view.columns
        .iter()
        .enumerate()
        .map(|(index, title)| {
            let mono = view.mono_columns.contains(&index);
            let numeric = column_is_numeric(view, index);
            let mut width = painter.measure_text(&title.to_uppercase(), 10.0, 600);
            for row in &view.rows {
                let Some(cell) = row
                    .get(index)
                    .map(String::as_str)
                    .filter(|cell| !cell.is_empty())
                else {
                    continue;
                };
                let measured = if mono {
                    painter.measure_text_mono(cell, 11.5, 600)
                } else {
                    painter.measure_text(cell, 12.0, if numeric { 600 } else { 500 })
                };
                width = width.max(measured);
            }
            (width + 24.0).clamp(56.0, 260.0)
        })
        .collect()
}

/// Verdadero si todas las celdas no vacías de la columna son valores numéricos (o
/// magnitudes con unidad) y al menos hay una; entonces la columna se alinea a la derecha.
fn column_is_numeric(view: &TableView, index: usize) -> bool {
    let mut seen = false;
    for row in &view.rows {
        let Some(cell) = row.get(index) else {
            continue;
        };
        let cell = cell.trim();
        if cell.is_empty() {
            continue;
        }
        if !looks_numeric(cell) {
            return false;
        }
        seen = true;
    }
    seen
}

/// Número, porcentaje, signo, separadores, fecha/hora o magnitud con unidad corta
/// (KB, MB, ms, %, ×...). Rechaza texto con letras ajenas a unidades.
fn looks_numeric(text: &str) -> bool {
    let mut has_digit = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            has_digit = true;
            continue;
        }
        if ch.is_whitespace() {
            continue;
        }
        if matches!(
            ch,
            '+' | '-'
                | '−'
                | '–'
                | '.'
                | ','
                | '%'
                | '/'
                | ':'
                | '×'
                | 'x'
                | 'X'
                | '°'
                | '$'
                | '€'
                | '£'
        ) {
            continue;
        }
        if ch.is_ascii_alphabetic()
            && matches!(
                ch.to_ascii_lowercase(),
                'k' | 'm' | 'g' | 't' | 'b' | 's' | 'h' | 'u' | 'n' | 'p'
            )
        {
            continue;
        }
        return false;
    }
    has_digit
}

/// Parte el detalle de un archivo ("1,84 MB · PNG") en `(detalle, tamaño)`: el tamaño
/// va a la derecha de la fila y el resto debajo del nombre. Sin `·` deja todo igual.
fn split_file_detail(detail: &str) -> (&str, Option<&str>) {
    let trimmed = detail.trim();
    if trimmed.is_empty() {
        return ("", None);
    }
    if let Some((size, rest)) = detail.split_once('·') {
        let size = size.trim();
        let rest = rest.trim();
        if !size.is_empty() && !rest.is_empty() {
            return (rest, Some(size));
        }
    }
    (detail, None)
}

/// Barra de scroll fina en el borde derecho de `rect` para las vistas que no la pintan
/// en el kit (Stats y Palette). Mismo aspecto que la del texto plano.
fn draw_scroll_thumb(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    content_h: f32,
    scroll: f32,
) -> Result<()> {
    if rect.h <= 0.0 || rect.w <= 8.0 || content_h <= rect.h || !content_h.is_finite() {
        return Ok(());
    }
    let track_h = rect.h;
    let thumb = (track_h * track_h / content_h).clamp(24.0_f32.min(track_h), track_h);
    let max = content_h - rect.h;
    let ratio = if max > 0.0 {
        (scroll / max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let y = rect.y + (track_h - thumb) * ratio;
    painter.rounded_rect(
        Rect::new(rect.x + rect.w - 5.5, y, 3.5, thumb),
        1.75,
        theme.muted.with_alpha(110),
    )
}

/// Recorta `text` con `…` al final midiendo en monoespaciada.
fn fit_mono_text(
    painter: &Painter<'_>,
    text: &str,
    size: f32,
    weight: u16,
    max_width: f32,
) -> String {
    if max_width <= 0.0 || painter.measure_text_mono(text, size, weight) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text_mono(&candidate, size, weight) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted: String = chars[..low].iter().collect();
    fitted.push('…');
    fitted
}

fn fit_text(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text(&candidate, size, weight) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted: String = chars[..low].iter().collect();
    fitted.push('…');
    fitted
}

#[cfg(test)]
#[path = "../tests/unit/tools_panel_tests.rs"]
mod tests;

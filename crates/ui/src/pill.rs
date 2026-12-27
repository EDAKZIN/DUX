//! Shell de la isla y contenido de Inicio y Tareas en curso.
//!
//! [`draw_shell`] pinta el vidrio de la isla, el título del apartado activo, la fila de
//! pestañas de iconos y los botones de ajustes y colapsar, y devuelve el área de contenido
//! donde la app dibuja el panel activo. [`draw_home`] y [`draw_running`] dibujan dentro de
//! esa área en coordenadas locales (0, 0); la app las llama dentro de
//! `Painter::with_translate`.
//!
//! La isla no guarda estado: la app rellena las vistas con textos ya traducidos y llama
//! a las funciones de dibujo; las regiones se consultan con el `HitMap`.

use windows::core::Result;

use crate::accents::ModuleAccent;
use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::{Rgba, Theme};
use crate::widgets;

/// Región que alterna entre pill cerrada y expandida (solo en Collapsed y Slim).
pub const TOGGLE: &str = "toggle";
/// Pestaña de la fila superior; su región lleva el índice en [`TABS`] como `extra`.
pub const TAB: &str = "tab";
/// Botón de ajustes de la cabecera de la isla.
pub const SETTINGS: &str = "settings";
/// Botón "Ver tareas" de la tarjeta activa de Inicio.
pub const VIEW_TASKS: &str = "home.tasks";
/// Botón de cancelar una tarea; su región lleva el id de la tarea en `extra`.
pub const TASK_CANCEL: &str = "task.cancel";
/// Botón "Cancelar todas" de la pestaña Tareas.
pub const CANCEL_ALL: &str = "task.cancel_all";
/// Acceso rápido "Buscar" del estado "Todo al día" de Inicio.
pub const HOME_GO_SEARCH: &str = "home.search";
/// Acceso rápido "Herramientas" del estado "Todo al día" de Inicio.
pub const HOME_GO_TOOLS: &str = "home.tools";
/// Pista discreta de Inicio cuando todos los bloques están ocultos: abre Ajustes → Inicio.
pub const HOME_GO_SETTINGS: &str = "home.settings";
/// Botón "Limpiar" de la sección Recientes de Tareas.
pub const RECENT_CLEAR: &str = "task.recent_clear";

// Glifos de Segoe Fluent Icons / Segoe MDL2 Assets.
const ICON_SETTINGS: &str = "\u{E713}";
const ICON_CLOSE: &str = "\u{E711}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_INFO: &str = "\u{E946}";
const ICON_RIGHT: &str = "\u{E76C}";
const ICON_SEARCH: &str = "\u{E721}";
const ICON_TOOLS: &str = "\u{E90F}";
const ICON_TASK: &str = "\u{E8FD}";

/// Margen horizontal del área de contenido bajo la cabecera.
pub const CONTENT_X: f32 = 16.0;
/// Borde superior del área de contenido bajo la cabecera.
pub const CONTENT_Y: f32 = 64.0;

// Fila superior del título del apartado activo.
const TITLE_Y: f32 = 4.0;
const TITLE_H: f32 = 18.0;
const TITLE_SIZE: f32 = 11.5;
const TITLE_WEIGHT: u16 = 600;
/// Deslizamiento vertical del título cuando la animación aún no termina.
const TITLE_SLIDE: f32 = 3.0;

// Fila de pestañas de la cabecera.
const ROW_Y: f32 = 24.0;
const ROW_H: f32 = 34.0;
const SIDE_LEFT: f32 = 44.0;
/// Margen reservado a la derecha: botón de ajustes (46) más 2 de holgura.
const SIDE_RIGHT: f32 = 48.0;
const TAB_STEP_MAX: f32 = 32.0;
const TAB_BOX_W: f32 = 24.0;
const TAB_BOX_H: f32 = 24.0;
const TAB_BOX_Y: f32 = 25.0;
const TAB_BOX_R: f32 = 9.0;
const TAB_ICON_Y: f32 = 24.0;
const TAB_ICON_H: f32 = 26.0;
const TAB_ICON_SIZE: f32 = 15.0;
const TAB_DOT: f32 = 4.0;
const TAB_DOT_Y: f32 = 53.0;
const TAB_ACTIVE_ALPHA: u8 = 46;
const BUTTON_SIZE: f32 = 32.0;
const BUTTON_Y: f32 = 24.0;
const BUTTON_R: f32 = 10.0;
const BUTTON_RIGHT: f32 = 14.0;

// Contenido local de Inicio: cabecera, resumen del sistema, clima/eventos y tarea.
const HOME_HEADER_H: f32 = 18.0;
/// Aire entre la cabecera (saludo y fecha) y el primer bloque visible.
const HOME_HEADER_GAP: f32 = 15.0;
/// Separación entre bloques de Inicio.
const HOME_BLOCK_GAP: f32 = 12.0;
const HOME_SUMMARY_LABEL_H: f32 = 11.0;
/// Separación entre el rótulo del resumen y la tira de indicadores.
const HOME_SUMMARY_LABEL_GAP: f32 = 2.0;
const HOME_TILE_H: f32 = 54.0;
const HOME_TILE_GAP: f32 = 6.0;
/// Alto total del bloque de resumen: rótulo + separación + indicadores.
const HOME_SUMMARY_H: f32 = HOME_SUMMARY_LABEL_H + HOME_SUMMARY_LABEL_GAP + HOME_TILE_H;
const HOME_MID_H: f32 = 56.0;
const HOME_TASK_H: f32 = 58.0;
const HOME_CARD_GAP: f32 = 6.0;
const HOME_WEATHER_W: f32 = 132.0;
const HOME_TILE_LABEL_SIZE: f32 = 9.5;
const HOME_TILE_VALUE_SIZE: f32 = 17.0;
const HOME_TILE_NOTE_SIZE: f32 = 8.5;
const HOME_NET_SIZE: f32 = 11.0;
/// Filas de eventos próximos que caben en la tarjeta de Inicio.
const HOME_EVENT_ROWS: usize = 2;
const HOME_EVENT_ROW_H: f32 = 16.0;

// Contenido local de Tareas en curso (activas y recientes con scroll común).
const CARD_H: f32 = 54.0;
const CARD_GAP: f32 = 5.0;
const RUN_HEADER_H: f32 = 26.0;
const RUN_LIST_Y: f32 = 32.0;
const RUN_RECENT_HEADER_H: f32 = 24.0;
const RUN_RECENT_ROW_H: f32 = 32.0;
const RUN_SECTION_GAP: f32 = 6.0;
const RUN_BOTTOM_PAD: f32 = 4.0;
const RUN_SCROLLBAR_W: f32 = 3.0;
const RUN_SCROLLBAR_RESERVED: f32 = 8.0;
/// Avance de la lista de Tareas con una muesca de rueda o una flecha.
pub const RUNNING_SCROLL_STEP: f32 = 54.0;

/// Tamaño mínimo de la isla por pestaña.
const MIN_TAB_WIDTH: f32 = 460.0;
const MIN_TAB_HEIGHT: f32 = 278.0;
/// Radio de la isla expandida.
const TAB_RADIUS: f32 = 28.0;
/// Cota superior (ancho, alto) en DIPs de cualquier forma de la isla: la app la usa para
/// reservar una sola vez la superficie del overlay y no recrearla entre morphs.
pub const MAX_WIDTH_DIP: f32 = 700.0;
pub const MAX_HEIGHT_DIP: f32 = 398.0;

/// Pestañas de la isla en el orden de la fila superior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabId {
    Home,
    Running,
    Tools,
    Notes,
    Calendar,
    Search,
    Music,
    Performance,
    Downloads,
    ScreenTime,
    Ports,
    Extras,
}

/// Orden de las pestañas en la fila de iconos.
pub const TABS: &[TabId] = &[
    TabId::Home,
    TabId::Running,
    TabId::Tools,
    TabId::Notes,
    TabId::Calendar,
    TabId::Search,
    TabId::Music,
    TabId::Performance,
    TabId::Downloads,
    TabId::ScreenTime,
    TabId::Ports,
    TabId::Extras,
];

/// Pestañas visibles con las desactivadas en Ajustes: Inicio siempre está y el resto
/// conserva el orden de [`TABS`]. `disabled` usa las claves de [`TabId::key`].
pub fn visible_tabs(disabled: &[String]) -> Vec<TabId> {
    TABS.iter()
        .copied()
        .filter(|tab| *tab == TabId::Home || !disabled.iter().any(|key| key == tab.key()))
        .collect()
}

impl TabId {
    /// Clave estable de la pestaña para la configuración y Ajustes.
    pub const fn key(self) -> &'static str {
        match self {
            TabId::Home => "home",
            TabId::Running => "running",
            TabId::Tools => "tools",
            TabId::Notes => "notes",
            TabId::Calendar => "calendar",
            TabId::Search => "search",
            TabId::Music => "music",
            TabId::Performance => "performance",
            TabId::Downloads => "downloads",
            TabId::ScreenTime => "screentime",
            TabId::Ports => "ports",
            TabId::Extras => "extras",
        }
    }

    /// Glifo Segoe Fluent Icons / MDL2 de la pestaña.
    pub const fn glyph(self) -> &'static str {
        match self {
            TabId::Home => "\u{E80F}",
            TabId::Running => "\u{E8FD}",
            TabId::Tools => "\u{E90F}",
            TabId::Notes => "\u{E70B}",
            TabId::Calendar => "\u{E787}",
            TabId::Search => "\u{E721}",
            TabId::Music => "\u{E8D6}",
            TabId::Performance => "\u{E9D2}",
            TabId::Downloads => "\u{E896}",
            TabId::ScreenTime => "\u{E916}",
            TabId::Ports => "\u{E774}",
            TabId::Extras => "\u{E71D}",
        }
    }

    /// Acento del módulo en la paleta de acentos.
    pub const fn accent_kind(self) -> ModuleAccent {
        match self {
            TabId::Home => ModuleAccent::Home,
            TabId::Running => ModuleAccent::Running,
            TabId::Tools => ModuleAccent::Tools,
            TabId::Notes => ModuleAccent::Notes,
            TabId::Calendar => ModuleAccent::Calendar,
            TabId::Search => ModuleAccent::Search,
            TabId::Music => ModuleAccent::Music,
            TabId::Performance => ModuleAccent::Performance,
            TabId::Downloads => ModuleAccent::Downloads,
            TabId::ScreenTime => ModuleAccent::ScreenTime,
            TabId::Ports => ModuleAccent::Ports,
            TabId::Extras => ModuleAccent::Extras,
        }
    }

    /// Color de acento de la pestaña para tema oscuro o claro.
    pub const fn accent(self, is_light: bool) -> Rgba {
        crate::accents::module_accent(self.accent_kind(), is_light)
    }

    /// Tamaño de la isla (ancho, alto) en DIPs cuando la pestaña está activa.
    pub const fn size(self) -> (f32, f32) {
        match self {
            // Inicio creció para dar más aire entre la cabecera y el primer bloque.
            TabId::Home => (460.0, 312.0),
            TabId::Running => (480.0, 298.0),
            TabId::Tools => (680.0, 398.0),
            TabId::Notes => (620.0, 338.0),
            TabId::Calendar => (700.0, 398.0),
            TabId::Search => (560.0, 318.0),
            TabId::Music => (600.0, 278.0),
            TabId::Performance => (660.0, 398.0),
            TabId::Downloads => (660.0, 378.0),
            TabId::ScreenTime => (560.0, 318.0),
            TabId::Ports => (640.0, 358.0),
            TabId::Extras => (660.0, 398.0),
        }
    }
}

/// Tamaño y radio de la isla o pill en DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Shape {
    pub const fn new(width: f32, height: f32, radius: f32) -> Self {
        Self {
            width,
            height,
            radius,
        }
    }

    pub const COLLAPSED: Self = Self {
        width: 150.0,
        height: 34.0,
        radius: 17.0,
    };
    /// Tamaño de compatibilidad para `--snapshot` y tests; el shell usa [`Shape::for_tab`].
    pub const EXPANDED: Self = Self {
        width: 380.0,
        height: 250.0,
        radius: 28.0,
    };
    /// Pill pequeña y translúcida: único modo cerrado de la isla.
    pub const SLIM: Self = Self {
        width: 96.0,
        height: 24.0,
        radius: 12.0,
    };
    /// Muesca que cuelga del borde superior en pantalla completa (sin regiones).
    pub const NOTCH: Self = Self {
        width: 84.0,
        height: 10.0,
        radius: 6.0,
    };
    /// Tamaño de la isla para la pestaña: ancho y alto de la tabla, radio 28,
    /// con mínimo 460×278.
    pub fn for_tab(tab: TabId) -> Self {
        let (width, height) = tab.size();
        Self {
            width: width.max(MIN_TAB_WIDTH),
            height: height.max(MIN_TAB_HEIGHT),
            radius: TAB_RADIUS,
        }
    }

    /// Interpolación lineal componente a componente; `t` se limita a 0..=1.
    pub fn lerp(from: Self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            width: from.width + (to.width - from.width) * t,
            height: from.height + (to.height - from.height) * t,
            radius: from.radius + (to.radius - from.radius) * t,
        }
    }

    /// Radio efectivo sin pasar de media anchura ni media altura.
    pub fn corner_radius(&self) -> f32 {
        self.radius.min(self.width / 2.0).min(self.height / 2.0)
    }
}

/// Qué contenido dibuja [`draw`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Collapsed,
    Expanded,
    Slim,
    Notch,
}

/// Pestaña de la vista de contenido integrada para `draw` y `--snapshot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Tasks,
}

impl Tab {
    /// Equivalente en la fila de pestañas del shell.
    pub const fn tab_id(self) -> TabId {
        match self {
            Tab::Home => TabId::Home,
            Tab::Tasks => TabId::Running,
        }
    }
}

/// Tarea en curso tal como la muestra la isla.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskItem {
    /// Id de la tarea (se devuelve como `extra` en la región `TASK_CANCEL`).
    pub id: u64,
    pub title: String,
    /// Fracción 0..=1 o `None` si el avance es indeterminado.
    pub fraction: Option<f32>,
    /// Mensaje de estado opcional.
    pub message: Option<String>,
}

/// Valor ya formateado de un indicador del resumen del sistema de Inicio.
#[derive(Clone, Debug, PartialEq)]
pub enum TileValue {
    /// Porcentaje con mini barra y nota opcional (CPU, Memoria, Disco, GPU).
    Percent {
        text: String,
        fraction: Option<f32>,
        note: Option<String>,
        missing: bool,
    },
    /// Tasa sin barra (disco en E/S cuando el proveedor no da porcentaje de uso).
    Rate { text: String, missing: bool },
    /// Red: velocidades ya formateadas sin flecha; `None` si no hay dato.
    Net {
        down: Option<String>,
        up: Option<String>,
    },
}

/// Indicador del resumen del sistema en Inicio (etiqueta corta y valor formateado).
#[derive(Clone, Debug, PartialEq)]
pub struct SummaryTile {
    pub label: String,
    pub value: TileValue,
}

/// Clima compacto de Inicio; solo se muestra si Varios lo tiene activo y con datos.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherItem {
    /// Temperatura ya formateada ("23°").
    pub temp: String,
    pub city: String,
    pub condition: String,
}

/// Próximo evento de Calendario para Inicio.
#[derive(Clone, Debug, PartialEq)]
pub struct EventItem {
    pub title: String,
    /// Momento relativo ya formateado ("Hoy 18:00", "Mañana 09:30", "lun 10:00").
    pub when: String,
}

/// Estado de un trabajo reciente de la sesión.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecentStatus {
    Finished,
    Failed,
    Cancelled,
}

/// Trabajo terminado de la sesión que se muestra en la sección Recientes de Tareas.
#[derive(Clone, Debug, PartialEq)]
pub struct RecentItem {
    pub id: u64,
    pub title: String,
    pub status: RecentStatus,
    /// Hora corta ya formateada ("12:34").
    pub time: String,
    /// Detalle corto opcional (resumen, error o estado).
    pub detail: Option<String>,
}

/// Medidas de la lista de Tareas (activas y recientes) para el scroll.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunningLayout {
    pub viewport_y: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub max_scroll: f32,
}

/// Textos ya traducidos que la app pasa a la isla.
#[derive(Clone, Copy, Debug)]
pub struct Texts<'a> {
    /// Etiqueta de la pestaña Inicio ("Inicio").
    pub home: &'a str,
    /// Etiqueta de la pestaña Tareas ("Tareas").
    pub tasks: &'a str,
    /// Texto cuando no hay tareas ("No hay tareas en curso").
    pub no_tasks: &'a str,
    /// Frase de apoyo del estado "Todo al día" de Inicio.
    pub all_done_hint: &'a str,
    /// Etiqueta del botón "Ver tareas" de la pestaña Inicio.
    pub view_tasks: &'a str,
    /// Etiqueta del botón para cancelar todas ("Cancelar todas").
    pub cancel_all: &'a str,
    /// Resumen de tareas activas ya formateado ("2 tareas activas").
    pub active_tasks: &'a str,
    /// Resumen de la cabecera de Tareas ("2 en curso", "0 en curso").
    pub running_now: &'a str,
    /// Título de la sección de trabajos terminados ("Recientes").
    pub recent: &'a str,
    /// Botón para vaciar la sección de recientes ("Limpiar").
    pub clear: &'a str,
    /// Estado vacío de Inicio ("Todo al día").
    pub all_done: &'a str,
    /// Acceso rápido del estado vacío de Inicio ("Buscar").
    pub go_search: &'a str,
    /// Acceso rápido del estado vacío de Inicio ("Herramientas").
    pub go_tools: &'a str,
    /// Rótulo del resumen del sistema ("Resumen del sistema").
    pub summary: &'a str,
    /// Rótulo de la tarjeta de eventos ("Próximos eventos").
    pub events: &'a str,
    /// Texto cuando no hay eventos futuros ("Sin eventos próximos").
    pub no_events: &'a str,
    /// Ayuda del estado vacío de Tareas.
    pub running_hint: &'a str,
    /// Título del estado discreto de Inicio sin bloques ("Inicio sin bloques").
    pub empty_title: &'a str,
    /// Pista de Ajustes del estado discreto de Inicio sin bloques.
    pub empty_hint: &'a str,
    /// Botón de la pista de Ajustes ("Abrir Ajustes").
    pub open_settings: &'a str,
}

/// Datos de un fotograma para [`draw`], [`draw_home`] y [`draw_running`].
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// Hora formateada según la configuración.
    pub clock: &'a str,
    /// Fecha corta ("lun 24 dic") que acompaña a la hora en la pill cerrada.
    pub date: &'a str,
    /// Pestaña activa en la vista de compatibilidad (`draw`).
    pub tab: Tab,
    /// Tareas activas, de la más reciente a la más antigua; la primera es la que
    /// resume la pill cerrada.
    pub tasks: &'a [TaskItem],
    /// Aviso interno que sustituye a la hora en Collapsed/Slim y a la cabecera de Inicio.
    pub toast: Option<&'a str>,
    /// Fase 0..=1 para las barras indeterminadas.
    pub phase: f32,
    /// Fracción suavizada 0..=1 de la primera tarea para la barra cerrada; `None`
    /// usa la fracción cruda de la tarea (indeterminada si tampoco la tiene).
    pub bar_progress: Option<f32>,
    pub texts: Texts<'a>,
    /// Saludo de Inicio según la hora ("Buenos días").
    pub greeting: &'a str,
    /// Fecha larga de Inicio ("viernes, 26 de diciembre").
    pub long_date: &'a str,
    /// Cinco indicadores del resumen del sistema (CPU, memoria, disco, red y GPU).
    pub summary: &'a [SummaryTile],
    /// Clima compacto si Varios lo tiene activo y con datos.
    pub weather: Option<&'a WeatherItem>,
    /// Próximos eventos de Calendario (los más cercanos primero).
    pub events: &'a [EventItem],
    /// Trabajos recientes de la sesión (el más nuevo primero).
    pub recent: &'a [RecentItem],
    /// Desplazamiento vertical de la lista de Tareas en DIPs.
    pub running_scroll: f32,
    /// Bloques activos de Inicio (Ajustes → Inicio); los ocultos no ocupan espacio.
    pub show_summary: bool,
    pub show_weather: bool,
    pub show_events: bool,
    pub show_tasks: bool,
}

/// Estado visual de la cabecera del shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellView<'a> {
    /// Pestaña activa.
    pub active: TabId,
    /// Pestaña bajo el puntero (hover), si la hay.
    pub hover: Option<TabId>,
    /// Título del apartado activo, ya traducido.
    pub title: &'a str,
    /// Progreso 0..=1 de la animación de entrada del título.
    pub title_anim: f32,
    /// Pestañas visibles en la fila (las activas en Ajustes); por defecto [`TABS`].
    pub tabs: &'a [TabId],
    /// Nivel de hover 0..=1 por pestaña (índice en [`TABS`]) y, al final, el botón de
    /// ajustes. Vacío usa el hover binario de `hover` y sin resaltado en el botón.
    pub hover_levels: &'a [f32],
}

impl<'a> ShellView<'a> {
    pub const fn new(active: TabId) -> Self {
        Self {
            active,
            hover: None,
            title: "",
            title_anim: 1.0,
            tabs: TABS,
            hover_levels: &[],
        }
    }
}

/// Opacidad 0..=255 del título para un progreso 0..=1; valores no finitos se tratan como 1.
fn title_alpha(anim: f32) -> u8 {
    let anim = if anim.is_finite() {
        anim.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (anim * 255.0).round() as u8
}

/// Rect del título centrado en la fila superior; al entrar baja hasta 3 DIP.
fn title_rect(shape_width: f32, anim: f32) -> Rect {
    let anim = if anim.is_finite() {
        anim.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let x = CONTENT_X.min(shape_width / 2.0);
    let w = (shape_width - x * 2.0).max(0.0);
    Rect::new(x, TITLE_Y + (1.0 - anim) * TITLE_SLIDE, w, TITLE_H)
}

/// Devuelve `(x_inicial, paso)` de la fila de `count` pestañas visibles. La fila se centra
/// en el espacio libre entre el margen izquierdo (44) y el reservado a los botones (88).
fn tab_row(shape_width: f32, count: usize) -> (f32, f32) {
    let count = count.max(1) as f32;
    let free = (shape_width - SIDE_LEFT - SIDE_RIGHT).max(0.0);
    let step = (free / count).min(TAB_STEP_MAX);
    let start = SIDE_LEFT + (free - step * count).max(0.0) / 2.0;
    (start, step)
}

/// Área de contenido de la isla debajo de la cabecera.
fn content_area(shape: Shape) -> Rect {
    Rect::new(
        CONTENT_X,
        CONTENT_Y,
        (shape.width - CONTENT_X * 2.0).max(0.0),
        (shape.height - CONTENT_Y - 10.0).max(0.0),
    )
}

/// La forma reducida (`SLIM`) usa el vidrio más apagado.
fn is_slim(shape: Shape) -> bool {
    shape.width <= Shape::SLIM.width + 1.0 && shape.height <= Shape::SLIM.height + 1.0
}

/// Fondo de vidrio: borde de 1 DIP, degradado vertical y brillo superior.
fn draw_island_glass(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    dim: bool,
) -> Result<()> {
    if shape.width <= 0.0 || shape.height <= 0.0 {
        return Ok(());
    }
    let bounds = Rect::new(0.0, 0.0, shape.width, shape.height);
    let radius = shape.corner_radius();
    let (top, bottom, border) = if dim {
        (
            theme.surface_top.with_alpha(150),
            theme.surface_bottom.with_alpha(136),
            theme
                .border
                .with_alpha(theme.border.3.saturating_sub(14).max(18)),
        )
    } else {
        (theme.surface_top, theme.surface_bottom, theme.border)
    };
    painter.rounded_rect(bounds, radius, border)?;
    let inset = 1.0_f32
        .min(radius)
        .min(shape.width / 2.0)
        .min(shape.height / 2.0);
    let inner = Rect::new(
        inset,
        inset,
        (shape.width - inset * 2.0).max(0.0),
        (shape.height - inset * 2.0).max(0.0),
    );
    if inner.w > 0.0 && inner.h > 0.0 {
        let inner_radius = (radius - inset).max(0.0);
        painter.linear_gradient(inner, inner_radius, &[(0.0, top), (1.0, bottom)])?;
        widgets::sheen(painter, inner, inner_radius)?;
    }
    Ok(())
}

/// Dibuja la cabecera completa de la isla (vidrio, título del apartado, pestañas y
/// botones) y devuelve el área de contenido del panel activo, en coordenadas de la isla.
///
/// La app dibuja el panel con `push_clip(area)` y
/// `with_translate(area.x, area.y, ...)`; las regiones registradas dentro quedan en
/// coordenadas de la isla.
pub fn draw_shell(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &ShellView<'_>,
) -> Result<Rect> {
    draw_island_glass(painter, theme, shape, is_slim(shape))?;
    draw_title(painter, theme, shape, view)?;
    draw_tab_row(painter, theme, shape, view)?;
    let settings_hover = view
        .hover_levels
        .get(TABS.len())
        .copied()
        .filter(|level| level.is_finite())
        .map(|level| level.clamp(0.0, 1.0))
        .unwrap_or(0.0);
    draw_buttons(painter, theme, shape, settings_hover)?;
    Ok(content_area(shape))
}

/// Título del apartado activo en la fila superior; aparece con opacidad y un leve
/// deslizamiento según `title_anim`. No registra región.
fn draw_title(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &ShellView<'_>,
) -> Result<()> {
    let text = view.title.trim();
    let alpha = title_alpha(view.title_anim);
    if text.is_empty() || alpha == 0 {
        return Ok(());
    }
    let rect = title_rect(shape.width, view.title_anim);
    if rect.w <= 0.0 {
        return Ok(());
    }
    let fitted = fit_text(painter, text, TITLE_SIZE, TITLE_WEIGHT, rect.w);
    painter.text(
        &fitted,
        rect,
        TextStyle::new(
            TITLE_SIZE,
            TITLE_WEIGHT,
            theme.text.with_alpha(alpha),
            Align::Center,
        ),
    )
}

fn draw_tab_row(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &ShellView<'_>,
) -> Result<()> {
    let (start_x, step) = tab_row(shape.width, view.tabs.len());
    if step <= 0.0 {
        return Ok(());
    }
    for (slot, tab) in view.tabs.iter().enumerate() {
        let x = start_x + step * slot as f32;
        let cell = Rect::new(x, ROW_Y, step, ROW_H);
        let active = *tab == view.active;
        let accent = tab.accent(theme.is_light);
        // La región lleva el índice de la pestaña en TABS (estable aunque haya ocultas).
        let index = TABS
            .iter()
            .position(|candidate| candidate == tab)
            .unwrap_or(slot);
        let hovered = view.hover == Some(*tab);
        let level = view
            .hover_levels
            .get(index)
            .copied()
            .filter(|level| level.is_finite())
            .map(|level| level.clamp(0.0, 1.0))
            .unwrap_or(if hovered { 1.0 } else { 0.0 });
        let box_w = TAB_BOX_W.min(step);
        let bx = x + (step - box_w) / 2.0;
        let icon_rect = Rect::new(x, TAB_ICON_Y, step, TAB_ICON_H);
        if active {
            painter.rounded_rect(
                Rect::new(bx, TAB_BOX_Y, box_w, TAB_BOX_H),
                TAB_BOX_R,
                accent.with_alpha(TAB_ACTIVE_ALPHA),
            )?;
            let glyph_color = accent.lerp(theme.text, level);
            painter.icon(
                tab.glyph(),
                icon_rect,
                TAB_ICON_SIZE,
                glyph_color,
                Align::Center,
            )?;
            painter.rounded_rect(
                Rect::new(x + (step - TAB_DOT) / 2.0, TAB_DOT_Y, TAB_DOT, TAB_DOT),
                TAB_DOT / 2.0,
                accent,
            )?;
        } else {
            if level > 0.001 {
                let alpha = (theme.glass_hover.3 as f32 * level)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                painter.rounded_rect(
                    Rect::new(bx, TAB_BOX_Y, box_w, TAB_BOX_H),
                    TAB_BOX_R,
                    theme.glass_hover.with_alpha(alpha),
                )?;
            }
            let glyph_color = theme.muted.lerp(theme.text, level);
            painter.icon(
                tab.glyph(),
                icon_rect,
                TAB_ICON_SIZE,
                glyph_color,
                Align::Center,
            )?;
        }
        painter.region_with(TAB, cell, index as u64);
    }
    Ok(())
}

/// Solo ajustes: la isla se cierra con clic fuera o Escape (sin botón X).
fn draw_buttons(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    settings_hover: f32,
) -> Result<()> {
    let settings = Rect::new(
        shape.width - BUTTON_RIGHT - BUTTON_SIZE,
        BUTTON_Y,
        BUTTON_SIZE,
        BUTTON_SIZE,
    );
    draw_icon_button(
        painter,
        theme,
        SETTINGS,
        settings,
        ICON_SETTINGS,
        settings_hover,
    )?;
    Ok(())
}

fn draw_icon_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
    hover: f32,
) -> Result<()> {
    let fill = theme.glass.lerp(theme.glass_hover, hover);
    painter.rounded_rect(rect, BUTTON_R, fill)?;
    painter.icon(
        glyph,
        rect,
        14.0,
        theme.muted.lerp(theme.text, hover),
        Align::Center,
    )?;
    painter.region(id, rect);
    Ok(())
}

/// Dibuja la isla con `--snapshot` y pruebas: pill compacta (`Slim`), muesca,
/// pill heredada (`Collapsed`) o vista expandida con Inicio/Tareas dentro del shell.
pub fn draw(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    content: Content,
    view: &View<'_>,
) -> Result<()> {
    match content {
        Content::Expanded => draw_expanded(painter, theme, shape, view),
        Content::Notch => draw_notch(painter, theme, shape, view),
        Content::Collapsed | Content::Slim => {
            let slim = content == Content::Slim || is_slim(shape);
            draw_island_glass(painter, theme, shape, slim)?;
            let accent = theme.load;
            if content == Content::Slim {
                draw_slim(painter, theme, shape, view, accent)?;
            } else {
                draw_collapsed(painter, theme, shape, view, accent)?;
            }
            painter.region(TOGGLE, Rect::new(0.0, 0.0, shape.width, shape.height));
            Ok(())
        }
    }
}

fn draw_expanded(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    let title = match view.tab {
        Tab::Home => view.texts.home,
        Tab::Tasks => view.texts.tasks,
    };
    let shell = ShellView {
        active: view.tab.tab_id(),
        hover: None,
        title,
        title_anim: 1.0,
        tabs: TABS,
        hover_levels: &[],
    };
    let area = draw_shell(painter, theme, shape, &shell)?;
    if area.w <= 0.0 || area.h <= 0.0 {
        return Ok(());
    }
    painter.push_clip(area);
    let result = painter.with_translate(area.x, area.y, |painter| match view.tab {
        Tab::Home => draw_home(painter, theme, (area.w, area.h), view),
        Tab::Tasks => draw_running(painter, theme, (area.w, area.h), view),
    });
    painter.pop_clip();
    result
}

/// Porcentaje legible de una fracción 0..=1.
fn percent_label(fraction: f32) -> String {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    format!("{}%", (fraction * 100.0).round() as i32)
}

/// Recorta `text` con puntos suspensivos si no cabe en `max_width` con el estilo dado.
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

/// Mensaje no vacío de una tarea, si lo tiene.
fn task_message(task: &TaskItem) -> Option<&str> {
    task.message.as_deref().filter(|text| !text.is_empty())
}

/// Franja inferior fina recortada por las esquinas redondeadas de la pill.
fn bottom_bar_rect(shape: Shape, thickness: f32) -> Rect {
    let h = thickness.clamp(0.0, shape.height);
    let radius = shape.corner_radius();
    let dy = (radius - h).max(0.0);
    let half = (radius * radius - dy * dy).max(0.0).sqrt();
    let inset = (radius - half).max(0.0);
    Rect::new(
        inset,
        shape.height - h,
        (shape.width - inset * 2.0).max(0.0),
        h,
    )
}

/// Fracción de la barra inferior: la suavizada por la app si la hay; si no, la cruda.
fn bar_fraction(view: &View<'_>, task: &TaskItem) -> Option<f32> {
    view.bar_progress.or(task.fraction)
}

/// Barra de progreso translúcida de la pill: rellena o deslizante sin fracción.
fn bar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    fraction: Option<f32>,
    phase: f32,
    color: Rgba,
) -> Result<()> {
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.glass_strong)?;
    let (start, len) = match fraction {
        Some(value) => (
            0.0,
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            },
        ),
        None => {
            let w = 0.34;
            let p = if phase.is_finite() {
                phase.rem_euclid(1.0)
            } else {
                0.0
            };
            (p * (1.0 + w) - w, w)
        }
    };
    if len <= 0.0 {
        return Ok(());
    }
    let x = rect.x + rect.w * start.max(0.0);
    let end = rect.x + rect.w * (start + len).min(1.0);
    let w = (end - x).max(0.0);
    if w > 0.4 {
        let r = radius.min(w / 2.0).min(rect.h / 2.0);
        painter.rounded_rect(Rect::new(x, rect.y, w, rect.h), r, color)?;
    }
    Ok(())
}

/// Medidas de la hora y la fecha cuando comparten una pill cerrada.
#[derive(Clone, Copy, Debug)]
struct PairSpec {
    clock_size: f32,
    clock_weight: u16,
    date_size: f32,
    date_weight: u16,
    gap: f32,
    min_clock: f32,
    min_date: f32,
    min_gap: f32,
    pad: f32,
}

/// Resultado del reparto de ancho entre hora y fecha: tamaños efectivos, textos
/// (la fecha puede acortarse con puntos suspensivos) y rectángulos de dibujo.
#[derive(Clone, Debug, PartialEq)]
struct PairLayout {
    clock: Option<Rect>,
    clock_text: String,
    clock_size: f32,
    date: Option<Rect>,
    date_text: String,
    date_size: f32,
}

/// Reparte `width` entre la hora y la fecha: primero prueba los tamaños base; si no
/// caben reduce ambos de forma proporcional hasta los mínimos y, solo como último
/// recurso, recorta la fecha con elipsis para no esconderla nunca.
fn pair_layout(
    painter: &Painter<'_>,
    width: f32,
    height: f32,
    clock: &str,
    date: &str,
    spec: &PairSpec,
) -> PairLayout {
    let has_clock = !clock.is_empty();
    let has_date = !date.is_empty();
    let mut layout = PairLayout {
        clock: None,
        clock_text: clock.to_string(),
        clock_size: spec.clock_size,
        date: None,
        date_text: date.to_string(),
        date_size: spec.date_size,
    };
    if !has_clock && !has_date {
        return layout;
    }
    let avail = (width - spec.pad * 2.0).max(0.0);
    if has_clock && !has_date {
        let w = painter.measure_text(clock, spec.clock_size, spec.clock_weight);
        let x = ((width - w) / 2.0).max(spec.pad);
        layout.clock = Some(Rect::new(x, 0.0, w + 2.0, height));
        return layout;
    }
    if has_date && !has_clock {
        let w = painter.measure_text(date, spec.date_size, spec.date_weight);
        let x = ((width - w) / 2.0).max(spec.pad);
        layout.date = Some(Rect::new(x, 0.0, w + 2.0, height));
        return layout;
    }
    let mut cs = spec.clock_size;
    let mut ds = spec.date_size;
    let mut gap = spec.gap;
    let mut wc = painter.measure_text(clock, cs, spec.clock_weight);
    let mut wd = painter.measure_text(date, ds, spec.date_weight);
    if wc + gap + wd > avail {
        // Dos pasadas de reducción proporcional para absorber el redondeo de glifos.
        for _ in 0..2 {
            let room = (avail - gap).max(0.0);
            let k = (room / (wc + wd).max(0.001)).clamp(0.0, 1.0);
            cs = (cs * k).max(spec.min_clock);
            ds = (ds * k).max(spec.min_date);
            gap = (gap * k).max(spec.min_gap);
            wc = painter.measure_text(clock, cs, spec.clock_weight);
            wd = painter.measure_text(date, ds, spec.date_weight);
            if wc + gap + wd <= avail {
                break;
            }
        }
        if wc + gap + wd > avail {
            // La fecha manda: el reloj al mínimo y la fecha se recorta si aún no cabe.
            cs = spec.min_clock;
            ds = spec.min_date.max(ds.min(spec.date_size));
            gap = spec.min_gap;
            wc = painter.measure_text(clock, cs, spec.clock_weight);
            let room = (avail - gap - wc).max(0.0);
            if room > 0.0 {
                layout.date_text = fit_text(painter, date, ds, spec.date_weight, room);
            }
            wd = painter
                .measure_text(&layout.date_text, ds, spec.date_weight)
                .min(room);
        }
    }
    let total = wc + gap + wd;
    let x = ((width - total) / 2.0).max(spec.pad);
    layout.clock_size = cs;
    layout.date_size = ds;
    layout.clock = Some(Rect::new(x, 0.0, wc + 2.0, height));
    layout.date = Some(Rect::new(x + wc + gap, 0.0, wd + 2.0, height));
    layout
}

/// Medidas base de la pill heredada (`Collapsed`).
fn collapsed_pair_spec() -> PairSpec {
    PairSpec {
        clock_size: 14.5,
        clock_weight: 600,
        date_size: 11.5,
        date_weight: 500,
        gap: 8.0,
        min_clock: 11.5,
        min_date: 9.5,
        min_gap: 4.0,
        pad: 8.0,
    }
}

/// Medidas de la pill compacta (`Slim`): caben hora y fecha en 96 DIP.
fn slim_pair_spec() -> PairSpec {
    PairSpec {
        clock_size: 11.5,
        clock_weight: 500,
        date_size: 9.5,
        date_weight: 500,
        gap: 4.0,
        min_clock: 9.5,
        min_date: 8.0,
        min_gap: 2.0,
        pad: 4.0,
    }
}

fn draw_collapsed(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
    accent: Rgba,
) -> Result<()> {
    let width = shape.width;
    let h = shape.height;
    match view.toast.filter(|text| !text.is_empty()) {
        Some(toast) => {
            let layout = Rect::new(12.0, 0.0, (width - 24.0).max(0.0), h);
            let text = fit_text(painter, toast, 12.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(12.5, 600, theme.text, Align::Center),
            )?;
        }
        None => {
            let spec = collapsed_pair_spec();
            let layout = pair_layout(painter, width, h, view.clock, view.date, &spec);
            match (layout.clock, layout.date) {
                (Some(clock), Some(date)) => {
                    painter.text(
                        &layout.clock_text,
                        clock,
                        TextStyle::new(
                            layout.clock_size,
                            spec.clock_weight,
                            theme.text,
                            Align::Left,
                        ),
                    )?;
                    painter.text(
                        &layout.date_text,
                        date,
                        TextStyle::new(
                            layout.date_size,
                            spec.date_weight,
                            theme.muted,
                            Align::Left,
                        ),
                    )?;
                }
                (Some(_), None) => {
                    painter.text(
                        &layout.clock_text,
                        Rect::new(0.0, 0.0, width, h),
                        TextStyle::new(
                            layout.clock_size,
                            spec.clock_weight,
                            theme.text,
                            Align::Center,
                        ),
                    )?;
                }
                (None, Some(_)) => {
                    painter.text(
                        &layout.date_text,
                        Rect::new(0.0, 0.0, width, h),
                        TextStyle::new(
                            layout.date_size,
                            spec.date_weight,
                            theme.muted,
                            Align::Center,
                        ),
                    )?;
                }
                (None, None) => {}
            }
        }
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            bar_fraction(view, task),
            view.phase,
            accent,
        )?;
    }
    Ok(())
}

/// Rectángulos de la muesca: exterior, relleno interior y radio efectivo.
/// Ambos rectángulos se extienden por encima del borde (y negativa) para que las
/// esquinas superiores queden rectas y solo se redondeen las inferiores.
fn notch_rects(shape: Shape) -> (Rect, Rect, f32) {
    let r = shape.corner_radius();
    let outer = Rect::new(0.0, -r, shape.width, shape.height + r);
    let inset = 0.8_f32
        .min(r)
        .min(shape.width / 2.0)
        .min(shape.height / 2.0);
    let inner = Rect::new(
        inset,
        -r - 1.0,
        (shape.width - inset * 2.0).max(0.0),
        shape.height + r + 1.0 - inset,
    );
    (outer, inner, (r - inset).max(0.0))
}

/// Muesca pegada al borde superior en pantalla completa: vidrio plano, borde
/// fino y, debajo, barra de carga o punto. No registra regiones y ignora el aviso.
fn draw_notch(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    if shape.width <= 0.0 || shape.height <= 0.0 {
        return Ok(());
    }
    let r = shape.corner_radius();
    let (outer, inner, inner_radius) = notch_rects(shape);
    painter.rounded_rect(outer, r, theme.border)?;
    if inner.w > 0.0 && inner.h > 0.0 {
        painter.rounded_rect(inner, inner_radius, theme.surface_top)?;
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            bar_fraction(view, task),
            view.phase,
            theme.load,
        )?;
    } else {
        let dot = 4.0_f32.min(shape.width).min(shape.height);
        painter.rounded_rect(
            Rect::new(
                (shape.width - dot) / 2.0,
                (shape.height - dot) / 2.0,
                dot,
                dot,
            ),
            dot / 2.0,
            theme.muted,
        )?;
    }
    Ok(())
}

fn draw_slim(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
    accent: Rgba,
) -> Result<()> {
    let width = shape.width;
    let h = shape.height;
    match view.toast.filter(|text| !text.is_empty()) {
        Some(toast) => {
            let layout = Rect::new(4.0, 0.0, (width - 8.0).max(0.0), shape.height);
            let text = fit_text(painter, toast, 10.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(10.5, 600, theme.text, Align::Center),
            )?;
        }
        None => {
            let spec = slim_pair_spec();
            let layout = pair_layout(painter, width, h, view.clock, view.date, &spec);
            match (layout.clock, layout.date) {
                (Some(clock), Some(date)) => {
                    painter.text(
                        &layout.clock_text,
                        clock,
                        TextStyle::new(
                            layout.clock_size,
                            spec.clock_weight,
                            theme.text.with_alpha(220),
                            Align::Left,
                        ),
                    )?;
                    painter.text(
                        &layout.date_text,
                        date,
                        TextStyle::new(
                            layout.date_size,
                            spec.date_weight,
                            theme.muted,
                            Align::Left,
                        ),
                    )?;
                }
                (Some(_), None) => {
                    painter.text(
                        &layout.clock_text,
                        Rect::new(0.0, 0.0, width, h),
                        TextStyle::new(
                            layout.clock_size,
                            spec.clock_weight,
                            theme.text.with_alpha(220),
                            Align::Center,
                        ),
                    )?;
                }
                (None, Some(_)) => {
                    painter.text(
                        &layout.date_text,
                        Rect::new(0.0, 0.0, width, h),
                        TextStyle::new(
                            layout.date_size,
                            spec.date_weight,
                            theme.muted,
                            Align::Center,
                        ),
                    )?;
                }
                (None, None) => {}
            }
        }
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            bar_fraction(view, task),
            view.phase,
            accent,
        )?;
    }
    Ok(())
}

/// Bloques visibles de Inicio que reparte [`home_layout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HomeBlocks {
    summary: bool,
    weather: bool,
    events: bool,
    tasks: bool,
}

/// Zonas de la vista de Inicio en coordenadas locales del área de contenido. Los bloques
/// ocultos (o el clima sin datos) son `None`; `hint` es el estado sin bloques.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HomeLayout {
    header: Rect,
    summary_label: Option<Rect>,
    tiles: Option<Rect>,
    mid: Option<Rect>,
    task: Option<Rect>,
    weather: Option<Rect>,
    events: Option<Rect>,
    hint: Option<Rect>,
}

/// Calcula las zonas de Inicio: cabecera y los bloques activos en columna (resumen,
/// clima/eventos y tareas). El espacio sobrante se reparte por igual entre los huecos
/// para que los bloques presentes queden equilibrados y sin huecos muertos. Con todos
/// los bloques, 428×238 encaja exacto con [`HOME_HEADER_GAP`] y [`HOME_BLOCK_GAP`].
fn home_layout(size: (f32, f32), blocks: HomeBlocks) -> HomeLayout {
    let (width, height) = size;
    let header = Rect::new(0.0, 0.0, width, HOME_HEADER_H);
    let empty = |hint: Option<Rect>| HomeLayout {
        header,
        summary_label: None,
        tiles: None,
        mid: None,
        task: None,
        weather: None,
        events: None,
        hint,
    };
    // Bandas en orden: 0 = resumen, 1 = clima/eventos, 2 = tareas.
    let mut bands: Vec<(u8, f32)> = Vec::new();
    if blocks.summary {
        bands.push((0, HOME_SUMMARY_H));
    }
    if blocks.weather || blocks.events {
        bands.push((1, HOME_MID_H));
    }
    if blocks.tasks {
        bands.push((2, HOME_TASK_H));
    }
    if bands.is_empty() {
        return empty(Some(Rect::new(
            0.0,
            HOME_HEADER_H,
            width,
            (height - HOME_HEADER_H).max(0.0),
        )));
    }
    let count = bands.len();
    let content_h: f32 = bands.iter().map(|(_, band_h)| *band_h).sum();
    let base_total = HOME_HEADER_GAP + HOME_BLOCK_GAP * count.saturating_sub(1) as f32;
    let extra = (height - HOME_HEADER_H - content_h - base_total).max(0.0);
    let share = extra / (count + 1) as f32;
    let mut y = HOME_HEADER_H + HOME_HEADER_GAP + share;
    let mut layout = empty(None);
    for (kind, band_h) in bands {
        match kind {
            0 => {
                layout.summary_label = Some(Rect::new(0.0, y, width, HOME_SUMMARY_LABEL_H));
                layout.tiles = Some(Rect::new(
                    0.0,
                    y + HOME_SUMMARY_LABEL_H + HOME_SUMMARY_LABEL_GAP,
                    width,
                    HOME_TILE_H,
                ));
            }
            1 => {
                let mid = Rect::new(0.0, y, width, HOME_MID_H);
                layout.mid = Some(mid);
                match (blocks.weather, blocks.events) {
                    (true, true) => {
                        let weather_w = HOME_WEATHER_W.min(width);
                        layout.weather = Some(Rect::new(0.0, y, weather_w, HOME_MID_H));
                        let events_x = weather_w + HOME_CARD_GAP;
                        layout.events = Some(Rect::new(
                            events_x,
                            y,
                            (width - events_x).max(0.0),
                            HOME_MID_H,
                        ));
                    }
                    // Sin eventos, el clima ocupa toda la fila (como los eventos sin clima).
                    (true, false) => {
                        layout.weather = Some(Rect::new(0.0, y, width, HOME_MID_H));
                    }
                    (false, true) => layout.events = Some(mid),
                    (false, false) => {}
                }
            }
            _ => layout.task = Some(Rect::new(0.0, y, width, HOME_TASK_H)),
        }
        y += band_h + HOME_BLOCK_GAP + share;
    }
    layout
}

/// Rectángulo del indicador `index` de `count` en la tira de resumen.
fn home_tile_rect(tiles: Rect, count: usize, index: usize) -> Rect {
    let count = count.max(1) as f32;
    let gap = HOME_TILE_GAP;
    let w = ((tiles.w - gap * (count - 1.0)) / count).max(0.0);
    Rect::new(tiles.x + (w + gap) * index as f32, tiles.y, w, tiles.h)
}

/// Color semántico suave de una barra de uso: carga normal, aviso desde 90 % y
/// peligro desde 97 %.
fn gauge_color(theme: &Theme, fraction: f32) -> Rgba {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if fraction >= 0.97 {
        theme.danger
    } else if fraction >= 0.90 {
        theme.warning()
    } else {
        theme.load
    }
}

/// Dibuja una línea de red (`↓` o `↑` con su velocidad) o "—" si esa dirección no
/// tiene dato.
fn draw_net_line(
    painter: &mut Painter<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    arrow: &str,
    speed: Option<&str>,
) -> Result<()> {
    let arrow_w = painter
        .measure_text(arrow, HOME_NET_SIZE, 700)
        .min(width)
        .max(0.0);
    if arrow_w > 0.0 {
        painter.text(
            arrow,
            Rect::new(x, y, arrow_w + 1.0, 12.5),
            TextStyle::new(HOME_NET_SIZE, 700, theme.info(), Align::Left),
        )?;
    }
    let gap = 2.0;
    let text_x = x + arrow_w + gap;
    let text_w = (width - arrow_w - gap).max(0.0);
    if text_w <= 0.0 {
        return Ok(());
    }
    match speed {
        Some(speed) => {
            let fitted = fit_text(painter, speed, HOME_NET_SIZE, 700, text_w);
            painter.text(
                &fitted,
                Rect::new(text_x, y, text_w, 12.5),
                TextStyle::new(HOME_NET_SIZE, 700, theme.text, Align::Left),
            )
        }
        None => painter.text(
            "—",
            Rect::new(text_x, y, text_w, 12.5),
            TextStyle::new(HOME_NET_SIZE, 700, theme.muted_faint, Align::Left),
        ),
    }
}

fn draw_summary_tile(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    tile: &SummaryTile,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    widgets::glass_card(painter, theme, rect, 14.0, None)?;
    let pad = 10.0_f32.min(rect.w / 4.0);
    let inner_x = rect.x + pad;
    let inner_w = (rect.w - pad * 2.0).max(0.0);
    let label = fit_text(
        painter,
        &tile.label.to_uppercase(),
        HOME_TILE_LABEL_SIZE,
        700,
        inner_w,
    );
    painter.text(
        &label,
        Rect::new(inner_x, rect.y + 6.0, inner_w, 12.0),
        TextStyle::new(HOME_TILE_LABEL_SIZE, 700, theme.muted, Align::Left),
    )?;
    match &tile.value {
        TileValue::Percent {
            text,
            fraction,
            note,
            missing,
        } => {
            let color = if *missing {
                theme.muted_faint
            } else {
                theme.text
            };
            let fitted = fit_text(painter, text, HOME_TILE_VALUE_SIZE, 700, inner_w);
            painter.text(
                &fitted,
                Rect::new(inner_x, rect.y + 16.0, inner_w, 21.0),
                TextStyle::new(HOME_TILE_VALUE_SIZE, 700, color, Align::Left),
            )?;
            if let Some(note) = note.as_deref().filter(|note| !note.is_empty()) {
                let note = fit_text(painter, note, HOME_TILE_NOTE_SIZE, 500, inner_w);
                painter.text(
                    &note,
                    Rect::new(inner_x, rect.y + 34.0, inner_w, 11.0),
                    TextStyle::new(HOME_TILE_NOTE_SIZE, 500, theme.muted, Align::Left),
                )?;
            }
            let bar_rect = Rect::new(inner_x, rect.y + rect.h - 8.5, inner_w, 3.0);
            match fraction.filter(|value| value.is_finite() && !*missing) {
                Some(fraction) => {
                    let fraction = fraction.clamp(0.0, 1.0);
                    painter.rounded_rect(bar_rect, 1.5, theme.glass_strong)?;
                    let fill_w = bar_rect.w * fraction;
                    if fill_w > 0.5 {
                        painter.rounded_rect(
                            Rect::new(bar_rect.x, bar_rect.y, fill_w, bar_rect.h),
                            1.5,
                            gauge_color(theme, fraction),
                        )?;
                    }
                }
                None => {
                    painter.rounded_rect(bar_rect, 1.5, theme.glass)?;
                }
            }
        }
        TileValue::Rate { text, missing } => {
            let color = if *missing {
                theme.muted_faint
            } else {
                theme.text
            };
            let fitted = fit_text(painter, text, 15.0, 700, inner_w);
            painter.text(
                &fitted,
                Rect::new(inner_x, rect.y + 17.0, inner_w, 21.0),
                TextStyle::new(15.0, 700, color, Align::Left),
            )?;
        }
        TileValue::Net { down, up } => {
            if down.is_none() && up.is_none() {
                painter.text(
                    "—",
                    Rect::new(inner_x, rect.y + 16.0, inner_w, 22.0),
                    TextStyle::new(HOME_TILE_VALUE_SIZE, 700, theme.muted_faint, Align::Left),
                )?;
            } else {
                draw_net_line(
                    painter,
                    theme,
                    inner_x,
                    rect.y + 18.0,
                    inner_w,
                    "↓",
                    down.as_deref(),
                )?;
                draw_net_line(
                    painter,
                    theme,
                    inner_x,
                    rect.y + 30.5,
                    inner_w,
                    "↑",
                    up.as_deref(),
                )?;
            }
        }
    }
    Ok(())
}

/// Cabecera de Inicio: saludo y fecha larga o, si hay aviso activo, el aviso con su icono.
fn draw_home_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    view: &View<'_>,
) -> Result<()> {
    if rect.w <= 0.0 {
        return Ok(());
    }
    if let Some(toast) = view.toast.filter(|text| !text.is_empty()) {
        let icon_w = 16.0_f32.min(rect.w);
        painter.icon(
            ICON_INFO,
            Rect::new(rect.x, rect.y, icon_w, rect.h),
            12.0,
            theme.accent,
            Align::Left,
        )?;
        let text_x = rect.x + icon_w + 2.0;
        let text_w = (rect.x + rect.w - text_x).max(0.0);
        let fitted = fit_text(painter, toast, 12.0, 600, text_w);
        return painter.text(
            &fitted,
            Rect::new(text_x, rect.y, text_w, rect.h),
            TextStyle::new(12.0, 600, theme.text, Align::Left),
        );
    }
    let (greeting, width, date) =
        home_header_slots(painter, rect, view.greeting.trim(), view.long_date);
    if !greeting.is_empty() && width > 0.0 {
        painter.text(
            &greeting,
            Rect::new(rect.x, rect.y, width + 2.0, rect.h),
            TextStyle::new(13.0, 600, theme.text, Align::Left),
        )?;
    }
    if let Some((date, date_rect)) = date {
        painter.text(
            &date,
            date_rect,
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
    }
    Ok(())
}

/// Reparte la cabecera de Inicio en una línea: el saludo (con nombre opcional) se trunca
/// con elipsis si no cabe y la fecha reserva como mucho la mitad del ancho. Devuelve el
/// saludo ajustado, su ancho y el texto y rect de la fecha si queda sitio para ella.
fn home_header_slots(
    painter: &Painter<'_>,
    rect: Rect,
    greeting: &str,
    long_date: &str,
) -> (String, f32, Option<(String, Rect)>) {
    let gap = 8.0;
    let has_date = !long_date.is_empty();
    let date_reserve = if has_date {
        painter.measure_text(long_date, 11.5, 500).min(rect.w * 0.5) + gap
    } else {
        0.0
    };
    let greeting_max = (rect.w - date_reserve).max(0.0);
    let mut x = rect.x;
    let mut width = 0.0;
    let mut fitted_greeting = String::new();
    if !greeting.is_empty() && greeting_max > 0.0 {
        fitted_greeting = fit_text(painter, greeting, 13.0, 600, greeting_max);
        width = painter
            .measure_text(&fitted_greeting, 13.0, 600)
            .min(rect.w);
        x += width + gap;
    }
    let remaining = (rect.x + rect.w - x).max(0.0);
    let date = (has_date && remaining > 12.0).then(|| {
        let text = fit_text(painter, long_date, 11.5, 500, remaining);
        (text, Rect::new(x, rect.y, remaining, rect.h))
    });
    (fitted_greeting, width, date)
}

/// Estado discreto de Inicio sin bloques: tarjeta centrada con una pista hacia Ajustes.
fn draw_home_empty(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    view: &View<'_>,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let card_w = rect.w.min(380.0);
    let card_h = 74.0_f32.min(rect.h);
    let card = Rect::new(
        (rect.x + (rect.w - card_w) / 2.0).max(rect.x),
        rect.y + ((rect.h - card_h) / 2.0).max(0.0),
        card_w,
        card_h,
    );
    widgets::glass_card(painter, theme, card, 16.0, None)?;
    let icon = Rect::new(card.x + 16.0, card.y + (card.h - 30.0) / 2.0, 30.0, 30.0);
    widgets::icon_badge(painter, icon, ICON_SETTINGS, theme.muted, 14.0)?;
    let label = view.texts.open_settings;
    // El botón reserva icono (12) y márgenes (26): el texto debe caber entero.
    let button_w = (painter.measure_text(label, 11.5, 600) + 44.0)
        .max(96.0)
        .min((card.w - 28.0).max(0.0));
    let button = Rect::new(
        card.x + card.w - 14.0 - button_w,
        card.y + (card.h - 26.0) / 2.0,
        button_w,
        26.0,
    );
    let text_x = icon.x + 30.0 + 12.0;
    let text_w = (button.x - 8.0 - text_x).max(0.0);
    let title = fit_text(painter, view.texts.empty_title, 13.0, 600, text_w);
    painter.text(
        &title,
        Rect::new(text_x, card.y + 16.0, text_w, 20.0),
        TextStyle::new(13.0, 600, theme.text, Align::Left),
    )?;
    let hint = fit_text(painter, view.texts.empty_hint, 11.0, 500, text_w);
    painter.text(
        &hint,
        Rect::new(text_x, card.y + 38.0, text_w, 16.0),
        TextStyle::new(11.0, 500, theme.muted, Align::Left),
    )?;
    draw_quick_button(
        painter,
        theme,
        HOME_GO_SETTINGS,
        button,
        ICON_SETTINGS,
        label,
    )
}

fn draw_home_weather(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    weather: &WeatherItem,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    widgets::glass_card(painter, theme, rect, 14.0, None)?;
    let temp_w = 46.0_f32.min((rect.w - 24.0).max(0.0));
    let temp = fit_text(painter, &weather.temp, 21.0, 700, temp_w);
    painter.text(
        &temp,
        Rect::new(rect.x + 12.0, rect.y + 11.0, temp_w, 34.0),
        TextStyle::new(21.0, 700, theme.text, Align::Left),
    )?;
    let text_x = rect.x + 12.0 + temp_w + 4.0;
    let text_w = (rect.x + rect.w - 10.0 - text_x).max(0.0);
    if text_w > 8.0 {
        let city = fit_text(painter, &weather.city, 11.5, 600, text_w);
        painter.text(
            &city,
            Rect::new(text_x, rect.y + 11.0, text_w, 17.0),
            TextStyle::new(11.5, 600, theme.text, Align::Left),
        )?;
        let condition = fit_text(painter, &weather.condition, 10.0, 500, text_w);
        painter.text(
            &condition,
            Rect::new(text_x, rect.y + 28.0, text_w, 15.0),
            TextStyle::new(10.0, 500, theme.muted, Align::Left),
        )?;
    }
    Ok(())
}

fn draw_home_events(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    view: &View<'_>,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    widgets::glass_card(painter, theme, rect, 14.0, None)?;
    let pad_x = 12.0_f32.min(rect.w / 4.0);
    let inner_x = rect.x + pad_x;
    let inner_w = (rect.w - pad_x * 2.0).max(0.0);
    let header = fit_text(
        painter,
        &view.texts.events.to_uppercase(),
        HOME_TILE_LABEL_SIZE,
        700,
        inner_w,
    );
    painter.text(
        &header,
        Rect::new(inner_x, rect.y + 5.0, inner_w, 12.0),
        TextStyle::new(HOME_TILE_LABEL_SIZE, 700, theme.muted, Align::Left),
    )?;
    if view.events.is_empty() {
        let empty = fit_text(painter, view.texts.no_events, 11.5, 500, inner_w);
        return painter.text(
            &empty,
            Rect::new(inner_x, rect.y + 22.0, inner_w, 18.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        );
    }
    let fit_rows = ((rect.h - 18.0 - 3.0) / HOME_EVENT_ROW_H).floor().max(0.0) as usize;
    let rows = HOME_EVENT_ROWS.min(view.events.len()).min(fit_rows);
    for (index, event) in view.events.iter().take(rows).enumerate() {
        let y = rect.y + 18.0 + index as f32 * HOME_EVENT_ROW_H;
        let dot = 4.0;
        painter.rounded_rect(
            Rect::new(inner_x, y + (HOME_EVENT_ROW_H - dot) / 2.0, dot, dot),
            dot / 2.0,
            theme.accent,
        )?;
        let when_w = painter
            .measure_text(&event.when, 10.5, 500)
            .min(inner_w * 0.5);
        let when_x = rect.x + rect.w - pad_x - when_w;
        let title_x = inner_x + dot + 6.0;
        let title_w = (when_x - 6.0 - title_x).max(0.0);
        let title = fit_text(painter, &event.title, 11.5, 600, title_w);
        painter.text(
            &title,
            Rect::new(title_x, y, title_w, HOME_EVENT_ROW_H),
            TextStyle::new(11.5, 600, theme.text, Align::Left),
        )?;
        let when = fit_text(painter, &event.when, 10.5, 500, when_w);
        painter.text(
            &when,
            Rect::new(when_x, y, when_w, HOME_EVENT_ROW_H),
            TextStyle::new(10.5, 500, theme.muted, Align::Right),
        )?;
    }
    Ok(())
}

fn draw_quick_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
    label: &str,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.glass_strong)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    let icon_w = 12.0;
    let text_w = (rect.w - 22.0 - icon_w - 4.0).max(0.0);
    painter.icon(
        glyph,
        Rect::new(rect.x + 11.0, rect.y, icon_w, rect.h),
        11.0,
        theme.text,
        Align::Center,
    )?;
    let fitted = fit_text(painter, label, 11.5, 600, text_w);
    painter.text(
        &fitted,
        Rect::new(rect.x + 11.0 + icon_w + 4.0, rect.y, text_w, rect.h),
        TextStyle::new(11.5, 600, theme.text, Align::Left),
    )?;
    painter.region(id, rect);
    Ok(())
}

fn draw_home_task(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    view: &View<'_>,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    widgets::glass_card(painter, theme, rect, 14.0, None)?;
    let pad = 14.0_f32.min(rect.w / 6.0);
    let inner_x = rect.x + pad;
    let inner_w = (rect.w - pad * 2.0).max(0.0);
    if let Some(task) = view.tasks.first() {
        let accent = theme.load;
        let pct_w = 56.0_f32.min(inner_w * 0.3);
        let pct = task
            .fraction
            .filter(|value| value.is_finite())
            .map(percent_label)
            .unwrap_or_else(|| "…".to_string());
        let title_w = (inner_w - pct_w - 8.0).max(0.0);
        let title = fit_text(painter, &task.title, 14.0, 600, title_w);
        painter.text(
            &title,
            Rect::new(inner_x, rect.y + 6.0, title_w, 20.0),
            TextStyle::new(14.0, 600, theme.text, Align::Left),
        )?;
        painter.text(
            &pct,
            Rect::new(rect.x + rect.w - pad - pct_w, rect.y + 6.0, pct_w, 20.0),
            TextStyle::new(14.0, 700, accent, Align::Right),
        )?;
        bar(
            painter,
            theme,
            Rect::new(inner_x, rect.y + 29.0, inner_w, 3.5),
            task.fraction,
            view.phase,
            accent,
        )?;
        let label = view.texts.view_tasks;
        let button_w = (painter.measure_text(label, 11.5, 600) + 34.0)
            .max(92.0)
            .min(inner_w);
        let button_h = 20.0;
        let button = Rect::new(
            rect.x + rect.w - pad - button_w,
            rect.y + rect.h - 5.0 - button_h,
            button_w,
            button_h,
        );
        let info_w = (button.x - 8.0 - inner_x).max(0.0);
        let info_text = task_message(task).unwrap_or(view.texts.active_tasks);
        let info = fit_text(painter, info_text, 11.0, 500, info_w);
        painter.text(
            &info,
            Rect::new(inner_x, button.y, info_w, button_h),
            TextStyle::new(11.0, 500, theme.muted, Align::Left),
        )?;
        if button.w > 1.0 {
            let radius = button.h / 2.0;
            painter.rounded_rect(button, radius, theme.glass_strong)?;
            painter.round_rect_stroke(button, radius, 1.0, theme.border)?;
            let icon_w = 12.0;
            let text_w = (button.w - 16.0 - icon_w - 2.0).max(0.0);
            let fitted = fit_text(painter, label, 11.5, 600, text_w);
            painter.text(
                &fitted,
                Rect::new(button.x + 8.0, button.y, text_w, button.h),
                TextStyle::new(11.5, 600, theme.text, Align::Left),
            )?;
            painter.icon(
                ICON_RIGHT,
                Rect::new(
                    button.x + button.w - 8.0 - icon_w,
                    button.y,
                    icon_w,
                    button.h,
                ),
                9.0,
                theme.text,
                Align::Center,
            )?;
            painter.region(VIEW_TASKS, button);
        }
    } else {
        // Estado "Todo al día": check, título y accesos rápidos a Buscar y Herramientas.
        let accent = theme.load;
        let side = 32.0_f32.min((rect.h - 12.0).max(0.0));
        let circle = Rect::new(inner_x, rect.y + (rect.h - side) / 2.0, side, side);
        painter.rounded_rect(circle, side / 2.0, accent.with_alpha(46))?;
        painter.icon(ICON_CHECK, circle, 14.0, accent, Align::Center)?;
        let search_w = (painter.measure_text(view.texts.go_search, 11.5, 600) + 22.0 + 12.0 + 4.0)
            .max(70.0)
            .min(inner_w);
        let tools_w = (painter.measure_text(view.texts.go_tools, 11.5, 600) + 22.0 + 12.0 + 4.0)
            .max(70.0)
            .min(inner_w);
        let gap = 6.0;
        let h = 24.0;
        let btn_y = rect.y + (rect.h - h) / 2.0;
        let tools_rect = Rect::new(
            (rect.x + rect.w - pad - tools_w).max(rect.x),
            btn_y,
            tools_w,
            h,
        );
        let search_rect = Rect::new(
            (tools_rect.x - gap - search_w).max(rect.x),
            btn_y,
            search_w,
            h,
        );
        let text_x = inner_x + side + 12.0;
        let text_w = (search_rect.x - 8.0 - text_x).max(0.0);
        let title = fit_text(painter, view.texts.all_done, 13.5, 600, text_w);
        painter.text(
            &title,
            Rect::new(text_x, rect.y + 8.0, text_w, 20.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        let hint = fit_text(painter, view.texts.all_done_hint, 11.0, 500, text_w);
        painter.text(
            &hint,
            Rect::new(text_x, rect.y + 29.0, text_w, 16.0),
            TextStyle::new(11.0, 500, theme.muted, Align::Left),
        )?;
        draw_quick_button(
            painter,
            theme,
            HOME_GO_SEARCH,
            search_rect,
            ICON_SEARCH,
            view.texts.go_search,
        )?;
        draw_quick_button(
            painter,
            theme,
            HOME_GO_TOOLS,
            tools_rect,
            ICON_TOOLS,
            view.texts.go_tools,
        )?;
    }
    Ok(())
}

/// Pestaña Inicio: vistazo de estado. Cabecera con saludo (y nombre opcional) y fecha
/// (o el aviso activo), resumen del sistema de cinco indicadores (CPU, memoria, disco,
/// red y GPU), clima compacto, próximos eventos y la tarea principal o el estado
/// "Todo al día" con accesos rápidos a Buscar y Herramientas. Los bloques desactivados
/// en Ajustes no se dibujan y el resto se reparte el alto disponible.
pub fn draw_home(
    painter: &mut Painter<'_>,
    theme: &Theme,
    size: (f32, f32),
    view: &View<'_>,
) -> Result<()> {
    let (width, height) = size;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Ok(());
    }
    let blocks = HomeBlocks {
        summary: view.show_summary && !view.summary.is_empty(),
        weather: view.show_weather && view.weather.is_some(),
        events: view.show_events,
        tasks: view.show_tasks,
    };
    let layout = home_layout(size, blocks);
    draw_home_header(painter, theme, layout.header, view)?;
    if let Some(rect) = layout.hint {
        return draw_home_empty(painter, theme, rect, view);
    }
    if let (Some(label_rect), Some(tiles)) = (layout.summary_label, layout.tiles) {
        let label = fit_text(
            painter,
            &view.texts.summary.to_uppercase(),
            HOME_TILE_LABEL_SIZE,
            700,
            label_rect.w,
        );
        painter.text(
            &label,
            label_rect,
            TextStyle::new(HOME_TILE_LABEL_SIZE, 700, theme.muted, Align::Left),
        )?;
        let count = view.summary.len();
        for (index, tile) in view.summary.iter().enumerate() {
            let rect = home_tile_rect(tiles, count, index);
            draw_summary_tile(painter, theme, rect, tile)?;
        }
    }
    if let (Some(weather), Some(rect)) = (view.weather.filter(|_| blocks.weather), layout.weather) {
        draw_home_weather(painter, theme, rect, weather)?;
    }
    if let Some(rect) = layout.events {
        draw_home_events(painter, theme, rect, view)?;
    }
    if let Some(rect) = layout.task {
        draw_home_task(painter, theme, rect, view)?;
    }
    Ok(())
}

/// Medidas de la lista de Tareas (tarjetas activas + sección Recientes) con el
/// desplazamiento acotado a `0..=max_scroll`.
pub fn running_layout(size: (f32, f32), active: usize, recent: usize) -> RunningLayout {
    let (_width, height) = size;
    let viewport_y = RUN_LIST_Y;
    let viewport_h = (height - viewport_y).max(0.0);
    let mut content_h = 0.0;
    if active > 0 {
        content_h += active as f32 * CARD_H + (active - 1) as f32 * CARD_GAP;
    }
    if recent > 0 {
        if active > 0 {
            content_h += RUN_SECTION_GAP;
        }
        content_h += RUN_RECENT_HEADER_H + recent as f32 * RUN_RECENT_ROW_H;
    }
    let content_h = content_h + RUN_BOTTOM_PAD;
    let max_scroll = if viewport_h > 0.0 {
        (content_h - viewport_h).max(0.0)
    } else {
        0.0
    };
    RunningLayout {
        viewport_y,
        viewport_h,
        content_h,
        max_scroll,
    }
}

/// Verdadero si `inner` cae por completo dentro de `outer` (con 0,01 DIP de holgura).
fn rect_inside(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x - 0.01
        && inner.y >= outer.y - 0.01
        && inner.x + inner.w <= outer.x + outer.w + 0.01
        && inner.y + inner.h <= outer.y + outer.h + 0.01
}

fn draw_running_card(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    task: &TaskItem,
    viewport: Rect,
    phase: f32,
    accent: Rgba,
) -> Result<()> {
    widgets::glass_card(painter, theme, rect, 14.0, None)?;
    let cancel_size = 24.0;
    let cancel = Rect::new(
        rect.x + rect.w - 10.0 - cancel_size,
        rect.y + 6.0,
        cancel_size,
        cancel_size,
    );
    let badge = 28.0;
    let badge_rect = Rect::new(rect.x + 10.0, rect.y + (rect.h - badge) / 2.0, badge, badge);
    painter.rounded_rect(badge_rect, 9.0, accent.with_alpha(46))?;
    painter.icon(ICON_TASK, badge_rect, 14.0, accent, Align::Center)?;
    let pct_w = 52.0;
    let text_x = badge_rect.x + badge + 10.0;
    let pct_x = cancel.x - 6.0 - pct_w;
    let title_w = (pct_x - 6.0 - text_x).max(0.0);
    let title = fit_text(painter, &task.title, 13.0, 600, title_w);
    painter.text(
        &title,
        Rect::new(text_x, rect.y + 5.0, title_w, 19.0),
        TextStyle::new(13.0, 600, theme.text, Align::Left),
    )?;
    if let Some(fraction) = task.fraction.filter(|value| value.is_finite()) {
        let pct = percent_label(fraction);
        painter.text(
            &pct,
            Rect::new(pct_x, rect.y + 5.0, pct_w, 19.0),
            TextStyle::mono(11.5, 700, accent, Align::Right),
        )?;
    }
    painter.rounded_rect(cancel, 8.0, theme.glass_strong)?;
    painter.icon(ICON_CLOSE, cancel, 10.0, theme.muted, Align::Center)?;
    // Solo es clicable si el botón queda entero dentro del viewport (la lista se recorta).
    if rect_inside(viewport, cancel) {
        painter.region_with(TASK_CANCEL, cancel, task.id);
    }
    let sub_w = (cancel.x - 6.0 - text_x).max(0.0);
    if let Some(message) = task_message(task) {
        let sub = fit_text(painter, message, 10.5, 500, sub_w);
        painter.text(
            &sub,
            Rect::new(text_x, rect.y + 23.0, sub_w, 15.0),
            TextStyle::new(10.5, 500, theme.muted, Align::Left),
        )?;
    }
    bar(
        painter,
        theme,
        Rect::new(
            text_x,
            rect.y + 42.0,
            (rect.w - 12.0 - text_x).max(0.0),
            3.0,
        ),
        task.fraction,
        phase,
        accent,
    )?;
    Ok(())
}

fn draw_recent_row(
    painter: &mut Painter<'_>,
    theme: &Theme,
    list_w: f32,
    y: f32,
    item: &RecentItem,
) -> Result<()> {
    let badge = 22.0;
    let badge_rect = Rect::new(8.0, y + (RUN_RECENT_ROW_H - badge) / 2.0, badge, badge);
    match item.status {
        RecentStatus::Finished => {
            let color = theme.success();
            painter.rounded_rect(badge_rect, badge / 2.0, color.with_alpha(40))?;
            painter.icon(ICON_CHECK, badge_rect, 10.5, color, Align::Center)?;
        }
        RecentStatus::Failed => {
            let color = theme.danger;
            painter.rounded_rect(badge_rect, badge / 2.0, color.with_alpha(40))?;
            painter.icon(ICON_CLOSE, badge_rect, 10.0, color, Align::Center)?;
        }
        RecentStatus::Cancelled => {
            painter.rounded_rect(badge_rect, badge / 2.0, theme.glass_strong)?;
            let dot = 6.0;
            painter.rounded_rect(
                Rect::new(
                    badge_rect.x + (badge - dot) / 2.0,
                    badge_rect.y + (badge - dot) / 2.0,
                    dot,
                    dot,
                ),
                dot / 2.0,
                theme.muted,
            )?;
        }
    }
    let time_w = painter.measure_text(&item.time, 10.5, 500).min(64.0);
    let time_x = list_w - 10.0 - time_w;
    let text_x = badge_rect.x + badge + 8.0;
    let title_w = (time_x - 8.0 - text_x).max(0.0);
    let title = fit_text(painter, &item.title, 12.0, 600, title_w);
    painter.text(
        &title,
        Rect::new(text_x, y + 2.0, title_w, 15.0),
        TextStyle::new(12.0, 600, theme.text, Align::Left),
    )?;
    let when = fit_text(painter, &item.time, 10.5, 500, time_w);
    painter.text(
        &when,
        Rect::new(time_x, y + 2.0, time_w, 15.0),
        TextStyle::new(10.5, 500, theme.muted, Align::Right),
    )?;
    if let Some(detail) = item.detail.as_deref().filter(|text| !text.is_empty()) {
        let detail_w = (list_w - 10.0 - text_x).max(0.0);
        let fitted = fit_text(painter, detail, 10.5, 500, detail_w);
        painter.text(
            &fitted,
            Rect::new(text_x, y + 16.0, detail_w, 14.0),
            TextStyle::new(10.5, 500, theme.muted, Align::Left),
        )?;
    }
    painter.hline(
        text_x,
        y + RUN_RECENT_ROW_H - 1.0,
        (list_w - 10.0 - text_x).max(0.0),
        1.0,
        theme.line,
    )
}

fn draw_running_scrollbar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    width: f32,
    layout: &RunningLayout,
    scroll: f32,
) -> Result<()> {
    if layout.max_scroll <= 0.0 || layout.viewport_h <= 0.0 || layout.content_h <= 0.0 {
        return Ok(());
    }
    let x = (width - RUN_SCROLLBAR_W - 1.0).max(0.0);
    let radius = RUN_SCROLLBAR_W / 2.0;
    painter.rounded_rect(
        Rect::new(x, layout.viewport_y, RUN_SCROLLBAR_W, layout.viewport_h),
        radius,
        theme.glass,
    )?;
    let thumb_h = (layout.viewport_h * layout.viewport_h / layout.content_h)
        .clamp(24.0_f32.min(layout.viewport_h), layout.viewport_h);
    let travel = (layout.viewport_h - thumb_h).max(0.0);
    let ratio = (scroll / layout.max_scroll).clamp(0.0, 1.0);
    painter.rounded_rect(
        Rect::new(
            x,
            layout.viewport_y + travel * ratio,
            RUN_SCROLLBAR_W,
            thumb_h,
        ),
        radius,
        theme.muted.with_alpha(150),
    )
}

fn draw_running_empty(
    painter: &mut Painter<'_>,
    theme: &Theme,
    size: (f32, f32),
    view: &View<'_>,
) -> Result<()> {
    let (width, height) = size;
    let card_h = 156.0_f32.min(height);
    let card_y = ((height - card_h) / 2.0).max(0.0);
    let card = Rect::new(0.0, card_y, width, card_h);
    widgets::glass_card(painter, theme, card, 16.0, None)?;
    let accent = theme.load;
    let side = 42.0_f32.min(card_h * 0.4);
    let circle = Rect::new((width - side) / 2.0, card.y + 22.0, side, side);
    painter.rounded_rect(circle, side / 2.0, accent.with_alpha(46))?;
    painter.icon(ICON_TASK, circle, 18.0, accent, Align::Center)?;
    let title_y = circle.y + side + 12.0;
    let title_w = (width - 32.0).max(0.0);
    let title = fit_text(painter, view.texts.no_tasks, 15.0, 600, title_w);
    painter.text(
        &title,
        Rect::new(16.0, title_y, title_w, 22.0),
        TextStyle::new(15.0, 600, theme.text, Align::Center),
    )?;
    let hint_w = (width - 48.0).max(0.0);
    let hint = fit_text(painter, view.texts.running_hint, 11.5, 500, hint_w);
    painter.text(
        &hint,
        Rect::new(24.0, title_y + 23.0, hint_w, 17.0),
        TextStyle::new(11.5, 500, theme.muted, Align::Center),
    )
}

/// Pestaña Tareas: gestor completo de trabajos. Cabecera con "N en curso" y "Cancelar
/// todas" (si hay activas), lista con scroll de todas las tareas activas (tarjeta con
/// ficha, título, porcentaje, mensaje, barra y botón `TASK_CANCEL` con `extra = id`) y,
/// debajo, la sección "Recientes" con los últimos terminados de la sesión (y su botón
/// `RECENT_CLEAR`). Sin activas ni recientes muestra un estado vacío útil.
pub fn draw_running(
    painter: &mut Painter<'_>,
    theme: &Theme,
    size: (f32, f32),
    view: &View<'_>,
) -> Result<()> {
    let (width, height) = size;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Ok(());
    }
    if view.tasks.is_empty() && view.recent.is_empty() {
        return draw_running_empty(painter, theme, size, view);
    }
    let accent = theme.load;
    let layout = running_layout(size, view.tasks.len(), view.recent.len());
    let header = Rect::new(0.0, 0.0, width, RUN_HEADER_H);
    let count_w = (width - 140.0).max(0.0);
    let count_text = fit_text(painter, view.texts.running_now, 13.0, 700, count_w);
    painter.text(
        &count_text,
        header,
        TextStyle::new(
            13.0,
            700,
            if view.tasks.is_empty() {
                theme.muted
            } else {
                theme.text
            },
            Align::Left,
        ),
    )?;
    if !view.tasks.is_empty() {
        let label = view.texts.cancel_all;
        let button_w = (painter.measure_text(label, 11.5, 600) + 30.0)
            .max(96.0)
            .min((width - 120.0).max(0.0));
        let button = Rect::new((width - button_w).max(0.0), 1.0, button_w, 24.0);
        let radius = button.h / 2.0;
        painter.rounded_rect(button, radius, theme.glass)?;
        painter.round_rect_stroke(button, radius, 1.0, theme.border)?;
        let fitted = fit_text(painter, label, 11.5, 600, (button.w - 16.0).max(0.0));
        painter.text(
            &fitted,
            button,
            TextStyle::new(11.5, 600, theme.danger, Align::Center),
        )?;
        painter.region(CANCEL_ALL, button);
    }
    let list_w = (width - RUN_SCROLLBAR_RESERVED).max(0.0);
    let viewport = Rect::new(0.0, layout.viewport_y, list_w, layout.viewport_h);
    let scroll = crate::kit::clamp_scroll(view.running_scroll, layout.content_h, layout.viewport_h);
    let viewport_bottom = layout.viewport_y + layout.viewport_h;
    painter.push_clip(Rect::new(0.0, layout.viewport_y, width, layout.viewport_h));
    let mut cursor = layout.viewport_y - scroll;
    for (index, task) in view.tasks.iter().enumerate() {
        let y = cursor + index as f32 * (CARD_H + CARD_GAP);
        if y + CARD_H < layout.viewport_y || y > viewport_bottom {
            continue;
        }
        draw_running_card(
            painter,
            theme,
            Rect::new(0.0, y, list_w, CARD_H),
            task,
            viewport,
            view.phase,
            accent,
        )?;
    }
    if !view.tasks.is_empty() {
        cursor += view.tasks.len() as f32 * CARD_H + (view.tasks.len() - 1) as f32 * CARD_GAP;
    }
    if !view.recent.is_empty() {
        if !view.tasks.is_empty() {
            cursor += RUN_SECTION_GAP;
        }
        let header_rect = Rect::new(0.0, cursor, list_w, RUN_RECENT_HEADER_H);
        if header_rect.y + header_rect.h > layout.viewport_y && header_rect.y < viewport_bottom {
            let label_w = (list_w - 90.0).max(0.0);
            let label = fit_text(
                painter,
                &view.texts.recent.to_uppercase(),
                HOME_TILE_LABEL_SIZE,
                700,
                label_w,
            );
            painter.text(
                &label,
                Rect::new(10.0, cursor, label_w, RUN_RECENT_HEADER_H),
                TextStyle::new(HOME_TILE_LABEL_SIZE, 700, theme.muted, Align::Left),
            )?;
            let clear_label = view.texts.clear;
            let clear_w = (painter.measure_text(clear_label, 10.5, 600) + 20.0)
                .max(56.0)
                .min(list_w);
            let clear = Rect::new(list_w - 10.0 - clear_w, cursor + 2.0, clear_w, 20.0);
            let radius = clear.h / 2.0;
            painter.rounded_rect(clear, radius, theme.glass)?;
            painter.round_rect_stroke(clear, radius, 1.0, theme.border)?;
            let fitted = fit_text(painter, clear_label, 10.5, 600, (clear.w - 12.0).max(0.0));
            painter.text(
                &fitted,
                clear,
                TextStyle::new(10.5, 600, theme.muted, Align::Center),
            )?;
            if rect_inside(viewport, clear) {
                painter.region(RECENT_CLEAR, clear);
            }
        }
        cursor += RUN_RECENT_HEADER_H;
        for (index, item) in view.recent.iter().enumerate() {
            let y = cursor + index as f32 * RUN_RECENT_ROW_H;
            if y + RUN_RECENT_ROW_H < layout.viewport_y || y > viewport_bottom {
                continue;
            }
            draw_recent_row(painter, theme, list_w, y, item)?;
        }
    }
    painter.pop_clip();
    if layout.max_scroll > 0.0 {
        draw_running_scrollbar(painter, theme, width, &layout, scroll)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/pill_tests.rs"]
mod tests;

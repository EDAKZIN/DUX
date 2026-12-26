//! Panel de Rendimiento: barra superior mínima (Extendido/Compacto, HUD, Métricas), popover
//! de configuración del HUD, vista "Orden del HUD" con vista previa y listas ordenables,
//! rejilla de tarjetas agrupada por familias con umbrales de aviso, selector de métricas
//! visibles del panel, fila de captura de FPS al pie y ajustes de la superposición tipo
//! Afterburner.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::metrics::{MetricKind, MetricSample};
use dux_ui::accents;
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::history::History;
use crate::overlay::{
    OVERLAY_HEIGHT, OVERLAY_MAX_WIDTH, draw_overlay, layout_overlay_rows, overlay_fields,
    overlay_size,
};
use crate::palette::metric_rgba;
use crate::{
    METRIC_ORDER, Monitor, OverlayAnchor, PerformanceSettings, default_unit, display_value,
    format_mb_per_s, format_uptime_short, metric_label_key, trim_number,
};

/// Ids de región del panel.
pub const VIEW_EXTENDED: &str = "performance.view.extended";
pub const VIEW_COMPACT: &str = "performance.view.compact";
pub const METRICS_BUTTON: &str = "performance.metrics";
/// Botón que abre o cierra el popover de configuración del HUD.
pub const HUD_BUTTON: &str = "performance.hud";
/// Fondo del popover del HUD (bloquea clics que no van a sus controles).
pub const HUD_POPOVER: &str = "performance.hud.popover";
/// Interruptor de la superposición tipo Afterburner (fila del popover del HUD).
pub const OVERLAY_TOGGLE: &str = "performance.overlay";
/// `extra` es el índice en [`METRIC_ORDER`].
pub const METRIC_TOGGLE: &str = "performance.metric";
/// Chips de posición de la superposición; `extra` es el índice en [`OVERLAY_ANCHORS`].
pub const OVERLAY_ANCHOR: &str = "performance.overlay.anchor";
/// Botón que abre la vista "Orden del HUD" desde el popover.
pub const OVERLAY_METRICS_BUTTON: &str = "performance.overlay.metrics";
/// Interruptor antiguo de una métrica en la superposición; `extra` es el índice en
/// [`METRIC_ORDER`]. La vista de orden usa [`OVERLAY_ORDER_ROW`], [`OVERLAY_REMOVE`] y
/// [`OVERLAY_ADD`]; se conserva por compatibilidad.
pub const OVERLAY_METRIC: &str = "performance.overlay.metric";
/// Fondo de la vista "Orden del HUD" (bloquea clics que no van a sus controles).
pub const OVERLAY_ORDER_POPUP: &str = "performance.overlay.order";
/// Botón de cierre de la vista "Orden del HUD".
pub const OVERLAY_ORDER_CLOSE: &str = "performance.overlay.order_close";
/// Fila de la lista de métricas activas; pulsar en ella inicia el arrastre para reordenar.
/// `extra` es el índice en `overlay_visible`.
pub const OVERLAY_ORDER_ROW: &str = "performance.overlay.row";
/// Quita una métrica de la superposición; `extra` es el índice en `overlay_visible`.
pub const OVERLAY_REMOVE: &str = "performance.overlay.remove";
/// Añade una métrica al final del orden del HUD; `extra` es el índice en [`METRIC_ORDER`].
pub const OVERLAY_ADD: &str = "performance.overlay.add";
/// Chips de transparencia del fondo de la superposición; `extra` es el índice en
/// [`OVERLAY_TRANSPARENCIES`].
pub const OVERLAY_TRANSPARENCY: &str = "performance.overlay.transparency";
/// Interruptor de etiquetas blancas de métricas en la superposición.
pub const OVERLAY_LABELS_WHITE: &str = "performance.overlay.labels_white";

/// Posiciones de la superposición en el orden de los chips (extra de [`OVERLAY_ANCHOR`]).
pub const OVERLAY_ANCHORS: [OverlayAnchor; 4] = [
    OverlayAnchor::TopCenter,
    OverlayAnchor::TopRight,
    OverlayAnchor::BottomRight,
    OverlayAnchor::BottomLeft,
];

/// Porcentajes de transparencia de los chips (extra de [`OVERLAY_TRANSPARENCY`]). Mapean a
/// opacidad interna `100 - t` = 100, 88, 70, 50 y 0: 0 % es fondo negro sólido y 100 % deja
/// solo etiquetas y valores. Los ajustes antiguos (100/88/70/50 de opacidad) siguen casando.
pub const OVERLAY_TRANSPARENCIES: [u8; 5] = [0, 12, 30, 50, 100];

/// Opacidad interna que corresponde a un porcentaje de transparencia visible.
pub fn opacity_for_transparency(transparency: u8) -> u8 {
    100u8.saturating_sub(transparency.min(100))
}

// Geometría de las tarjetas y la rejilla.
const CARD_GAP: f32 = 10.0;
const CARD_H_EXTENDED: f32 = 112.0;
const CARD_H_COMPACT: f32 = 64.0;
const SPARK_H: f32 = 22.0;
const BAR_W: f32 = 3.0;
const BAR_GAP: f32 = 3.0;
/// Alto del rótulo de familia en la vista extendida.
const GROUP_LABEL_H: f32 = 16.0;
/// Separación extra entre familias.
const GROUP_GAP: f32 = 8.0;
/// Ancho del rótulo "Ancla" en el popover (deja más sitio a sus 4 chips).
const POPOVER_ANCHOR_LABEL_W: f32 = 46.0;
/// Ancho del rótulo "Transparencia" (alinea sus 5 chips).
const POPOVER_TRANSPARENCY_LABEL_W: f32 = 78.0;
/// Separación horizontal entre chips del popover.
const POPOVER_CHIP_GAP: f32 = 4.0;

// Geometría de la vista "Orden del HUD".
const ORDER_PAD: f32 = 14.0;
const ORDER_HEADER_H: f32 = 20.0;
const ORDER_GAP: f32 = 8.0;
/// Relleno interior de la tarjeta de vista previa.
const ORDER_PREVIEW_PAD: f32 = 8.0;
/// Separación entre la línea de información y las columnas.
const ORDER_PREVIEW_GAP: f32 = 10.0;
/// Alto de la línea de información ("N px · M fila(s)") bajo la vista previa.
const ORDER_INFO_H: f32 = 14.0;
/// Separación entre la tarjeta de vista previa y su línea de información.
const ORDER_INFO_GAP: f32 = 3.0;
const ORDER_COL_HEADER_H: f32 = 16.0;
const ORDER_COL_HEADER_GAP: f32 = 4.0;
const ORDER_COL_GAP: f32 = 12.0;
const ORDER_ROW_H: f32 = 28.0;
const ORDER_ROW_BG_H: f32 = 26.0;
const ORDER_BTN: f32 = 20.0;
const ORDER_ROW_RIGHT_PAD: f32 = 8.0;
const ORDER_AVAIL_COLS: usize = 2;
const ORDER_AVAIL_CHIP_H: f32 = 24.0;
const ORDER_AVAIL_GAP: f32 = 4.0;
const ORDER_SCROLLBAR_W: f32 = 3.0;
/// Avance de la rueda por muesca (3 filas de la lista activa).
const ORDER_SCROLL_STEP: f32 = 84.0;
/// Movimiento mínimo (DIP) para distinguir un clic de un arrastre.
const DRAG_THRESHOLD: f32 = 4.0;
/// Franja superior/inferior de la lista que activa el auto-scroll al arrastrar.
const DRAG_EDGE: f32 = 18.0;
/// Avance del auto-scroll por cada evento de movimiento mientras el puntero está en el borde.
const DRAG_SCROLL_STEP: f32 = 14.0;
/// Fondo oscuro neutro de la vista previa del HUD (la píldora siempre es oscura).
const PREVIEW_BG: Rgba = Rgba(20, 21, 25, 255);
const PREVIEW_BORDER: Rgba = Rgba(255, 255, 255, 28);

/// Recorte máximo (en caracteres) del error en el mensaje `performance.fps.failed`.
pub const FPS_ERROR_MAX_CHARS: usize = 90;
/// Alto de la fila de estado de la captura de FPS al pie del panel.
const FPS_ROW_H: f32 = 26.0;
/// Separación entre la fila de FPS y la nota de métricas sin dato.
const FPS_ROW_GAP: f32 = 4.0;
/// Radio del punto de estado de la fila de FPS.
const FPS_DOT_R: f32 = 3.0;

/// Fuente activa de la captura de FPS (solo para la etiqueta del panel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FpsSource {
    /// NVIDIA FrameView SDK.
    FrameView,
    /// PresentMon (respaldo).
    PresentMon,
}

impl FpsSource {
    /// Nombre visible de la fuente.
    pub fn label(self) -> &'static str {
        match self {
            FpsSource::FrameView => "FrameView",
            FpsSource::PresentMon => "PresentMon",
        }
    }
}

/// Estado de la captura de FPS tal como lo presenta el panel. La app lo actualiza con
/// [`PerformancePanel::set_fps_ui_state`] según los ajustes de la superposición y el
/// resultado del trabajo en segundo plano.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FpsUiState {
    /// Sin captura: la fila de estado no se muestra.
    #[default]
    Inactive,
    /// Arranque en curso: fila atenuada con "Activando FPS…".
    Starting,
    /// Capturando: fila con el indicador y la fuente si se conoce.
    Active { source: Option<FpsSource> },
    /// Parada en curso: la fila deja de mostrarse.
    Stopping,
    /// El arranque falló; la fila muestra el mensaje mapeado hasta que se apague la condición.
    Failed(String),
}

/// Familia de métricas para agrupar la rejilla y los rótulos (orden fijo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricGroup {
    Cpu,
    Gpu,
    Memory,
    System,
    Network,
}

impl MetricGroup {
    /// Orden fijo de los bloques en la rejilla.
    pub const ALL: [MetricGroup; 5] = [
        MetricGroup::Cpu,
        MetricGroup::Gpu,
        MetricGroup::Memory,
        MetricGroup::System,
        MetricGroup::Network,
    ];

    /// Clave i18n del rótulo de la familia.
    pub fn label_key(self) -> &'static str {
        match self {
            MetricGroup::Cpu => "performance.group.cpu",
            MetricGroup::Gpu => "performance.group.gpu",
            MetricGroup::Memory => "performance.group.memory",
            MetricGroup::System => "performance.group.system",
            MetricGroup::Network => "performance.group.network",
        }
    }

    /// Texto de respaldo si la clave no está en los locales.
    pub fn fallback(self) -> &'static str {
        match self {
            MetricGroup::Cpu => "CPU",
            MetricGroup::Gpu => "GPU",
            MetricGroup::Memory => "Memoria",
            MetricGroup::System => "Sistema",
            MetricGroup::Network => "Red",
        }
    }
}

/// Familia de una métrica. Los FPS van con la GPU (decisión para futuras métricas: un bloque
/// propio de un solo dato no compensa el rótulo extra); procesos, batería y uptime con
/// Sistema; el ping (latencia en ms) va en `Network` junto a bajada y subida, detrás de ellas.
pub fn metric_group(kind: MetricKind) -> MetricGroup {
    match kind {
        MetricKind::CpuUsage
        | MetricKind::CpuTemperature
        | MetricKind::CpuPower
        | MetricKind::CpuFrequency => MetricGroup::Cpu,
        MetricKind::GpuUsage
        | MetricKind::GpuTemperature
        | MetricKind::GpuPower
        | MetricKind::GpuFan
        | MetricKind::GpuClock
        | MetricKind::Fps => MetricGroup::Gpu,
        MetricKind::RamUsage | MetricKind::VramUsage | MetricKind::SwapUsage => MetricGroup::Memory,
        MetricKind::DiskUsage
        | MetricKind::DiskRead
        | MetricKind::DiskWrite
        | MetricKind::ProcessCount
        | MetricKind::Battery
        | MetricKind::Uptime => MetricGroup::System,
        MetricKind::NetDown | MetricKind::NetUp | MetricKind::Ping => MetricGroup::Network,
    }
}

/// Nivel de aviso de un valor alto (punto junto a la etiqueta; el número no cambia de color).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricAlert {
    Warning,
    Danger,
}

/// Regla pura de umbrales: devuelve `None` si el valor no cruza ningún umbral alto.
/// - Uso de CPU > 90 % (aviso) / > 97 % (peligro)
/// - Temperatura de CPU o GPU > 85 °C (aviso) / > 95 °C (peligro)
/// - Uso de RAM > 90 % (aviso) / > 97 % (peligro)
/// - Uso de disco > 95 % (aviso) / > 99 % (peligro)
pub fn metric_alert(kind: MetricKind, value: f32) -> Option<MetricAlert> {
    if !value.is_finite() {
        return None;
    }
    let (warning, danger) = match kind {
        MetricKind::CpuUsage | MetricKind::RamUsage => (90.0, 97.0),
        MetricKind::CpuTemperature | MetricKind::GpuTemperature => (85.0, 95.0),
        MetricKind::DiskUsage => (95.0, 99.0),
        _ => return None,
    };
    if value > danger {
        Some(MetricAlert::Danger)
    } else if value > warning {
        Some(MetricAlert::Warning)
    } else {
        None
    }
}

/// Color del punto de aviso: ámbar apagado/oscuro en tema claro y peligro del tema.
fn alert_color(level: MetricAlert, theme: &Theme) -> Rgba {
    match level {
        MetricAlert::Warning => {
            if theme.is_light {
                Rgba(180, 83, 9, 255)
            } else {
                accents::WARNING
            }
        }
        MetricAlert::Danger => theme.danger,
    }
}

/// Rótulo visible (mayúsculas) de una familia.
fn group_label(group: MetricGroup) -> String {
    tr(group.label_key(), group.fallback()).to_uppercase()
}

/// Plano de la rejilla agrupada: cabeceras con su `y` relativo, tarjetas `(y, columna)` en
/// orden de bloque y alto total del contenido.
#[derive(Clone, Debug, Default, PartialEq)]
struct GridPlan {
    headers: Vec<(MetricGroup, f32)>,
    cards: Vec<(f32, usize)>,
    content_h: f32,
}

/// Calcula la colocación de la rejilla agrupada. Los bloques vacíos no ocupan ni cabecera ni
/// hueco; en compacta (`with_labels = false`) no hay rótulos. Lógica pura.
fn plan_grouped_grid(
    counts: &[(MetricGroup, usize)],
    cols: usize,
    card_h: f32,
    with_labels: bool,
) -> GridPlan {
    let cols = cols.max(1);
    let mut headers = Vec::new();
    let mut cards = Vec::new();
    let mut y = 0.0_f32;
    let non_empty: Vec<usize> = counts
        .iter()
        .enumerate()
        .filter(|(_, (_, count))| *count > 0)
        .map(|(index, _)| index)
        .collect();
    for (position, &index) in non_empty.iter().enumerate() {
        let (group, count) = counts[index];
        if with_labels {
            headers.push((group, y));
            y += GROUP_LABEL_H;
        }
        let rows = count.div_ceil(cols);
        for row in 0..rows {
            let row_y = y + row as f32 * (card_h + CARD_GAP);
            for col in 0..cols {
                if row * cols + col < count {
                    cards.push((row_y, col));
                }
            }
        }
        y += rows as f32 * card_h + rows.saturating_sub(1) as f32 * CARD_GAP;
        if position + 1 < non_empty.len() {
            y += GROUP_GAP;
        }
    }
    GridPlan {
        headers,
        cards,
        content_h: y,
    }
}

/// Acciones que el panel delega en la aplicación.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

/// Regiones que pertenecen al popover del HUD (dentro de él, un clic no lo cierra).
fn is_popover_region(id: &str) -> bool {
    matches!(
        id,
        HUD_POPOVER
            | OVERLAY_TOGGLE
            | OVERLAY_ANCHOR
            | OVERLAY_TRANSPARENCY
            | OVERLAY_LABELS_WHITE
            | OVERLAY_METRICS_BUTTON
    )
}

/// Regiones que pertenecen a la vista "Orden del HUD" (un clic fuera de ellas la cierra
/// sin activar lo que haya debajo).
fn is_order_region(id: &str) -> bool {
    matches!(
        id,
        OVERLAY_ORDER_POPUP
            | OVERLAY_ORDER_CLOSE
            | OVERLAY_ORDER_ROW
            | OVERLAY_REMOVE
            | OVERLAY_ADD
    )
}

/// Elemento de la vista "Orden del HUD" bajo el puntero (para el resaltado de hover).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OrderHover {
    /// Fila de la lista activa (`extra` = índice en `overlay_visible`).
    Row(usize),
    /// Botón × de una fila (`extra` = índice en `overlay_visible`).
    Remove(usize),
    /// Chip de métrica disponible (`extra` = índice en [`METRIC_ORDER`]).
    Add(usize),
    /// Botón de cierre de la vista.
    Close,
}

/// Estado del arrastre de una fila de la lista activa. Mientras se arrastra no se tocan
/// los ajustes: el orden provisional se calcula con [`drag_order`] y solo se confirma en
/// [`PerformancePanel::mouse_up`].
#[derive(Clone, Debug, PartialEq)]
struct OrderDrag {
    /// Índice de la métrica en `overlay_visible` al pulsar la fila.
    from: usize,
    /// Métrica arrastrada.
    kind: MetricKind,
    /// Índice provisional dentro de la lista (posición donde caería si se suelta ahora).
    target: usize,
    start_x: f32,
    start_y: f32,
    /// Último puntero en coordenadas locales del panel (para la fila fantasma).
    x: f32,
    y: f32,
    /// Desplazamiento vertical dentro de la fila al pulsar.
    grab_offset: f32,
    /// `true` cuando el puntero ya superó [`DRAG_THRESHOLD`].
    active: bool,
}

/// Orden provisional al mover la métrica del índice `from` al índice `target`.
fn drag_order(order: &[MetricKind], from: usize, target: usize) -> Vec<MetricKind> {
    let mut display = order.to_vec();
    if from >= display.len() {
        return display;
    }
    let kind = display.remove(from);
    let target = target.min(display.len());
    display.insert(target, kind);
    display
}

/// Geometría de la tarjeta "Orden del HUD": vista previa arriba y dos columnas (activas
/// ordenables con scroll a la izquierda, disponibles a la derecha). Lógica pura.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OrderPopupLayout {
    rect: Rect,
    preview: Rect,
    info: Rect,
    columns_header_y: f32,
    left_x: f32,
    left_w: f32,
    right_x: f32,
    right_w: f32,
    separator_x: f32,
    list_y: f32,
    list_h: f32,
}

/// Escala y alto de la tarjeta de vista previa para un HUD de tamaño `hud_size` dentro de
/// una tarjeta de ancho `card_w`: la escala nunca amplía por encima de 1 y el alto es
/// `max(34, alto_hud * escala) + padding * 2`. Lógica pura.
fn preview_fit(card_w: f32, hud_size: (f32, f32)) -> (f32, f32) {
    let inner_w = (card_w - ORDER_PREVIEW_PAD * 2.0).max(1.0);
    let scale = if hud_size.0.is_finite() && hud_size.0 > 0.0 {
        (inner_w / hud_size.0).min(1.0)
    } else {
        1.0
    };
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let hud_h = if hud_size.1.is_finite() {
        hud_size.1.max(OVERLAY_HEIGHT)
    } else {
        OVERLAY_HEIGHT
    };
    let card_h = (hud_h * scale).max(OVERLAY_HEIGHT) + ORDER_PREVIEW_PAD * 2.0;
    (scale, card_h)
}

fn order_popup_layout(
    embedded: bool,
    margin: f32,
    inner_w: f32,
    preferred_y: f32,
    height: f32,
    preview_h: f32,
) -> OrderPopupLayout {
    let panel_w = inner_w.min(if embedded { 600.0 } else { 640.0 });
    let desired_h: f32 = if embedded { 244.0 } else { 276.0 };
    let max_h = (height - preferred_y - 6.0).max(0.0);
    let panel_h = desired_h.min(max_h);
    let panel_x = margin + (inner_w - panel_w) / 2.0;
    let rect = Rect::new(panel_x, preferred_y, panel_w, panel_h);
    let inner_x = rect.x + ORDER_PAD;
    let inner_w_card = (rect.w - ORDER_PAD * 2.0).max(0.0);
    // Reserva al menos dos filas visibles de la lista activa; si la vista previa crece más
    // de lo que cabe, se acota su tarjeta y el dibujo se escala además para caber entero.
    let reserved_below = ORDER_INFO_GAP
        + ORDER_INFO_H
        + ORDER_PREVIEW_GAP
        + ORDER_COL_HEADER_H
        + ORDER_COL_HEADER_GAP
        + ORDER_ROW_H * 2.0;
    let min_preview_h = OVERLAY_HEIGHT + ORDER_PREVIEW_PAD * 2.0;
    let max_preview_h = (panel_h - ORDER_PAD * 2.0 - ORDER_HEADER_H - ORDER_GAP - reserved_below)
        .max(min_preview_h);
    let preview_h = if preview_h.is_finite() {
        preview_h.clamp(min_preview_h, max_preview_h)
    } else {
        min_preview_h
    };
    let preview = Rect::new(
        inner_x,
        rect.y + ORDER_PAD + ORDER_HEADER_H + ORDER_GAP,
        inner_w_card,
        preview_h,
    );
    let info = Rect::new(
        inner_x,
        preview.y + preview.h + ORDER_INFO_GAP,
        inner_w_card,
        ORDER_INFO_H,
    );
    let columns_header_y = info.y + info.h + ORDER_PREVIEW_GAP;
    let list_y = columns_header_y + ORDER_COL_HEADER_H + ORDER_COL_HEADER_GAP;
    let list_h = (rect.y + rect.h - ORDER_PAD - list_y).max(0.0);
    let usable = (inner_w_card - ORDER_COL_GAP).max(0.0);
    let left_w = (usable * 0.52).floor();
    let right_w = (usable - left_w).max(0.0);
    let left_x = inner_x;
    let right_x = left_x + left_w + ORDER_COL_GAP;
    let separator_x = left_x + left_w + ORDER_COL_GAP / 2.0;
    OrderPopupLayout {
        rect,
        preview,
        info,
        columns_header_y,
        left_x,
        left_w,
        right_x,
        right_w,
        separator_x,
        list_y,
        list_h,
    }
}

/// Regiones de la última vista dibujada; la última registrada tiene prioridad.
#[derive(Default)]
struct Hits {
    regions: Vec<Region>,
}

impl Hits {
    fn clear(&mut self) {
        self.regions.clear();
    }

    fn add(&mut self, id: &'static str, rect: Rect, extra: u64) {
        self.regions.push(Region { id, rect, extra });
    }

    fn add_painted(&mut self, painter: &mut Painter<'_>, id: &'static str, rect: Rect, extra: u64) {
        painter.region_with(id, rect, extra);
        self.add(id, rect, extra);
    }

    fn hit(&self, x: f32, y: f32) -> Option<Region> {
        self.regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied()
    }
}

fn tr(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Clave i18n que corresponde a un error de arranque de la captura de FPS.
///
/// - `performance.fps.requires_admin`: permisos (administrador, "Performance Log Users",
///   "access denied", "insufficient privileges"...).
/// - `performance.fps.missing`: falta la fuente/sidecar (no hay fuente de FPS, no se encontró
///   el sidecar o PresentMon, no está instalado...).
/// - `performance.fps.failed`: cualquier otro fallo (se muestra con `{error}` recortado).
///
/// La ausencia total de fuente ("no hay fuente de FPS...") gana aunque el mensaje mencione
/// permisos, porque en ese caso no hay nada instalado que se pueda elevar.
pub fn fps_error_key(error: &str) -> &'static str {
    let text = error.to_lowercase();
    let has_any = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has_any(&["no hay fuente de fps"]) {
        return "performance.fps.missing";
    }
    if has_any(&[
        "access denied",
        "access is denied",
        "insufficient privileges",
        "performance log users",
        "administrador",
        "permisos",
        "privilegios",
        "privileges",
        "elevaci",
        "admin",
    ]) {
        return "performance.fps.requires_admin";
    }
    if has_any(&[
        "no se encontr",
        "no instalad",
        "no está instalad",
        "no esta instalad",
        "no encontrad",
        "falta",
        "missing",
        "not found",
        "no existe",
        "ausente",
    ]) {
        return "performance.fps.missing";
    }
    "performance.fps.failed"
}

/// Normaliza espacios y recorta un texto a `max_chars` caracteres (con elipsis si sobra).
fn truncate_fps_error(error: &str, max_chars: usize) -> String {
    let clean = error.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let mut short: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    short.push('…');
    short
}

/// Texto visible de un fallo de captura de FPS: la clave de [`fps_error_key`] traducida y,
/// para `performance.fps.failed`, el error normalizado y recortado a [`FPS_ERROR_MAX_CHARS`].
pub fn fps_failure_text(error: &str) -> String {
    match fps_error_key(error) {
        "performance.fps.requires_admin" => tr(
            "performance.fps.requires_admin",
            "Los FPS necesitan administrador o pertenecer al grupo \"Usuarios de registro de rendimiento\" para iniciar la captura (PresentMon)",
        ),
        "performance.fps.missing" => tr(
            "performance.fps.missing",
            "Falta el componente de captura de FPS; revisa la instalación",
        ),
        _ => {
            let short = truncate_fps_error(error, FPS_ERROR_MAX_CHARS);
            tr(
                "performance.fps.failed",
                "No se pudo iniciar la captura de FPS: {error}",
            )
            .replace("{error}", &short)
        }
    }
}

/// Métricas que enumera la nota "Sin datos en este equipo": omite FPS mientras la captura
/// está activa, porque la fila de FPS ya explica su estado (aunque aún no haya fotogramas).
fn note_hidden_kinds(hidden: &[MetricKind], capturing: bool) -> Vec<MetricKind> {
    hidden
        .iter()
        .copied()
        .filter(|kind| !(capturing && *kind == MetricKind::Fps))
        .collect()
}

fn metric_label(kind: MetricKind) -> String {
    let fallback = match kind {
        MetricKind::CpuUsage => "Uso de CPU",
        MetricKind::CpuTemperature => "Temperatura de CPU",
        MetricKind::CpuPower => "Consumo de CPU",
        MetricKind::CpuFrequency => "Frecuencia de CPU",
        MetricKind::GpuUsage => "Uso de GPU",
        MetricKind::GpuTemperature => "Temperatura de GPU",
        MetricKind::GpuPower => "Consumo de GPU",
        MetricKind::GpuFan => "Ventilador de GPU",
        MetricKind::GpuClock => "Reloj de GPU",
        MetricKind::Fps => "FPS",
        MetricKind::RamUsage => "Uso de RAM",
        MetricKind::VramUsage => "Uso de VRAM",
        MetricKind::SwapUsage => "Uso de swap",
        MetricKind::DiskUsage => "Uso de disco",
        MetricKind::DiskRead => "Disco (lectura)",
        MetricKind::DiskWrite => "Disco (escritura)",
        MetricKind::NetDown => "Red (bajada)",
        MetricKind::NetUp => "Red (subida)",
        MetricKind::Ping => "Ping",
        MetricKind::ProcessCount => "Procesos",
        MetricKind::Battery => "Batería",
        MetricKind::Uptime => "Tiempo encendido",
    };
    tr(metric_label_key(kind), fallback)
}

/// Etiqueta corta del chip de posición de la superposición.
fn anchor_label(anchor: OverlayAnchor) -> String {
    match anchor {
        OverlayAnchor::TopCenter => tr("performance.overlay.anchor.top_center", "Arriba centro"),
        OverlayAnchor::TopRight => tr("performance.overlay.anchor.top_right", "Arriba dcha."),
        OverlayAnchor::BottomRight => tr("performance.overlay.anchor.bottom_right", "Abajo dcha."),
        OverlayAnchor::BottomLeft => tr("performance.overlay.anchor.bottom_left", "Abajo izda."),
    }
}

/// Métricas con dato finito en la última muestra, en orden canónico. Auxiliar para pruebas:
/// los selectores de configuración listan todo [`METRIC_ORDER`], con dato o sin él.
pub fn metrics_with_data(samples: &[MetricSample]) -> Vec<MetricKind> {
    METRIC_ORDER
        .iter()
        .copied()
        .filter(|kind| {
            samples
                .iter()
                .any(|sample| sample.kind == *kind && sample.value.is_some_and(f32::is_finite))
        })
        .collect()
}

/// Métricas del catálogo que aún no están en la superposición, en orden canónico. Son las
/// que la vista de orden ofrece para añadir al final del HUD, tengan dato o no.
fn overlay_addable_metrics(settings: &PerformanceSettings) -> Vec<MetricKind> {
    METRIC_ORDER
        .iter()
        .copied()
        .filter(|kind| !settings.is_overlay_visible(*kind))
        .collect()
}

/// Verdadero si la última muestra trae un valor finito para esa métrica.
fn sample_has_data(samples: &[MetricSample], kind: MetricKind) -> bool {
    samples
        .iter()
        .any(|sample| sample.kind == kind && sample.value.is_some_and(f32::is_finite))
}

/// Altura del contenido de una lista de filas con scroll (sin el hueco final).
fn order_content_h(rows: usize, row_h: f32, gap: f32) -> f32 {
    if rows == 0 {
        0.0
    } else {
        rows as f32 * row_h + (rows - 1) as f32 * gap
    }
}

/// Geometría del selector flotante de métricas.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MetricPopupLayout {
    cols: usize,
    rows: usize,
    header_h: f32,
    cell_h: f32,
    panel_w: f32,
    panel_h: f32,
    panel_y: f32,
}

/// Calcula el selector flotante: 4 columnas fijas, filas según las métricas con dato y altura
/// acotada al área visible (si no cabe abajo, se empuja hacia arriba). Lógica pura.
fn metric_popup_layout(
    count: usize,
    embedded: bool,
    inner_w: f32,
    preferred_y: f32,
    height: f32,
) -> MetricPopupLayout {
    let cols = 4usize;
    let rows = count.div_ceil(cols).max(1);
    let header_h = if embedded { 34.0 } else { 56.0 };
    let cell_h = if embedded { 24.0 } else { 30.0 };
    let bottom_pad = if embedded { 6.0 } else { 12.0 };
    let panel_w = if embedded {
        inner_w.min(600.0)
    } else {
        inner_w.min(640.0)
    };
    let panel_h = header_h + rows as f32 * cell_h + bottom_pad;
    let max_y = (height - panel_h - 6.0).max(0.0);
    let panel_y = preferred_y.min(max_y).max(0.0);
    MetricPopupLayout {
        cols,
        rows,
        header_h,
        cell_h,
        panel_w,
        panel_h,
        panel_y,
    }
}

fn ellipsize(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_w {
        return text.to_string();
    }
    let budget = (max_w - painter.measure_text("…", size, weight)).max(0.0);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let byte = chars.get(mid).map_or(text.len(), |(index, _)| *index);
        if painter.measure_text(&text[..byte], size, weight) <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let byte = chars.get(lo).map_or(text.len(), |(index, _)| *index);
    let mut out = text[..byte].trim_end().to_string();
    out.push('…');
    out
}

fn draw_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    glyph: &str,
    title: &str,
    subtitle: &str,
    width: f32,
) -> Result<()> {
    let icon_box = Rect::new(24.0, 18.0, 38.0, 38.0);
    painter.rounded_rect(icon_box, 11.0, theme.accent_soft)?;
    painter.icon(glyph, icon_box, 19.0, theme.accent, Align::Center)?;
    let text_w = (width - 74.0 - 24.0).max(0.0);
    painter.text(
        title,
        Rect::new(74.0, 15.0, text_w, 34.0),
        TextStyle::new(26.0, 700, theme.text, Align::Left),
    )?;
    painter.text(
        subtitle,
        Rect::new(74.0, 48.0, text_w, 18.0),
        TextStyle::new(12.5, 400, theme.muted, Align::Left),
    )?;
    Ok(())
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Texto del valor de una muestra: el formateado por `display_value` o la clave
/// `performance.na` cuando no hay valor finito.
pub fn sample_text(sample: &MetricSample) -> String {
    match sample.value {
        Some(value) if value.is_finite() => display_value(sample),
        _ => tr("performance.na", "N/D"),
    }
}

/// Separa el número de la unidad de una muestra con valor finito para darles estilos
/// distintos en la tarjeta. `None` si no hay dato.
fn value_parts(sample: &MetricSample) -> Option<(String, &'static str)> {
    let value = sample.value.filter(|value| value.is_finite())?;
    // El uptime se muestra compacto ("3h20m") y sin unidad aparte.
    if sample.kind == MetricKind::Uptime {
        return Some((format_uptime_short(value), ""));
    }
    let unit = if sample.unit.is_empty() {
        default_unit(sample.kind)
    } else {
        sample.unit
    };
    let parts = match unit {
        "FPS" | "fps" => (format!("{:.0}", value.max(0.0)), "FPS"),
        "ms" => {
            if value < 1.0 {
                ("<1".to_string(), "ms")
            } else {
                (format!("{:.0}", value.max(0.0)), "ms")
            }
        }
        "MHz" => (format!("{:.0}", value.max(0.0)), "MHz"),
        "MB/s" => (format_mb_per_s(value), "MB/s"),
        "" => (format!("{:.0}", value.max(0.0)), ""),
        "%" | "°C" | "W" | "GB" | "MB" => (trim_number(value, 1), unit),
        other => (trim_number(value, 1), other),
    };
    Some(parts)
}

/// Mini gráfica de barras redondeadas en el color de la métrica (80 % de alfa).
/// Las muestras más recientes quedan a la derecha; las que no caben se descartan.
fn draw_sparkline(
    painter: &mut Painter<'_>,
    rect: Rect,
    kind: MetricKind,
    color: Rgba,
    values: &VecDeque<f32>,
) -> Result<()> {
    if rect.w <= 6.0 || rect.h <= 2.0 {
        return Ok(());
    }
    // Línea base tenue para que una serie vacía no desaparezca.
    painter.rounded_rect(
        Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0),
        0.5,
        color.with_alpha(34),
    )?;
    if values.is_empty() {
        return Ok(());
    }
    let max_value = values.iter().copied().fold(0.0_f32, f32::max);
    let scale = match kind {
        MetricKind::Fps => max_value.max(60.0),
        MetricKind::CpuTemperature | MetricKind::GpuTemperature => max_value.max(100.0),
        _ => max_value.max(100.0),
    }
    .max(1.0);
    let slot = BAR_W + BAR_GAP;
    let capacity = ((rect.w + BAR_GAP) / slot).floor() as usize;
    if capacity == 0 {
        return Ok(());
    }
    let skip = values.len().saturating_sub(capacity);
    let shown = values.len() - skip;
    let start_x = rect.x + rect.w - shown as f32 * slot + BAR_GAP;
    for (index, value) in values.iter().skip(skip).enumerate() {
        let fraction = (value.clamp(0.0, scale) / scale).clamp(0.0, 1.0);
        let bar_h = (fraction * (rect.h - 2.0)).max(2.0).min(rect.h);
        let x = start_x + index as f32 * slot;
        painter.rounded_rect(
            Rect::new(x, rect.y + rect.h - bar_h, BAR_W, bar_h),
            (BAR_W / 2.0).min(bar_h / 2.0),
            color.with_alpha(204),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_metric_card(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    sample: &MetricSample,
    color: Rgba,
    history: &History,
    extended: bool,
    embedded: bool,
) -> Result<()> {
    glass_card(painter, theme, rect, if embedded { 14.0 } else { 16.0 })?;
    let pad = if extended { 14.0 } else { 12.0 };
    let label = metric_label(sample.kind);
    let unit_color = theme.muted.with_alpha(150);
    // Punto de aviso si el valor cruza un umbral alto (el número no cambia de color).
    let alert = sample
        .value
        .filter(|value| value.is_finite())
        .and_then(|value| metric_alert(sample.kind, value));

    if extended {
        // Fila superior: punto y etiqueta en el color de la métrica; detalle a la derecha.
        let top = rect.y + 10.0;
        painter.rounded_rect(Rect::new(rect.x + pad, top + 5.0, 6.0, 6.0), 3.0, color)?;
        let label_x = rect.x + pad + 12.0;
        let detail = sample
            .detail
            .as_deref()
            .map(str::trim)
            .filter(|detail| !detail.is_empty());
        let detail_w = if let Some(detail) = detail {
            let width = (painter.measure_text(detail, 10.0, 400) + 4.0).min(rect.w * 0.45);
            let text = ellipsize(painter, detail, 10.0, 400, width);
            painter.text(
                &text,
                Rect::new(rect.x + rect.w - pad - width, top - 1.0, width, 18.0),
                TextStyle::new(10.0, 400, theme.muted, Align::Right),
            )?;
            width + 6.0
        } else {
            0.0
        };
        let label_w = (rect.x + rect.w - pad - detail_w - label_x).max(0.0);
        let text_w = if alert.is_some() {
            (label_w - 10.0).max(0.0)
        } else {
            label_w
        };
        let label = ellipsize(painter, &label, 11.0, 700, text_w);
        painter.text(
            &label,
            Rect::new(label_x, top, text_w, 16.0),
            TextStyle::new(11.0, 700, color, Align::Left),
        )?;
        if let Some(level) = alert {
            let dot_x = (label_x + painter.measure_text(&label, 11.0, 700) + 4.0)
                .min(rect.x + rect.w - pad - detail_w - 7.0)
                .max(label_x);
            painter.rounded_rect(
                Rect::new(dot_x, top + 5.0, 6.0, 6.0),
                3.0,
                alert_color(level, theme),
            )?;
        }

        // Valor grande en `text` y unidad atenuada al lado.
        let value_y = rect.y + 28.0;
        if let Some((number, unit)) = value_parts(sample) {
            let max_w = (rect.w - pad * 2.0).max(0.0);
            let number = ellipsize(painter, &number, 23.0, 700, max_w);
            let number_w = painter.measure_text(&number, 23.0, 700);
            painter.text(
                &number,
                Rect::new(rect.x + pad, value_y, max_w, 34.0),
                TextStyle::new(23.0, 700, theme.text, Align::Left),
            )?;
            let unit_x = rect.x + pad + number_w + 3.0;
            let unit_w = (rect.x + rect.w - pad - unit_x).max(0.0);
            if unit_w > 4.0 {
                let unit = ellipsize(painter, unit, 10.5, 600, unit_w);
                painter.text(
                    &unit,
                    Rect::new(unit_x, value_y + 15.0, unit_w, 18.0),
                    TextStyle::new(10.5, 600, unit_color, Align::Left),
                )?;
            }
        }

        let spark = Rect::new(
            rect.x + pad,
            rect.y + rect.h - 12.0 - SPARK_H,
            (rect.w - pad * 2.0).max(0.0),
            SPARK_H,
        );
        draw_sparkline(
            painter,
            spark,
            sample.kind,
            color,
            history.values(sample.kind),
        )?;
    } else {
        // Vista compacta: etiqueta y valor a la izquierda; mini gráfica a la derecha.
        let top = rect.y + 8.0;
        let max_inner = (rect.w - pad * 2.0).max(0.0);
        let spark_w = (rect.w * 0.42).clamp(40.0, 150.0).min(max_inner);
        let text_w = (max_inner - spark_w - 8.0).max(0.0);
        painter.rounded_rect(Rect::new(rect.x + pad, top + 5.0, 6.0, 6.0), 3.0, color)?;
        let label_x = rect.x + pad + 12.0;
        let label_full_w = (rect.x + pad + text_w - label_x).max(0.0);
        let label_w = if alert.is_some() {
            (label_full_w - 9.0).max(0.0)
        } else {
            label_full_w
        };
        let label = ellipsize(painter, &label, 10.5, 700, label_w);
        painter.text(
            &label,
            Rect::new(label_x, top, label_w, 16.0),
            TextStyle::new(10.5, 700, color, Align::Left),
        )?;
        if let Some(level) = alert {
            let dot_x = (label_x + painter.measure_text(&label, 10.5, 700) + 4.0)
                .min(rect.x + pad + text_w - 7.0)
                .max(label_x);
            painter.rounded_rect(
                Rect::new(dot_x, top + 5.0, 6.0, 6.0),
                3.0,
                alert_color(level, theme),
            )?;
        }
        let value_y = top + 18.0;
        if let Some((number, unit)) = value_parts(sample) {
            let number = ellipsize(painter, &number, 20.0, 700, text_w);
            let number_w = painter.measure_text(&number, 20.0, 700);
            painter.text(
                &number,
                Rect::new(rect.x + pad, value_y, text_w, 30.0),
                TextStyle::new(20.0, 700, theme.text, Align::Left),
            )?;
            let unit_x = rect.x + pad + number_w + 3.0;
            let unit_w = (rect.x + pad + text_w - unit_x).max(0.0);
            if unit_w > 4.0 {
                let unit = ellipsize(painter, unit, 10.0, 600, unit_w);
                painter.text(
                    &unit,
                    Rect::new(unit_x, value_y + 12.0, unit_w, 18.0),
                    TextStyle::new(10.0, 600, unit_color, Align::Left),
                )?;
            }
        }
        if spark_w > 12.0 {
            let spark = Rect::new(
                rect.x + rect.w - pad - spark_w,
                rect.y + ((rect.h - SPARK_H) / 2.0).max(0.0),
                spark_w,
                SPARK_H,
            );
            draw_sparkline(
                painter,
                spark,
                sample.kind,
                color,
                history.values(sample.kind),
            )?;
        }
    }
    Ok(())
}

/// Panel de Rendimiento. Recibe un [`Monitor`] ya construido (el panel no conoce sensores) y,
/// opcionalmente, la ruta del JSON de ajustes para persistir los cambios de vista, métricas
/// y superposición.
pub struct PerformancePanel {
    monitor: Monitor,
    settings_path: Option<PathBuf>,
    samples: Vec<MetricSample>,
    history: History,
    show_metrics: bool,
    /// Vista "Orden del HUD" abierta (sustituye al antiguo selector de métricas del HUD).
    show_overlay_metrics: bool,
    show_hud_popover: bool,
    notice: Option<String>,
    /// Estado de la captura de FPS que la app sincroniza con el hilo de trabajo.
    fps_ui: FpsUiState,
    scroll: f32,
    grid_view_h: f32,
    grid_content_h: f32,
    /// Desplazamiento de la lista de métricas activas y de la de disponibles.
    order_scroll: f32,
    order_avail_scroll: f32,
    /// Alto visible de cada lista en el último dibujo (para acotar la rueda).
    order_active_view_h: f32,
    order_avail_view_h: f32,
    /// Última área dibujada del panel (para detectar solturas fuera de la ventana).
    view_size: (f32, f32),
    /// Rectángulo de la lista activa en el último dibujo (coordenadas locales del panel).
    order_list_rect: Rect,
    /// Elemento de la vista de orden bajo el puntero.
    order_hover: Option<OrderHover>,
    /// Arrastre en curso (o pendiente de superar el umbral) en la lista activa.
    drag: Option<OrderDrag>,
    hits: Hits,
}

impl PerformancePanel {
    /// Crea el panel y toma una primera muestra. Con `settings_path = Some(ruta)` guarda los
    /// ajustes (`PerformanceSettings::save`) cada vez que cambian; con `None` solo los aplica.
    pub fn new(monitor: Monitor, settings_path: Option<PathBuf>) -> Self {
        let mut panel = Self {
            monitor,
            settings_path,
            samples: Vec::new(),
            history: History::default(),
            show_metrics: false,
            show_overlay_metrics: false,
            show_hud_popover: false,
            notice: None,
            fps_ui: FpsUiState::Inactive,
            scroll: 0.0,
            grid_view_h: 0.0,
            grid_content_h: 0.0,
            order_scroll: 0.0,
            order_avail_scroll: 0.0,
            order_active_view_h: 0.0,
            order_avail_view_h: 0.0,
            view_size: (0.0, 0.0),
            order_list_rect: Rect::default(),
            order_hover: None,
            drag: None,
            hits: Hits::default(),
        };
        panel.advance(now_ms());
        if panel.samples.is_empty() {
            panel.samples = panel.monitor.sample();
            panel.history.push_samples(&panel.samples);
        }
        panel
    }

    fn advance(&mut self, now_ms: u64) {
        if self.monitor.tick(now_ms) {
            self.samples = self.monitor.sample();
            self.history.push_samples(&self.samples);
        }
    }

    /// Ajustes vigentes del monitor.
    pub fn settings(&self) -> &PerformanceSettings {
        self.monitor.settings()
    }

    /// Últimas muestras visibles en orden canónico.
    pub fn samples(&self) -> &[MetricSample] {
        &self.samples
    }

    /// Historial de las últimas muestras con dato de cada métrica.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Verdadero si la superposición tipo Afterburner está activada en los ajustes.
    pub fn overlay_enabled(&self) -> bool {
        self.monitor.settings().overlay
    }

    /// Anclaje configurado para la superposición.
    pub fn overlay_anchor(&self) -> OverlayAnchor {
        self.monitor.settings().overlay_anchor
    }

    /// Verdadero si el selector de métricas del panel está desplegado.
    pub fn show_metrics(&self) -> bool {
        self.show_metrics
    }

    /// Verdadero si la vista "Orden del HUD" está abierta.
    pub fn show_overlay_metrics(&self) -> bool {
        self.show_overlay_metrics
    }

    /// Verdadero si el popover de configuración del HUD está abierto.
    pub fn hud_popover_open(&self) -> bool {
        self.show_hud_popover
    }

    /// Métricas activas en la superposición en el orden elegido para el HUD.
    pub fn overlay_visible(&self) -> &[MetricKind] {
        &self.monitor.settings().overlay_visible
    }

    /// Opacidad interna vigente del fondo de la superposición (0 = transparente, 100 = sólido).
    pub fn overlay_opacity(&self) -> u8 {
        self.monitor.settings().overlay_opacity
    }

    /// Transparencia visible vigente del fondo de la superposición (0..=100 %): inversa de
    /// [`Self::overlay_opacity`]. 100 = solo textos, 0 = fondo negro sólido.
    pub fn overlay_transparency(&self) -> u8 {
        self.monitor.settings().overlay_transparency()
    }

    /// Verdadero si las etiquetas de la superposición se pintan en blanco.
    pub fn overlay_labels_white(&self) -> bool {
        self.monitor.settings().overlay_labels_white
    }

    /// Sin campos de texto enfocados.
    pub fn is_typing(&self) -> bool {
        false
    }

    /// Estado actual del control de captura de FPS.
    pub fn fps_ui_state(&self) -> &FpsUiState {
        &self.fps_ui
    }

    /// Fija el estado del control de FPS (lo llama la app al lanzar el trabajo en segundo
    /// plano y al recibir su resultado). No guarda ajustes ni persiste nada.
    pub fn set_fps_ui_state(&mut self, state: FpsUiState) {
        self.fps_ui = state;
    }

    fn apply_settings(&mut self, settings: PerformanceSettings) {
        self.monitor.set_settings(settings);
        if let Some(path) = &self.settings_path {
            match self.monitor.settings().save(path) {
                Ok(()) => self.notice = None,
                Err(error) => {
                    self.notice = Some(format!(
                        "{}: {error}",
                        tr(
                            "performance.save_error",
                            "No se pudieron guardar los ajustes"
                        )
                    ));
                }
            }
        }
        self.samples = self.monitor.sample();
        self.history.push_samples(&self.samples);
        let max = (self.grid_content_h - self.grid_view_h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// Cambia entre vista extendida (`false`) y compacta (`true`), persiste y reordena la rejilla.
    pub fn set_compact(&mut self, compact: bool) {
        if self.monitor.settings().compact == compact {
            return;
        }
        let mut settings = self.monitor.settings().clone();
        settings.set_compact(compact);
        self.apply_settings(settings);
    }

    /// Muestra u oculta una métrica, persiste y vuelve a muestrear.
    pub fn toggle_metric(&mut self, kind: MetricKind) {
        let mut settings = self.monitor.settings().clone();
        settings.toggle_metric(kind);
        self.apply_settings(settings);
    }

    /// Activa o desactiva la superposición, persiste y conserva el resto de ajustes.
    pub fn set_overlay(&mut self, overlay: bool) {
        if self.monitor.settings().overlay == overlay {
            return;
        }
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay(overlay);
        if !overlay {
            self.show_overlay_metrics = false;
            self.cancel_drag();
            self.order_hover = None;
        }
        self.apply_settings(settings);
    }

    /// Cambia el anclaje de la superposición y persiste.
    pub fn set_overlay_anchor(&mut self, anchor: OverlayAnchor) {
        if self.monitor.settings().overlay_anchor == anchor {
            return;
        }
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_anchor(anchor);
        self.apply_settings(settings);
    }

    /// Muestra u oculta una métrica en la superposición, persiste y vuelve a muestrear.
    pub fn toggle_overlay_metric(&mut self, kind: MetricKind) {
        let mut settings = self.monitor.settings().clone();
        settings.toggle_overlay_metric(kind);
        self.apply_settings(settings);
    }

    /// Reemplaza las métricas de la superposición conservando el orden recibido, persiste
    /// y vuelve a muestrear.
    pub fn set_overlay_visible(&mut self, kinds: Vec<MetricKind>) {
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_visible(kinds);
        self.apply_settings(settings);
    }

    /// Mueve una métrica de la superposición `delta` posiciones (negativo arriba, positivo
    /// abajo), persiste si cambió y devuelve si se movió.
    pub fn move_overlay_metric(&mut self, kind: MetricKind, delta: i32) -> bool {
        let mut settings = self.monitor.settings().clone();
        if !settings.move_overlay_metric(kind, delta) {
            return false;
        }
        self.apply_settings(settings);
        true
    }

    fn open_overlay_order(&mut self) {
        self.show_overlay_metrics = true;
        self.show_hud_popover = false;
        self.show_metrics = false;
        self.order_scroll = 0.0;
        self.order_avail_scroll = 0.0;
        self.order_hover = None;
        self.drag = None;
    }

    /// Verdadero mientras haya un arrastre de fila pendiente o activo en la vista de orden.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Cancela el arrastre en curso sin modificar ajustes ni orden. Devuelve `true` si había
    /// algo que cancelar (y por tanto hay que repintar).
    pub fn cancel_drag(&mut self) -> bool {
        let changed = self.drag.take().is_some();
        if changed {
            self.order_hover = None;
        }
        changed
    }

    /// Orden provisional de la lista activa: el real si no hay arrastre activo; con un
    /// arrastre, la métrica arrastrada en su índice provisional (sin tocar los ajustes).
    fn display_overlay_order(&self) -> Vec<MetricKind> {
        let base = &self.monitor.settings().overlay_visible;
        match &self.drag {
            Some(drag) if drag.active => drag_order(base, drag.from, drag.target),
            _ => base.clone(),
        }
    }

    /// Elemento de la vista de orden bajo el puntero según las regiones del último dibujo.
    fn hover_at(&self, x: f32, y: f32) -> Option<OrderHover> {
        let hit = self.hits.hit(x, y)?;
        match hit.id {
            OVERLAY_ORDER_ROW => Some(OrderHover::Row(hit.extra as usize)),
            OVERLAY_REMOVE => Some(OrderHover::Remove(hit.extra as usize)),
            OVERLAY_ADD => Some(OrderHover::Add(hit.extra as usize)),
            OVERLAY_ORDER_CLOSE => Some(OrderHover::Close),
            _ => None,
        }
    }

    fn set_order_hover(&mut self, hover: Option<OrderHover>) -> bool {
        if self.order_hover != hover {
            self.order_hover = hover;
            true
        } else {
            false
        }
    }

    /// Índice destino para la coordenada `y` del puntero durante un arrastre. Auto-desplaza
    /// la lista si el puntero está cerca de los bordes o fuera de ella; fuera de la lista el
    /// destino se fija en la primera o última fila visible según la dirección.
    fn drag_target_at(&mut self, y: f32) -> usize {
        let list = self.order_list_rect;
        let len = self.monitor.settings().overlay_visible.len();
        if len == 0 || list.h <= 0.0 {
            return 0;
        }
        let content = order_content_h(len, ORDER_ROW_H, 0.0);
        let max_scroll = (content - list.h).max(0.0);
        let mut scroll = if self.order_scroll.is_finite() {
            self.order_scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        if y < list.y + DRAG_EDGE && scroll > 0.0 {
            scroll = (scroll - DRAG_SCROLL_STEP).max(0.0);
        } else if y > list.y + list.h - DRAG_EDGE && scroll < max_scroll {
            scroll = (scroll + DRAG_SCROLL_STEP).min(max_scroll);
        }
        self.order_scroll = scroll;
        let first_visible = ((scroll / ORDER_ROW_H).floor() as usize).min(len - 1);
        let last_visible = (((scroll + list.h - 0.01) / ORDER_ROW_H).floor() as usize).min(len - 1);
        if y < list.y {
            return first_visible;
        }
        if y >= list.y + list.h {
            return last_visible;
        }
        let local = scroll + (y - list.y);
        ((local / ORDER_ROW_H).floor() as usize).min(len - 1)
    }

    /// Movimiento del puntero en coordenadas locales del panel (las mismas que `click`).
    /// Actualiza el hover de filas/botones de la vista "Orden del HUD" y, si hay un arrastre,
    /// la posición de la fila fantasma, el índice destino y el auto-scroll. Devuelve `true`
    /// si hay que repintar el panel (`draw_embedded`).
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if !self.show_overlay_metrics {
            return false;
        }
        if let Some(drag) = self.drag.as_ref() {
            if !drag.active {
                let dx = x - drag.start_x;
                let dy = y - drag.start_y;
                if dx * dx + dy * dy < DRAG_THRESHOLD * DRAG_THRESHOLD {
                    let hover = self.hover_at(x, y);
                    if let Some(drag) = self.drag.as_mut() {
                        drag.x = x;
                        drag.y = y;
                    }
                    // Bajo el umbral no hay fantasma ni cambio visual salvo el hover.
                    return self.set_order_hover(hover);
                }
            }
        } else {
            let hover = self.hover_at(x, y);
            return self.set_order_hover(hover);
        }
        let before = self.drag.as_ref().map(|drag| (drag.x, drag.y, drag.target));
        let before_scroll = self.order_scroll;
        let target = self.drag_target_at(y);
        self.order_hover = None;
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        drag.x = x;
        drag.y = y;
        drag.active = true;
        drag.target = target;
        let Some((old_x, old_y, old_target)) = before else {
            return true;
        };
        target != old_target || self.order_scroll != before_scroll || x != old_x || y != old_y
    }

    /// Suelta el botón sobre la vista "Orden del HUD": si había un arrastre activo dentro
    /// del panel confirma el orden provisional y guarda `performance.json`; si no se superó
    /// el umbral, no cambió el destino o se suelta fuera del panel, cancela sin cambios.
    /// Devuelve `true` si hay que repintar.
    pub fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        self.order_hover = None;
        if !drag.active {
            return true;
        }
        let (w, h) = self.view_size;
        let inside_panel = if w > 0.0 && h > 0.0 {
            (0.0..w).contains(&x) && (0.0..h).contains(&y)
        } else {
            x >= 0.0 && y >= 0.0
        };
        if !inside_panel {
            return true;
        }
        let base = self.monitor.settings().overlay_visible.clone();
        if drag.from >= base.len() || drag.target == drag.from {
            return true;
        }
        let new_order = drag_order(&base, drag.from, drag.target);
        if new_order == base {
            return true;
        }
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_visible(new_order);
        self.apply_settings(settings);
        true
    }

    /// Fija la opacidad interna del fondo de la superposición (acotada a 0..=100 %), persiste
    /// y conserva el resto de ajustes. 0 = transparente, 100 = negro sólido.
    pub fn set_overlay_opacity(&mut self, opacity: u8) {
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_opacity(opacity);
        if settings == *self.monitor.settings() {
            return;
        }
        self.apply_settings(settings);
    }

    /// Fija la transparencia visible del fondo (0..=100 %), persiste y guarda
    /// `overlay_opacity = 100 - transparencia`. 100 = solo textos, 0 = fondo sólido.
    pub fn set_overlay_transparency(&mut self, transparency: u8) {
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_transparency(transparency);
        if settings == *self.monitor.settings() {
            return;
        }
        self.apply_settings(settings);
    }

    /// Alterna las etiquetas blancas de la superposición y persiste.
    pub fn toggle_overlay_labels_white(&mut self) {
        let mut settings = self.monitor.settings().clone();
        settings.toggle_overlay_labels_white();
        self.apply_settings(settings);
    }

    /// Pide repintado periódico mientras el panel está abierto.
    pub fn wants_ticks(&self) -> bool {
        true
    }

    /// Muestrea cuando el monitor lo pide (`Monitor::tick` con el reloj actual).
    pub fn tick(&mut self) {
        let now = now_ms();
        self.advance(now);
    }

    /// Aplica un clic en coordenadas del panel usando las regiones de la última vista dibujada.
    /// Con la vista "Orden del HUD" abierta, solo responden sus controles: pulsar una fila
    /// de la lista activa inicia un arrastre (no cambia el orden todavía); un clic fuera de
    /// la tarjeta la cierra sin activar lo de debajo. Con el popover del HUD abierto, un
    /// clic fuera de él solo lo cierra; el botón HUD sí lo alterna.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let hit = self.hits.hit(x, y);
        if self.show_overlay_metrics {
            let Some(hit) = hit.filter(|hit| is_order_region(hit.id)) else {
                if self.drag.take().is_some() {
                    // Durante un arrastre, un clic fuera de la tarjeta solo lo cancela.
                    self.order_hover = None;
                } else {
                    self.show_overlay_metrics = false;
                }
                return None;
            };
            if self.drag.as_ref().is_some_and(|drag| drag.active) {
                // Mientras se arrastra, el siguiente botón es el de soltar (`mouse_up`).
                return None;
            }
            // Un clic nuevo sin soltar el anterior descarta el arrastre pendiente (aún sin
            // superar el umbral); así un clic normal seguido de ×/+/cerrar no se bloquea.
            self.drag = None;
            match hit.id {
                OVERLAY_ORDER_CLOSE => {
                    self.show_overlay_metrics = false;
                    self.order_hover = None;
                }
                OVERLAY_REMOVE => {
                    if let Some(kind) = self
                        .monitor
                        .settings()
                        .overlay_visible
                        .get(hit.extra as usize)
                        .copied()
                    {
                        self.toggle_overlay_metric(kind);
                        self.order_hover = None;
                    }
                }
                OVERLAY_ADD => {
                    if let Some(kind) = METRIC_ORDER.get(hit.extra as usize).copied()
                        && !self.monitor.settings().is_overlay_visible(kind)
                    {
                        self.toggle_overlay_metric(kind);
                        self.order_hover = None;
                    }
                }
                OVERLAY_ORDER_ROW => {
                    let index = hit.extra as usize;
                    if let Some(&kind) = self.monitor.settings().overlay_visible.get(index) {
                        let list = self.order_list_rect;
                        let row_y = list.y - self.order_scroll + index as f32 * ORDER_ROW_H;
                        let grab_offset = if list.h > 0.0 {
                            (y - row_y).clamp(0.0, ORDER_ROW_H - 1.0)
                        } else {
                            ORDER_ROW_H / 2.0
                        };
                        self.drag = Some(OrderDrag {
                            from: index,
                            kind,
                            target: index,
                            start_x: x,
                            start_y: y,
                            x,
                            y,
                            grab_offset,
                            active: false,
                        });
                        self.order_hover = None;
                    }
                }
                // Fondo de la vista o cualquier región interior sin acción.
                _ => {}
            }
            return None;
        }
        let Some(hit) = hit else {
            self.show_metrics = false;
            self.show_hud_popover = false;
            return None;
        };
        if self.show_hud_popover && !is_popover_region(hit.id) && hit.id != HUD_BUTTON {
            self.show_hud_popover = false;
            return None;
        }
        match hit.id {
            VIEW_EXTENDED => {
                self.show_metrics = false;
                self.show_hud_popover = false;
                self.set_compact(false);
            }
            VIEW_COMPACT => {
                self.show_metrics = false;
                self.show_hud_popover = false;
                self.set_compact(true);
            }
            HUD_BUTTON => {
                self.show_hud_popover = !self.show_hud_popover;
                self.show_metrics = false;
            }
            METRICS_BUTTON => {
                self.show_metrics = !self.show_metrics;
                self.show_hud_popover = false;
            }
            OVERLAY_METRICS_BUTTON => {
                // Desde el popover del HUD: lo cierra y abre la vista "Orden del HUD".
                self.open_overlay_order();
            }
            OVERLAY_ANCHOR => {
                if let Some(anchor) = OVERLAY_ANCHORS.get(hit.extra as usize) {
                    self.set_overlay_anchor(*anchor);
                }
            }
            OVERLAY_TOGGLE => {
                let overlay = self.monitor.settings().overlay;
                self.set_overlay(!overlay);
            }
            METRIC_TOGGLE => {
                if let Some(kind) = METRIC_ORDER.get(hit.extra as usize) {
                    self.toggle_metric(*kind);
                }
            }
            OVERLAY_METRIC => {
                if let Some(kind) = METRIC_ORDER.get(hit.extra as usize) {
                    self.toggle_overlay_metric(*kind);
                }
            }
            OVERLAY_TRANSPARENCY => {
                if let Some(transparency) = OVERLAY_TRANSPARENCIES.get(hit.extra as usize) {
                    self.set_overlay_transparency(*transparency);
                }
            }
            OVERLAY_LABELS_WHITE => {
                self.toggle_overlay_labels_white();
            }
            HUD_POPOVER => {}
            _ => {
                self.show_metrics = false;
                self.show_hud_popover = false;
            }
        }
        None
    }

    /// Escape cancela primero un arrastre en curso (sin cerrar la vista); si no hay arrastre,
    /// cierra la vista de orden, el selector o el popover abierto (y consume la tecla).
    pub fn key(&mut self, vk: u32, _ctrl: bool, _shift: bool) -> bool {
        const VK_ESCAPE: u32 = 0x1B;
        if vk != VK_ESCAPE {
            return false;
        }
        if self.cancel_drag() {
            return true;
        }
        let any_open = self.show_metrics || self.show_overlay_metrics || self.show_hud_popover;
        if any_open {
            self.show_metrics = false;
            self.show_overlay_metrics = false;
            self.show_hud_popover = false;
        }
        any_open
    }

    /// Sin edición de texto: no inserta caracteres.
    pub fn char_input(&mut self, _ch: char) -> bool {
        false
    }

    /// Rueda dentro de la vista "Orden del HUD": desplaza la lista de activas y, cuando llega
    /// a un extremo, el resto del desplazamiento pasa a la lista de disponibles.
    fn scroll_overlay_order(&mut self, delta: i32) -> bool {
        let step = delta as f32 / 120.0 * ORDER_SCROLL_STEP;
        if !step.is_finite() || step == 0.0 {
            return false;
        }
        let desired = -step;
        let active_rows = self.monitor.settings().overlay_visible.len();
        let active_content = order_content_h(active_rows, ORDER_ROW_H, 0.0);
        let active_max = (active_content - self.order_active_view_h).max(0.0);
        let next_active = (self.order_scroll + desired).clamp(0.0, active_max);
        let remainder = desired - (next_active - self.order_scroll);

        let available = overlay_addable_metrics(self.monitor.settings());
        let avail_rows = available.len().div_ceil(ORDER_AVAIL_COLS);
        let avail_content = order_content_h(avail_rows, ORDER_AVAIL_CHIP_H, ORDER_AVAIL_GAP);
        let avail_max = (avail_content - self.order_avail_view_h).max(0.0);
        let next_avail = (self.order_avail_scroll + remainder).clamp(0.0, avail_max);
        let changed = next_active != self.order_scroll || next_avail != self.order_avail_scroll;
        self.order_scroll = next_active;
        self.order_avail_scroll = next_avail;
        changed
    }

    /// Desplaza la rejilla de tarjetas o, con la vista "Orden del HUD" abierta, sus listas
    /// (primero la de activas y, al llegar al extremo, la de disponibles). Con el selector
    /// de métricas del panel abierto no hace nada.
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.show_overlay_metrics {
            return self.scroll_overlay_order(delta);
        }
        if self.show_metrics {
            return false;
        }
        let max = (self.grid_content_h - self.grid_view_h).max(0.0);
        if max <= 0.0 {
            return false;
        }
        let before = self.scroll;
        let step = delta as f32 / 120.0 * 96.0;
        let next = if step.is_finite() {
            self.scroll - step
        } else {
            self.scroll
        };
        self.scroll = if next.is_finite() {
            next.clamp(0.0, max)
        } else {
            0.0
        };
        self.scroll != before
    }

    /// Sin edición de texto: no pega nada.
    pub fn paste(&mut self, _text: &str) -> bool {
        false
    }

    /// Sin edición de texto: no hay nada que copiar.
    pub fn copy(&self) -> Option<String> {
        None
    }

    /// Dibuja la vista completa en `size` DIPs.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_view(painter, theme, size, false)
    }

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera, desde (0, 0) y con
    /// tarjetas de vidrio.
    ///
    /// Layout:
    /// - Barra superior de 32 DIP (una sola fila): segmentado Extendido/Compacto a la
    ///   izquierda (`VIEW_EXTENDED`, `VIEW_COMPACT`), botón HUD (`HUD_BUTTON`, resaltado si
    ///   la superposición está activa o su popover abierto), botón Métricas (`METRICS_BUTTON`)
    ///   a la derecha y, en embebido, el título "Rendimiento" centrado.
    /// - Rejilla de tarjetas agrupada por familias (orden de [`MetricGroup::ALL`]) en orden
    ///   canónico dentro de cada bloque; en vista extendida cada bloque con métricas lleva un
    ///   rótulo de 10 DIP. La rejilla empieza justo bajo la barra y hace scroll con rueda.
    /// - Popover del HUD (`HUD_POPOVER`) anclado bajo el botón HUD y alineado a la derecha;
    ///   lo pinta [`Self::draw_hud_popover`] después de la rejilla. Su botón "Métricas de la
    ///   superposición" abre la vista "Orden del HUD".
    /// - Vista "Orden del HUD" (`OVERLAY_ORDER_POPUP`, tarjeta flotante de hasta 600×244 DIP
    ///   en embebido): vista previa en vivo de la píldora, lista de métricas activas que se
    ///   reordena arrastrando filas (× para quitar) con scroll y métricas disponibles para
    ///   añadir (+) con scroll.
    /// - Fila de estado de la captura de FPS al pie, encima de la nota de métricas sin dato:
    ///   solo se muestra al iniciar, capturar o fallar; la app la actualiza con
    ///   [`Self::set_fps_ui_state`] y decide la captura según la superposición.
    /// - Selector de métricas visibles del panel de 4 columnas × hasta 6 filas, encima de todo.
    ///
    /// Regiones: `VIEW_EXTENDED`, `VIEW_COMPACT`, `HUD_BUTTON`, `METRICS_BUTTON`,
    /// `HUD_POPOVER`, `OVERLAY_TOGGLE`, `OVERLAY_ANCHOR`, `OVERLAY_TRANSPARENCY`,
    /// `OVERLAY_LABELS_WHITE`, `OVERLAY_METRICS_BUTTON`, `METRIC_TOGGLE` (extra = índice en
    /// [`METRIC_ORDER`]), `OVERLAY_ORDER_POPUP`, `OVERLAY_ORDER_CLOSE`, `OVERLAY_ORDER_ROW`,
    /// `OVERLAY_REMOVE` (extra = índice en `overlay_visible`) y `OVERLAY_ADD` (extra =
    /// índice en [`METRIC_ORDER`]). El arrastre se gestiona con `click` (inicio),
    /// `mouse_move` (destino provisional) y `mouse_up` (confirmar o cancelar).
    ///
    /// Selector de métricas visibles: celdas de 24 DIP en embebido → 34 + 144 + 6 = 184 DIP de
    /// alto como máximo con 6 filas (4 columnas × 6 = 24 celdas; caben las 22 actuales y hasta
    /// 24), ancho máximo 600 DIP embebido / 640 DIP en ventana. Solo lista métricas con dato.
    /// El shell entrega el área en 628×324 y, tras las sub-pestañas (30 DIP), el panel recibe
    /// 628×294; el selector empieza en y≈42 y termina en y≈226 como mucho (6 filas), así que
    /// cabe sin scroll. Si aun así no cupiera abajo, se empuja hacia arriba.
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
        let (width, height) = size;
        self.view_size = size;
        self.hits.clear();

        if !embedded {
            draw_header(
                painter,
                theme,
                "\u{E9D9}",
                &tr("performance.title", "Rendimiento"),
                &tr(
                    "performance.subtitle",
                    "Métricas del sistema en tiempo real",
                ),
                width,
            )?;
        }

        let margin = if embedded { 14.0 } else { 24.0 };
        let inner_w = (width - margin * 2.0).max(0.0);
        if inner_w < 200.0 || height < if embedded { 110.0 } else { 260.0 } {
            return Ok(());
        }

        let compact = self.monitor.settings().compact;
        let overlay_on = self.monitor.settings().overlay;
        let bar_y = if embedded { 4.0 } else { 82.0 };
        let bar_h = 32.0;
        let button_font = if embedded { 11.5 } else { 12.5 };

        // Segmentado Extendido/Compacto a la izquierda.
        let seg_w = if embedded {
            150.0_f32.min(inner_w * 0.5)
        } else {
            220.0_f32.min(inner_w * 0.5)
        };
        let seg_rect = Rect::new(margin, bar_y, seg_w, bar_h);
        let extended_label = tr("performance.extended", "Extendido");
        let compact_label = tr("performance.compact", "Compacto");
        widgets::segmented(
            painter,
            theme,
            VIEW_EXTENDED,
            &[VIEW_EXTENDED, VIEW_COMPACT],
            seg_rect,
            &[extended_label.as_str(), compact_label.as_str()],
            usize::from(compact),
        )?;
        let half = seg_rect.w / 2.0;
        self.hits.add(
            VIEW_EXTENDED,
            Rect::new(seg_rect.x, seg_rect.y, half, seg_rect.h),
            0,
        );
        self.hits.add(
            VIEW_COMPACT,
            Rect::new(seg_rect.x + half, seg_rect.y, half, seg_rect.h),
            0,
        );

        // Botones a la derecha: HUD (abre su popover) y Métricas (selector de visibles).
        let metrics_text = tr("performance.metrics_button", "Métricas");
        let hud_text = tr("performance.hud_button", "HUD");
        let metrics_w = (painter.measure_text(&metrics_text, button_font, 600) + 44.0)
            .clamp(if embedded { 96.0 } else { 112.0 }, 132.0)
            .min(inner_w * 0.4);
        let hud_w = (painter.measure_text(&hud_text, button_font, 600) + 44.0)
            .clamp(if embedded { 78.0 } else { 90.0 }, 112.0)
            .min(inner_w * 0.3);
        let button_gap = 6.0;
        let metrics_rect = Rect::new(margin + inner_w - metrics_w, bar_y, metrics_w, bar_h);
        let hud_rect = Rect::new(metrics_rect.x - button_gap - hud_w, bar_y, hud_w, bar_h);

        // Botón HUD: resaltado si la superposición está activa o el popover está abierto.
        let hud_active = overlay_on || self.show_hud_popover;
        let (hud_fill, hud_color) = if hud_active {
            (theme.accent, theme.on_accent)
        } else if embedded {
            (theme.glass_strong, theme.text)
        } else {
            (theme.card, theme.text)
        };
        painter.rounded_rect(hud_rect, 16.0, hud_fill)?;
        painter.icon(
            "\u{E7F4}",
            Rect::new(hud_rect.x + 7.0, hud_rect.y, 16.0, hud_rect.h),
            13.0,
            hud_color,
            Align::Center,
        )?;
        let hud_label = ellipsize(
            painter,
            &hud_text,
            button_font,
            600,
            (hud_rect.w - 32.0).max(0.0),
        );
        painter.text(
            &hud_label,
            Rect::new(
                hud_rect.x + 24.0,
                hud_rect.y,
                (hud_rect.w - 30.0).max(0.0),
                hud_rect.h,
            ),
            TextStyle::new(button_font, 600, hud_color, Align::Center),
        )?;
        self.hits.add_painted(painter, HUD_BUTTON, hud_rect, 0);

        let (fill, color) = if self.show_metrics {
            (theme.accent, theme.on_accent)
        } else if embedded {
            (theme.glass_strong, theme.text)
        } else {
            (theme.card, theme.text)
        };
        painter.rounded_rect(metrics_rect, 16.0, fill)?;
        painter.icon(
            "\u{E713}",
            Rect::new(metrics_rect.x + 8.0, metrics_rect.y, 16.0, metrics_rect.h),
            13.0,
            color,
            Align::Center,
        )?;
        let metrics_label = ellipsize(
            painter,
            &metrics_text,
            button_font,
            600,
            (metrics_rect.w - 34.0).max(0.0),
        );
        painter.text(
            &metrics_label,
            Rect::new(
                metrics_rect.x + 24.0,
                metrics_rect.y,
                (metrics_rect.w - 32.0).max(0.0),
                metrics_rect.h,
            ),
            TextStyle::new(button_font, 600, color, Align::Center),
        )?;
        self.hits
            .add_painted(painter, METRICS_BUTTON, metrics_rect, 0);

        // Centro de la barra: aviso de guardado o título "Rendimiento" en embebido.
        let mid_x = seg_rect.x + seg_rect.w + 10.0;
        let mid_w = (hud_rect.x - 8.0 - mid_x).max(0.0);
        if let Some(notice) = &self.notice {
            if mid_w > 30.0 {
                let text = ellipsize(painter, notice, 11.0, 500, mid_w);
                painter.text(
                    &text,
                    Rect::new(mid_x, bar_y, mid_w, bar_h),
                    TextStyle::new(11.0, 500, theme.danger, Align::Left),
                )?;
            }
        } else if embedded && mid_w > 40.0 {
            let title = ellipsize(
                painter,
                &tr("performance.title", "Rendimiento"),
                14.5,
                600,
                mid_w,
            );
            painter.text(
                &title,
                Rect::new(mid_x, bar_y, mid_w, bar_h),
                TextStyle::new(14.5, 600, theme.text, Align::Center),
            )?;
        }

        let grid_top = if embedded {
            bar_y + bar_h + 8.0
        } else {
            bar_y + bar_h + 14.0
        };

        // Solo se dibujan las métricas con dato; las demás se listan en el pie.
        let mut shown: Vec<&MetricSample> = Vec::new();
        let mut hidden: Vec<MetricKind> = Vec::new();
        for sample in &self.samples {
            if sample.value.is_some_and(f32::is_finite) {
                shown.push(sample);
            } else {
                hidden.push(sample.kind);
            }
        }
        let count = shown.len();
        let capturing = matches!(self.fps_ui, FpsUiState::Active { .. });
        let note_hidden = note_hidden_kinds(&hidden, capturing);
        let show_footer = count > 0 && !note_hidden.is_empty();
        // La fila de FPS solo ocupa sitio mientras se inicia, captura o falla.
        let show_fps_row = matches!(
            self.fps_ui,
            FpsUiState::Starting | FpsUiState::Active { .. } | FpsUiState::Failed(_)
        );
        let bottom_margin = if embedded { 6.0 } else { 22.0 };
        let footer_h = if show_footer { 18.0 } else { 0.0 };
        let footer_gap = if show_footer { FPS_ROW_GAP } else { 0.0 };
        // Al pie se reservan la fila de FPS (si se muestra) y, debajo, la nota de sin datos.
        let bottom_reserved = if show_fps_row {
            FPS_ROW_H + footer_gap
        } else {
            0.0
        } + footer_h;
        let grid_rect = Rect::new(
            margin,
            grid_top,
            inner_w,
            (height - grid_top - bottom_margin - bottom_reserved).max(0.0),
        );
        let fps_y = height - bottom_margin - bottom_reserved;

        let cols: usize = if !compact {
            if inner_w >= 660.0 { 3 } else { 2 }
        } else if inner_w >= 680.0 {
            4
        } else {
            3
        };
        let card_h = if compact {
            CARD_H_COMPACT
        } else {
            CARD_H_EXTENDED
        };
        let card_w = ((inner_w - CARD_GAP * (cols as f32 - 1.0)) / cols as f32).max(0.0);

        // Rejilla agrupada por familias en orden fijo; dentro de cada bloque, orden canónico.
        let mut grouped: Vec<&MetricSample> = Vec::with_capacity(count);
        let mut counts: Vec<(MetricGroup, usize)> = Vec::with_capacity(MetricGroup::ALL.len());
        for group in MetricGroup::ALL {
            let before = grouped.len();
            for sample in &shown {
                if metric_group(sample.kind) == group {
                    grouped.push(sample);
                }
            }
            counts.push((group, grouped.len() - before));
        }
        let plan = plan_grouped_grid(&counts, cols, card_h, !compact);
        self.grid_view_h = grid_rect.h;
        self.grid_content_h = plan.content_h;
        let max_scroll = (plan.content_h - grid_rect.h).max(0.0);
        self.scroll = if self.scroll.is_finite() {
            self.scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };

        if count == 0 {
            let message = if hidden.is_empty() {
                tr("performance.no_metrics", "Sin métricas visibles")
            } else {
                tr(
                    "performance.no_data",
                    "Sin datos disponibles en este equipo",
                )
            };
            painter.text(
                &ellipsize(painter, &message, 12.5, 400, (grid_rect.w - 16.0).max(0.0)),
                grid_rect,
                TextStyle::new(12.5, 400, theme.muted, Align::Center),
            )?;
        } else if grid_rect.h > 8.0 {
            painter.push_clip(grid_rect);
            for (group, y) in &plan.headers {
                let y = grid_rect.y - self.scroll + *y;
                if y + GROUP_LABEL_H < grid_rect.y || y > grid_rect.y + grid_rect.h {
                    continue;
                }
                let label = group_label(*group);
                painter.text(
                    &label,
                    Rect::new(
                        grid_rect.x + 2.0,
                        y,
                        (grid_rect.w - 4.0).max(0.0),
                        GROUP_LABEL_H,
                    ),
                    TextStyle::new(10.0, 700, theme.muted, Align::Left),
                )?;
            }
            for (index, (y, col)) in plan.cards.iter().enumerate() {
                let Some(sample) = grouped.get(index) else {
                    continue;
                };
                let rect = Rect::new(
                    grid_rect.x + *col as f32 * (card_w + CARD_GAP),
                    grid_rect.y - self.scroll + *y,
                    card_w,
                    card_h,
                );
                if rect.y + rect.h < grid_rect.y || rect.y > grid_rect.y + grid_rect.h {
                    continue;
                }
                let color = metric_rgba(sample.kind, theme);
                draw_metric_card(
                    painter,
                    theme,
                    rect,
                    sample,
                    color,
                    &self.history,
                    !compact,
                    embedded,
                )?;
            }
            painter.pop_clip();
            if max_scroll > 0.0 {
                let track = grid_rect.h;
                let thumb = (track * track / plan.content_h).clamp(24.0_f32.min(track), track);
                let y = grid_rect.y + (track - thumb) * (self.scroll / max_scroll);
                painter.rounded_rect(
                    Rect::new(grid_rect.x + grid_rect.w - 4.0, y, 4.0, thumb),
                    2.0,
                    theme.muted.with_alpha(110),
                )?;
            }
        }

        // Fila de estado de la captura de FPS al pie (solo si está activa, iniciándose o falló).
        if show_fps_row {
            self.draw_fps_row(painter, theme, margin, inner_w, fps_y, embedded)?;
        }

        // Pie con las métricas visibles que este equipo no sabe medir (con captura de FPS
        // activa no se enumera FPS: de su estado se encarga la fila superior).
        if show_footer {
            let names: Vec<String> = note_hidden.iter().copied().map(metric_label).collect();
            let line = tr(
                "performance.hidden_metrics",
                "Sin datos en este equipo: {list}",
            )
            .replace("{list}", &names.join(", "));
            let footer_y = height - bottom_margin - 16.0;
            let text = ellipsize(painter, &line, 11.0, 500, inner_w);
            painter.text(
                &text,
                Rect::new(margin, footer_y, inner_w, 16.0),
                TextStyle::new(11.0, 500, theme.muted.with_alpha(190), Align::Left),
            )?;
        }

        // Popover de configuración del HUD (encima de la rejilla).
        if self.show_hud_popover {
            self.draw_hud_popover(painter, theme, margin, inner_w, bar_y + bar_h, embedded)?;
        }

        // Vista "Orden del HUD" (vista previa + listas), encima de la rejilla y del popover.
        if self.show_overlay_metrics {
            let preferred_y = bar_y + bar_h + 6.0;
            self.draw_overlay_order(
                painter,
                theme,
                margin,
                inner_w,
                preferred_y,
                height,
                embedded,
            )?;
        }

        // Selector flotante de métricas visibles del panel, encima de la rejilla.
        // Lista siempre las 22 métricas del catálogo, con dato o sin él.
        if self.show_metrics {
            let title = tr("performance.metrics_title", "Métricas visibles");
            // 4 columnas × hasta 6 filas (24 celdas: 22 actuales y hasta 24 previstas; celda
            // de 24 DIP en embebido -> máximo 34 + 144 + 6 = 184 DIP de alto). La geometría
            // se acota al alto visible.
            let preferred_y = bar_y + bar_h + 6.0;
            let layout =
                metric_popup_layout(METRIC_ORDER.len(), embedded, inner_w, preferred_y, height);
            let cols = layout.cols;
            let header_h = layout.header_h;
            let cell_h = layout.cell_h;
            let panel_w = layout.panel_w;
            let panel_x = margin + inner_w - panel_w;
            let rect = Rect::new(panel_x, layout.panel_y, panel_w, layout.panel_h);
            if embedded {
                painter.rounded_rect(rect, 14.0, theme.line)?;
                let inner = Rect::new(
                    rect.x + 1.0,
                    rect.y + 1.0,
                    (rect.w - 2.0).max(0.0),
                    (rect.h - 2.0).max(0.0),
                );
                painter.rounded_rect(inner, 13.0, theme.window.with_alpha(238))?;
            } else {
                painter.rounded_rect(
                    Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0),
                    17.0,
                    theme.track,
                )?;
                painter.rounded_rect(rect, 16.0, theme.card)?;
            }
            painter.text(
                &title,
                Rect::new(
                    rect.x + 16.0,
                    rect.y + if embedded { 5.0 } else { 10.0 },
                    (rect.w - 32.0).max(0.0),
                    22.0,
                ),
                TextStyle::new(
                    if embedded { 12.5 } else { 14.0 },
                    600,
                    theme.text,
                    Align::Left,
                ),
            )?;
            if !embedded {
                painter.text(
                    &tr("performance.metrics_hint", "Elige qué métricas mostrar"),
                    Rect::new(rect.x + 16.0, rect.y + 31.0, (rect.w - 32.0).max(0.0), 16.0),
                    TextStyle::new(11.5, 400, theme.muted, Align::Left),
                )?;
            }
            let cell_w = (rect.w - 20.0) / cols as f32;
            for (slot, kind) in METRIC_ORDER.iter().enumerate() {
                let row = slot / cols;
                let col = slot % cols;
                let cell = Rect::new(
                    rect.x + 10.0 + col as f32 * cell_w,
                    rect.y + header_h + row as f32 * cell_h,
                    cell_w,
                    cell_h,
                );
                let on = self.monitor.settings().is_visible(*kind);
                let has_data = sample_has_data(&self.samples, *kind);
                let sw_cell_w = if embedded { 34.0 } else { 40.0 };
                let label_w = (cell.w - sw_cell_w - 16.0).max(0.0);
                let label_font = if embedded { 11.0 } else { 12.5 };
                let label = ellipsize(painter, &metric_label(*kind), label_font, 500, label_w);
                // Sin dato se atenúa el texto, pero se puede activar o desactivar igual.
                let label_color = match (on, has_data) {
                    (true, true) => theme.text,
                    (true, false) => theme.text.with_alpha(160),
                    (false, true) => theme.muted,
                    (false, false) => theme.muted.with_alpha(150),
                };
                painter.text(
                    &label,
                    Rect::new(cell.x + 4.0, cell.y, label_w, cell.h),
                    TextStyle::new(label_font, 500, label_color, Align::Left),
                )?;
                let sw_h = if embedded { 18.0 } else { 22.0 };
                let switch_rect = Rect::new(
                    cell.x + cell.w - sw_cell_w - 8.0,
                    cell.y + (cell.h - sw_h) / 2.0,
                    sw_cell_w,
                    sw_h,
                );
                widgets::switch(painter, theme, METRIC_TOGGLE, switch_rect, on)?;
                self.hits
                    .add_painted(painter, METRIC_TOGGLE, cell, slot as u64);
            }
        }
        Ok(())
    }

    /// Intersección de dos rectángulos; `None` si no se solapan.
    fn intersect_rect(a: Rect, b: Rect) -> Option<Rect> {
        let x0 = a.x.max(b.x);
        let y0 = a.y.max(b.y);
        let x1 = (a.x + a.w).min(b.x + b.w);
        let y1 = (a.y + a.h).min(b.y + b.h);
        if x1 <= x0 || y1 <= y0 {
            None
        } else {
            Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
        }
    }

    /// Vista "Orden del HUD": tarjeta flotante con vista previa en vivo de la píldora,
    /// lista de métricas activas que se reordena arrastrando filas (× para quitar) y
    /// disponibles para añadir (+) con clic.
    /// Regiones: `OVERLAY_ORDER_POPUP`, `OVERLAY_ORDER_CLOSE`, `OVERLAY_ORDER_ROW`,
    /// `OVERLAY_REMOVE` (extra = índice en `overlay_visible`) y `OVERLAY_ADD` (extra =
    /// índice en [`METRIC_ORDER`]).
    #[allow(clippy::too_many_arguments)]
    fn draw_overlay_order(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        margin: f32,
        inner_w: f32,
        preferred_y: f32,
        height: f32,
        embedded: bool,
    ) -> Result<()> {
        // Orden que se pinta (provisional si hay un arrastre activo) y estado del arrastre.
        let display_order = self.display_overlay_order();
        let drag_active = self.drag.as_ref().filter(|drag| drag.active).cloned();
        // Tamaño del HUD con el orden que se ve (incluido el provisional) para dimensionar
        // la vista previa y su línea de información.
        let mut preview_settings = self.monitor.settings().clone();
        preview_settings.overlay_visible = display_order.clone();
        let hud_size = overlay_size(&self.samples, &preview_settings);
        let preview_fields = overlay_fields(&self.samples, &preview_settings);
        let hud_rows = layout_overlay_rows(&preview_fields, OVERLAY_MAX_WIDTH)
            .len()
            .max(1);
        let panel_w = inner_w.min(if embedded { 600.0 } else { 640.0 });
        let card_inner_w = (panel_w - ORDER_PAD * 2.0).max(0.0);
        let (_, preview_card_h) = preview_fit(card_inner_w, hud_size);
        let layout = order_popup_layout(
            embedded,
            margin,
            inner_w,
            preferred_y,
            height,
            preview_card_h,
        );
        let rect = layout.rect;
        if rect.h < 160.0 || rect.w < 260.0 {
            return Ok(());
        }
        let radius = 14.0;
        painter.rounded_rect(
            Rect::new(rect.x + 1.0, rect.y + 3.0, (rect.w - 2.0).max(0.0), rect.h),
            radius,
            Rgba(0, 0, 0, 60),
        )?;
        painter.rounded_rect(rect, radius, theme.card)?;
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
        self.hits.add_painted(painter, OVERLAY_ORDER_POPUP, rect, 0);

        // Cabecera: título, pista de arrastre y botón de cierre.
        let header = Rect::new(
            rect.x + ORDER_PAD,
            rect.y + ORDER_PAD,
            (rect.w - ORDER_PAD * 2.0).max(0.0),
            ORDER_HEADER_H,
        );
        let close = Rect::new(header.x + header.w - 22.0, header.y - 1.0, 22.0, 22.0);
        let title_w = (header.w - 30.0).max(0.0);
        let title = ellipsize(
            painter,
            &tr("performance.overlay.order_title", "Orden del HUD"),
            13.5,
            700,
            title_w,
        );
        painter.text(
            &title,
            Rect::new(header.x, header.y, title_w, header.h),
            TextStyle::new(13.5, 700, theme.text, Align::Left),
        )?;
        let title_used = painter.measure_text(&title, 13.5, 700);
        let hint_x = header.x + title_used + 12.0;
        let hint_w = (close.x - 8.0 - hint_x).max(0.0);
        if hint_w > 24.0 {
            let hint = ellipsize(
                painter,
                &tr("performance.overlay.drag_hint", "Arrastra para ordenar"),
                10.5,
                500,
                hint_w,
            );
            painter.text(
                &hint,
                Rect::new(hint_x, header.y, hint_w, header.h),
                TextStyle::new(10.5, 500, theme.muted, Align::Left),
            )?;
        }
        let close_hover = self.order_hover == Some(OrderHover::Close);
        self.draw_order_button(painter, theme, close, "×", true, close_hover, embedded)?;
        self.hits
            .add_painted(painter, OVERLAY_ORDER_CLOSE, close, 0);

        // Vista previa: el HUD entero escalado para que quepa a lo ancho de la tarjeta (nunca
        // se amplía) y centrado; con un arrastre activo usa el orden provisional.
        let preview = layout.preview;
        if preview.h > 0.0 {
            painter.rounded_rect(preview, 12.0, PREVIEW_BG)?;
            painter.round_rect_stroke(preview, 12.0, 1.0, PREVIEW_BORDER)?;
            let inner_w = (preview.w - ORDER_PREVIEW_PAD * 2.0).max(1.0);
            let inner_h = (preview.h - ORDER_PREVIEW_PAD * 2.0).max(1.0);
            let mut scale = if hud_size.0.is_finite() && hud_size.0 > 0.0 {
                (inner_w / hud_size.0).min(1.0)
            } else {
                1.0
            };
            if hud_size.1.is_finite() && hud_size.1 > 0.0 {
                scale = scale.min(inner_h / hud_size.1);
            }
            let scale = if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            };
            let scaled_w = (hud_size.0 * scale).max(0.0);
            let scaled_h = (hud_size.1 * scale).max(0.0);
            let dx = preview.x + ORDER_PREVIEW_PAD + ((inner_w - scaled_w) / 2.0).max(0.0);
            let dy = preview.y + ORDER_PREVIEW_PAD + ((inner_h - scaled_h) / 2.0).max(0.0);
            let clip = Rect::new(
                preview.x + 1.0,
                preview.y + 1.0,
                (preview.w - 2.0).max(0.0),
                (preview.h - 2.0).max(0.0),
            );
            painter.push_clip(clip);
            let samples = &self.samples;
            let drawn = painter.with_transform(scale, dx, dy, |p| {
                draw_overlay(p, theme, samples, &preview_settings)
            });
            painter.pop_clip();
            drawn?;
        }
        // Línea tenue con el ancho y las filas que ocupará el HUD (aviso si son varias).
        if layout.info.w > 8.0 {
            let base = tr(
                "performance.overlay.size_hint",
                "{width} px · {rows} fila(s)",
            )
            .replace("{width}", &format!("{:.0}", hud_size.0.round()))
            .replace("{rows}", &hud_rows.to_string());
            let info_text = if hud_rows > 1 {
                format!(
                    "{base} · {}",
                    tr(
                        "performance.overlay.multi_row_hint",
                        "el HUD se reparte en varias filas"
                    )
                )
            } else {
                base
            };
            let info_label = ellipsize(painter, &info_text, 10.0, 500, layout.info.w);
            painter.text(
                &info_label,
                layout.info,
                TextStyle::new(10.0, 500, theme.muted, Align::Left),
            )?;
        }

        if layout.list_h < 8.0 {
            return Ok(());
        }
        let list_y = layout.list_y;
        let list_h = layout.list_h;

        // Separador vertical entre columnas.
        painter.rounded_rect(
            Rect::new(
                layout.separator_x,
                layout.columns_header_y + 2.0,
                1.0,
                (list_y + list_h - layout.columns_header_y - 4.0).max(0.0),
            ),
            0.5,
            theme.border,
        )?;

        // Rótulos de sección.
        let active_title =
            tr("performance.overlay.active_title", "En la superposición").to_uppercase();
        let available_title =
            tr("performance.overlay.available_title", "Disponibles").to_uppercase();
        painter.text(
            &ellipsize(painter, &active_title, 10.0, 700, layout.left_w),
            Rect::new(
                layout.left_x,
                layout.columns_header_y,
                layout.left_w,
                ORDER_COL_HEADER_H,
            ),
            TextStyle::new(10.0, 700, theme.muted, Align::Left),
        )?;
        painter.text(
            &ellipsize(painter, &available_title, 10.0, 700, layout.right_w),
            Rect::new(
                layout.right_x,
                layout.columns_header_y,
                layout.right_w,
                ORDER_COL_HEADER_H,
            ),
            TextStyle::new(10.0, 700, theme.muted, Align::Left),
        )?;

        // Lista de métricas activas en el orden de overlay_visible (o el provisional del
        // arrastre). Cada fila se registra antes que su botón × para que este tenga prioridad.
        let active: Vec<MetricKind> = display_order;
        let active_content = order_content_h(active.len(), ORDER_ROW_H, 0.0);
        let active_max = (active_content - list_h).max(0.0);
        self.order_active_view_h = list_h;
        self.order_scroll = if self.order_scroll.is_finite() {
            self.order_scroll.clamp(0.0, active_max)
        } else {
            0.0
        };
        let left_list = Rect::new(layout.left_x, list_y, layout.left_w, list_h);
        self.order_list_rect = left_list;
        if active.is_empty() {
            let empty = tr(
                "performance.overlay.empty",
                "Sin métricas en la superposición",
            );
            let text = ellipsize(painter, &empty, 11.0, 500, (left_list.w - 8.0).max(0.0));
            painter.text(
                &text,
                Rect::new(
                    left_list.x + 4.0,
                    list_y,
                    (left_list.w - 8.0).max(0.0),
                    ORDER_ROW_H,
                ),
                TextStyle::new(11.0, 500, theme.muted, Align::Left),
            )?;
        } else {
            let dragging = drag_active.is_some();
            let remove_x = left_list.x + left_list.w - ORDER_ROW_RIGHT_PAD - ORDER_BTN;
            painter.push_clip(left_list);
            for (index, kind) in active.iter().enumerate() {
                let row_y = list_y - self.order_scroll + index as f32 * ORDER_ROW_H;
                if row_y + ORDER_ROW_H <= list_y || row_y >= list_y + list_h {
                    continue;
                }
                let row = Rect::new(left_list.x, row_y, left_list.w, ORDER_ROW_H);
                // Hueco de la fila que se arrastra: la fila fantasma se pinta encima.
                if drag_active.as_ref().is_some_and(|drag| drag.kind == *kind) {
                    let slot = Rect::new(row.x, row.y + 1.0, row.w, ORDER_ROW_BG_H);
                    painter.rounded_rect(slot, 8.0, theme.accent_soft)?;
                    painter.round_rect_stroke(slot, 8.0, 1.0, theme.accent.with_alpha(150))?;
                    continue;
                }
                let hovered_row = !dragging
                    && (self.order_hover == Some(OrderHover::Row(index))
                        || self
                            .drag
                            .as_ref()
                            .is_some_and(|drag| !drag.active && drag.from == index));
                let row_bg = if hovered_row {
                    theme.glass_hover
                } else {
                    theme.glass
                };
                painter.rounded_rect(
                    Rect::new(row.x, row.y + 1.0, row.w, ORDER_ROW_BG_H),
                    8.0,
                    row_bg,
                )?;
                let cy = row.y + ORDER_ROW_H / 2.0;
                painter.rounded_rect(
                    Rect::new(row.x + 10.0, cy - 4.0, 8.0, 8.0),
                    4.0,
                    metric_rgba(*kind, theme),
                )?;
                let label_x = row.x + 24.0;
                let label_w = (remove_x - 6.0 - label_x).max(0.0);
                let label = ellipsize(painter, &metric_label(*kind), 11.5, 600, label_w);
                painter.text(
                    &label,
                    Rect::new(label_x, row.y, label_w, ORDER_ROW_H),
                    TextStyle::new(11.5, 600, theme.text, Align::Left),
                )?;
                if !dragging && let Some(hit_rect) = Self::intersect_rect(row, left_list) {
                    self.hits
                        .add_painted(painter, OVERLAY_ORDER_ROW, hit_rect, index as u64);
                }
                let remove = Rect::new(
                    remove_x,
                    row.y + (ORDER_ROW_H - ORDER_BTN) / 2.0,
                    ORDER_BTN,
                    ORDER_BTN,
                );
                let remove_hover = !dragging && self.order_hover == Some(OrderHover::Remove(index));
                self.draw_order_button(painter, theme, remove, "×", true, remove_hover, embedded)?;
                if !dragging && let Some(hit_rect) = Self::intersect_rect(remove, left_list) {
                    self.hits
                        .add_painted(painter, OVERLAY_REMOVE, hit_rect, index as u64);
                }
            }
            painter.pop_clip();
            self.draw_order_scrollbar(
                painter,
                theme,
                left_list,
                active_content,
                self.order_scroll,
            )?;
            // Fila fantasma resaltada que sigue al puntero (acotada al alto de la lista).
            if let Some(drag) = &drag_active {
                let ghost_y = (drag.y - drag.grab_offset)
                    .clamp(list_y, (list_y + list_h - ORDER_ROW_H).max(list_y));
                let ghost_bg = Rect::new(left_list.x, ghost_y + 1.0, left_list.w, ORDER_ROW_BG_H);
                painter.rounded_rect(
                    Rect::new(
                        ghost_bg.x + 1.0,
                        ghost_bg.y + 3.0,
                        (ghost_bg.w - 2.0).max(0.0),
                        ghost_bg.h,
                    ),
                    9.0,
                    Rgba(0, 0, 0, 85),
                )?;
                painter.rounded_rect(ghost_bg, 8.0, theme.glass_strong)?;
                painter.round_rect_stroke(ghost_bg, 8.0, 1.5, theme.accent)?;
                let cy = ghost_bg.y + ORDER_ROW_BG_H / 2.0;
                painter.rounded_rect(
                    Rect::new(ghost_bg.x + 10.0, cy - 4.0, 8.0, 8.0),
                    4.0,
                    metric_rgba(drag.kind, theme),
                )?;
                let label_x = ghost_bg.x + 24.0;
                let label_w = (ghost_bg.x + ghost_bg.w - 34.0 - label_x).max(0.0);
                let label = ellipsize(painter, &metric_label(drag.kind), 11.5, 600, label_w);
                painter.text(
                    &label,
                    Rect::new(label_x, ghost_bg.y, label_w, ORDER_ROW_BG_H),
                    TextStyle::new(11.5, 600, theme.text, Align::Left),
                )?;
                // Asa de arrastre (tres barras) a la derecha.
                for offset in [-4.0_f32, 0.0, 4.0] {
                    painter.rounded_rect(
                        Rect::new(ghost_bg.x + ghost_bg.w - 24.0, cy + offset - 1.0, 12.0, 2.0),
                        1.0,
                        theme.accent,
                    )?;
                }
            }
        }

        // Lista de métricas disponibles para añadir al final del orden (todo el catálogo).
        let available = overlay_addable_metrics(self.monitor.settings());
        let avail_rows = available.len().div_ceil(ORDER_AVAIL_COLS);
        let avail_content = order_content_h(avail_rows, ORDER_AVAIL_CHIP_H, ORDER_AVAIL_GAP);
        let avail_max = (avail_content - list_h).max(0.0);
        self.order_avail_view_h = list_h;
        self.order_avail_scroll = if self.order_avail_scroll.is_finite() {
            self.order_avail_scroll.clamp(0.0, avail_max)
        } else {
            0.0
        };
        let right_list = Rect::new(layout.right_x, list_y, layout.right_w, list_h);
        if available.is_empty() {
            let empty = tr(
                "performance.overlay.available_empty",
                "Todas las métricas están en la superposición",
            );
            let text = ellipsize(painter, &empty, 11.0, 500, (right_list.w - 8.0).max(0.0));
            painter.text(
                &text,
                Rect::new(
                    right_list.x + 4.0,
                    list_y,
                    (right_list.w - 8.0).max(0.0),
                    ORDER_ROW_H,
                ),
                TextStyle::new(11.0, 500, theme.muted, Align::Left),
            )?;
        } else {
            let chip_w = ((right_list.w - ORDER_AVAIL_GAP) / ORDER_AVAIL_COLS as f32).max(0.0);
            painter.push_clip(right_list);
            for (slot, kind) in available.iter().enumerate() {
                let row = slot / ORDER_AVAIL_COLS;
                let col = slot % ORDER_AVAIL_COLS;
                let chip_y = list_y - self.order_avail_scroll
                    + row as f32 * (ORDER_AVAIL_CHIP_H + ORDER_AVAIL_GAP);
                if chip_y + ORDER_AVAIL_CHIP_H <= list_y || chip_y >= list_y + list_h {
                    continue;
                }
                let chip = Rect::new(
                    right_list.x + col as f32 * (chip_w + ORDER_AVAIL_GAP),
                    chip_y,
                    chip_w,
                    ORDER_AVAIL_CHIP_H,
                );
                let chip_index = METRIC_ORDER
                    .iter()
                    .position(|item| item == kind)
                    .unwrap_or(0) as u64;
                let hovered = self.order_hover == Some(OrderHover::Add(chip_index as usize));
                let chip_fill = if hovered {
                    theme.glass_hover
                } else {
                    theme.glass
                };
                let chip_border = if hovered {
                    theme.accent.with_alpha(150)
                } else {
                    theme.border
                };
                let has_data = sample_has_data(&self.samples, *kind);
                let plus_color = if has_data {
                    theme.accent
                } else {
                    theme.accent.with_alpha(150)
                };
                painter.rounded_rect(chip, 8.0, chip_fill)?;
                painter.round_rect_stroke(chip, 8.0, 1.0, chip_border)?;
                painter.text(
                    "+",
                    Rect::new(chip.x + 6.0, chip.y, 12.0, chip.h),
                    TextStyle::new(13.0, 600, plus_color, Align::Center),
                )?;
                let label_x = chip.x + 20.0;
                let label_w = (chip.x + chip.w - 6.0 - label_x).max(0.0);
                let label = ellipsize(painter, &metric_label(*kind), 10.5, 500, label_w);
                // Sin dato el nombre se atenúa, pero el chip se puede pulsar igual.
                let label_color = if has_data {
                    theme.text
                } else {
                    theme.muted.with_alpha(180)
                };
                painter.text(
                    &label,
                    Rect::new(label_x, chip.y, label_w, chip.h),
                    TextStyle::new(10.5, 500, label_color, Align::Left),
                )?;
                if let Some(hit_rect) = Self::intersect_rect(chip, right_list) {
                    self.hits
                        .add_painted(painter, OVERLAY_ADD, hit_rect, chip_index);
                }
            }
            painter.pop_clip();
            self.draw_order_scrollbar(
                painter,
                theme,
                right_list,
                avail_content,
                self.order_avail_scroll,
            )?;
        }
        Ok(())
    }

    /// Botón de la vista de orden (×). Deshabilitado se pinta atenuado; con hover se
    /// resalta con el acento. Quien llama decide si registra su región.
    #[allow(clippy::too_many_arguments)]
    fn draw_order_button(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        glyph: &str,
        enabled: bool,
        hovered: bool,
        embedded: bool,
    ) -> Result<()> {
        let (fill, color) = if enabled && hovered {
            (theme.accent_soft, theme.text)
        } else if enabled {
            (
                if embedded {
                    theme.glass_strong
                } else {
                    theme.track
                },
                theme.text,
            )
        } else {
            (theme.glass, theme.muted_faint.with_alpha(110))
        };
        painter.rounded_rect(rect, 7.0, fill)?;
        if enabled {
            let border = if hovered {
                theme.accent.with_alpha(150)
            } else {
                theme.border
            };
            painter.round_rect_stroke(rect, 7.0, 1.0, border)?;
        }
        painter.text(glyph, rect, TextStyle::new(13.0, 600, color, Align::Center))
    }

    /// Barra de scroll fina de una lista de la vista de orden.
    fn draw_order_scrollbar(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        list: Rect,
        content_h: f32,
        scroll: f32,
    ) -> Result<()> {
        if content_h <= list.h || list.h <= 0.0 {
            return Ok(());
        }
        let max_scroll = content_h - list.h;
        let thumb = (list.h * list.h / content_h).clamp(20.0_f32.min(list.h), list.h);
        let y = list.y + (list.h - thumb) * (scroll / max_scroll).clamp(0.0, 1.0);
        painter.rounded_rect(
            Rect::new(
                list.x + list.w - ORDER_SCROLLBAR_W,
                y,
                ORDER_SCROLLBAR_W,
                thumb,
            ),
            ORDER_SCROLLBAR_W / 2.0,
            theme.muted.with_alpha(110),
        )
    }

    /// Fila de estado de la captura de FPS al pie del panel (solo al iniciar, capturar o
    /// fallar; en reposo no se muestra). Punto de color y texto: "Activando FPS…",
    /// "Capturando FPS · fuente" con `theme.load`, o el mensaje de fallo en `theme.danger`.
    /// Sin botón: la captura la decide la superposición (activa y con FPS entre sus métricas).
    fn draw_fps_row(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        margin: f32,
        inner_w: f32,
        y: f32,
        embedded: bool,
    ) -> Result<()> {
        let row = Rect::new(margin, y, inner_w, FPS_ROW_H);
        if row.w <= 0.0 || row.h <= 0.0 {
            return Ok(());
        }
        let font = if embedded { 11.0 } else { 12.0 };
        let text_x = row.x + 14.0;
        let status_w = (row.w - 18.0).max(0.0);
        if status_w <= 8.0 {
            return Ok(());
        }
        let cy = row.y + row.h / 2.0;
        let dot_color = match &self.fps_ui {
            FpsUiState::Starting => theme.load.with_alpha(220),
            FpsUiState::Active { .. } => theme.load,
            FpsUiState::Failed(_) => theme.danger,
            FpsUiState::Inactive | FpsUiState::Stopping => return Ok(()),
        };
        painter.rounded_rect(
            Rect::new(
                row.x + 4.5 - FPS_DOT_R,
                cy - FPS_DOT_R,
                FPS_DOT_R * 2.0,
                FPS_DOT_R * 2.0,
            ),
            FPS_DOT_R,
            dot_color,
        )?;
        match &self.fps_ui {
            FpsUiState::Starting => {
                let label = tr("performance.fps.starting", "Activando FPS…");
                let short = ellipsize(painter, &label, font, 500, status_w);
                painter.text(
                    &short,
                    Rect::new(text_x, row.y, status_w, row.h),
                    TextStyle::new(font, 500, theme.muted, Align::Left),
                )?;
            }
            FpsUiState::Active { source } => {
                let label = tr("performance.fps.active", "Capturando FPS");
                let short = ellipsize(painter, &label, font, 600, status_w);
                let used = painter.measure_text(&short, font, 600);
                painter.text(
                    &short,
                    Rect::new(text_x, row.y, (used + 2.0).min(status_w), row.h),
                    TextStyle::new(font, 600, theme.text, Align::Left),
                )?;
                if let Some(source) = source {
                    let avail = (status_w - used).max(0.0);
                    if avail > 14.0 {
                        let suffix =
                            ellipsize(painter, &format!(" · {}", source.label()), font, 500, avail);
                        painter.text(
                            &suffix,
                            Rect::new(text_x + used, row.y, avail, row.h),
                            TextStyle::new(font, 500, theme.muted, Align::Left),
                        )?;
                    }
                }
            }
            FpsUiState::Failed(error) => {
                let message = fps_failure_text(error);
                let short = ellipsize(painter, &message, font, 500, status_w);
                painter.text(
                    &short,
                    Rect::new(text_x, row.y, status_w, row.h),
                    TextStyle::new(font, 500, theme.danger, Align::Left),
                )?;
            }
            FpsUiState::Inactive | FpsUiState::Stopping => {}
        }
        Ok(())
    }

    /// Popover de configuración del HUD: tarjeta flotante anclada bajo el botón HUD y alineada
    /// a la derecha. Filas compactas: Superposición (interruptor), Ancla (4 chips), Transparencia
    /// (5 chips), Etiquetas blancas (interruptor) y botón "Métricas de la superposición" con el
    /// recuento "N de {total}". Si la superposición está desactivada, los controles se ven atenuados
    /// pero siguen siendo clicables. Todas las regiones se registran al final para tener prioridad.
    fn draw_hud_popover(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        margin: f32,
        inner_w: f32,
        bar_bottom: f32,
        embedded: bool,
    ) -> Result<()> {
        let width = inner_w.min(if embedded { 420.0 } else { 440.0 });
        let pad = 12.0;
        let row_gap = 6.0;
        let toggle_h = 26.0;
        let chips_h = 24.0;
        let labels_h = 24.0;
        let metrics_h = 28.0;
        let height = pad
            + toggle_h
            + row_gap
            + chips_h
            + row_gap
            + chips_h
            + row_gap
            + labels_h
            + row_gap
            + metrics_h
            + pad;
        let rect = Rect::new(margin + inner_w - width, bar_bottom + 6.0, width, height);
        let radius = 14.0;
        // Sombra sutil, fondo y borde.
        painter.rounded_rect(
            Rect::new(rect.x + 1.0, rect.y + 3.0, (rect.w - 2.0).max(0.0), rect.h),
            radius,
            Rgba(0, 0, 0, 60),
        )?;
        painter.rounded_rect(rect, radius, theme.card)?;
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
        self.hits.add(HUD_POPOVER, rect, 0);

        let overlay_on = self.monitor.settings().overlay;
        let dim = !overlay_on;
        let text_color = if dim { theme.muted } else { theme.text };
        let label_font = if embedded { 11.0 } else { 11.5 };
        let chip_font = if embedded { 10.0 } else { 10.5 };
        let inner_x = rect.x + pad;
        let inner_rect_w = (rect.w - pad * 2.0).max(0.0);
        let switch_w = if embedded { 36.0 } else { 40.0 };
        let switch_h = if embedded { 20.0 } else { 22.0 };
        let mut ry = rect.y + pad;

        // Fila 1: Superposición (toda la fila es el interruptor OVERLAY_TOGGLE).
        let toggle_row = Rect::new(inner_x, ry, inner_rect_w, toggle_h);
        painter.text(
            &tr("performance.overlay", "Superposición"),
            Rect::new(
                toggle_row.x,
                toggle_row.y,
                (toggle_row.w - switch_w - 10.0).max(0.0),
                toggle_row.h,
            ),
            TextStyle::new(
                label_font,
                600,
                if overlay_on { theme.text } else { theme.muted },
                Align::Left,
            ),
        )?;
        widgets::switch(
            painter,
            theme,
            OVERLAY_TOGGLE,
            Rect::new(
                toggle_row.x + toggle_row.w - switch_w,
                toggle_row.y + (toggle_row.h - switch_h) / 2.0,
                switch_w,
                switch_h,
            ),
            overlay_on,
        )?;
        self.hits
            .add_painted(painter, OVERLAY_TOGGLE, toggle_row, 0);
        ry += toggle_h + row_gap;

        // Fila 2: Ancla (rótulo + 4 chips). La columna del rótulo es más estrecha que en la
        // fila de transparencia para que "Abajo izquierda" quepa sin recortes.
        let chips_x = inner_x + POPOVER_ANCHOR_LABEL_W;
        let chips_total = (inner_x + inner_rect_w - chips_x).max(0.0);
        painter.text(
            &tr("performance.overlay.anchor_label", "Ancla"),
            Rect::new(inner_x, ry, POPOVER_ANCHOR_LABEL_W, chips_h),
            TextStyle::new(label_font, 600, theme.muted, Align::Left),
        )?;
        let anchor_chip_w = ((chips_total - POPOVER_CHIP_GAP * 3.0) / 4.0).max(0.0);
        if anchor_chip_w >= 20.0 {
            for (index, anchor) in OVERLAY_ANCHORS.iter().enumerate() {
                let chip = Rect::new(
                    chips_x + index as f32 * (anchor_chip_w + POPOVER_CHIP_GAP),
                    ry,
                    anchor_chip_w,
                    chips_h,
                );
                let active = self.monitor.settings().overlay_anchor == *anchor;
                self.draw_popover_chip(
                    painter,
                    theme,
                    chip,
                    &anchor_label(*anchor),
                    active,
                    chip_font,
                    embedded,
                )?;
                self.hits
                    .add_painted(painter, OVERLAY_ANCHOR, chip, index as u64);
            }
        }
        ry += chips_h + row_gap;

        // Fila 3: Transparencia (rótulo + 5 chips 0/12/30/50/100 %).
        let chips_x = inner_x + POPOVER_TRANSPARENCY_LABEL_W;
        let chips_total = (inner_x + inner_rect_w - chips_x).max(0.0);
        painter.text(
            &tr("performance.overlay.transparency", "Transparencia"),
            Rect::new(inner_x, ry, POPOVER_TRANSPARENCY_LABEL_W, chips_h),
            TextStyle::new(label_font, 600, theme.muted, Align::Left),
        )?;
        let transparency_chip_w = ((chips_total - POPOVER_CHIP_GAP * 4.0) / 5.0).max(0.0);
        if transparency_chip_w >= 20.0 {
            let current = self.monitor.settings().overlay_opacity;
            for (index, transparency) in OVERLAY_TRANSPARENCIES.iter().enumerate() {
                let chip = Rect::new(
                    chips_x + index as f32 * (transparency_chip_w + POPOVER_CHIP_GAP),
                    ry,
                    transparency_chip_w,
                    chips_h,
                );
                let active = current == opacity_for_transparency(*transparency);
                self.draw_popover_chip(
                    painter,
                    theme,
                    chip,
                    &format!("{transparency} %"),
                    active,
                    chip_font,
                    embedded,
                )?;
                self.hits
                    .add_painted(painter, OVERLAY_TRANSPARENCY, chip, index as u64);
            }
        }
        ry += chips_h + row_gap;

        // Fila 4: Etiquetas blancas (interruptor).
        let labels_on = self.monitor.settings().overlay_labels_white;
        let labels_row = Rect::new(inner_x, ry, inner_rect_w, labels_h);
        painter.text(
            &tr("performance.overlay.labels_white", "Etiquetas blancas"),
            Rect::new(
                labels_row.x,
                labels_row.y,
                (labels_row.w - switch_w - 10.0).max(0.0),
                labels_row.h,
            ),
            TextStyle::new(
                label_font,
                600,
                if labels_on { text_color } else { theme.muted },
                Align::Left,
            ),
        )?;
        widgets::switch(
            painter,
            theme,
            OVERLAY_LABELS_WHITE,
            Rect::new(
                labels_row.x + labels_row.w - switch_w,
                labels_row.y + (labels_row.h - switch_h) / 2.0,
                switch_w,
                switch_h,
            ),
            labels_on,
        )?;
        self.hits
            .add_painted(painter, OVERLAY_LABELS_WHITE, labels_row, 0);
        ry += labels_h + row_gap;

        // Fila 5: botón "Métricas de la superposición" con el recuento "N de {total}".
        let metrics_row = Rect::new(inner_x, ry, inner_rect_w, metrics_h);
        let (fill, color) = if self.show_overlay_metrics {
            (theme.accent, theme.on_accent)
        } else if embedded {
            (theme.glass_strong, text_color)
        } else {
            (theme.track, text_color)
        };
        painter.rounded_rect(metrics_row, metrics_h / 2.0, fill)?;
        if !self.show_overlay_metrics {
            painter.round_rect_stroke(metrics_row, metrics_h / 2.0, 1.0, theme.border)?;
        }
        let count_text = tr("performance.overlay.metrics_count", "{count} de {total}")
            .replace(
                "{count}",
                &self.monitor.settings().overlay_visible.len().to_string(),
            )
            .replace("{total}", &METRIC_ORDER.len().to_string());
        let count_font = if embedded { 10.0 } else { 10.5 };
        let count_w = painter.measure_text(&count_text, count_font, 600);
        let metrics_text = tr(
            "performance.overlay.metrics",
            "Métricas de la superposición",
        );
        let label_w = (metrics_row.w - 24.0 - count_w - 8.0).max(0.0);
        let label = ellipsize(painter, &metrics_text, label_font, 600, label_w);
        painter.text(
            &label,
            Rect::new(metrics_row.x + 14.0, metrics_row.y, label_w, metrics_row.h),
            TextStyle::new(label_font, 600, color, Align::Left),
        )?;
        painter.text(
            &count_text,
            Rect::new(
                metrics_row.x + metrics_row.w - 14.0 - count_w - 2.0,
                metrics_row.y,
                count_w + 2.0,
                metrics_row.h,
            ),
            TextStyle::new(
                count_font,
                600,
                if self.show_overlay_metrics {
                    color
                } else {
                    theme.muted
                },
                Align::Right,
            ),
        )?;
        self.hits
            .add_painted(painter, OVERLAY_METRICS_BUTTON, metrics_row, 0);
        Ok(())
    }

    /// Chip de un popover (ancla o transparencia): activo con acento, inactivo con borde fino.
    #[allow(clippy::too_many_arguments)]
    fn draw_popover_chip(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        text: &str,
        active: bool,
        font: f32,
        embedded: bool,
    ) -> Result<()> {
        let (fill, color) = if active {
            (theme.accent, theme.on_accent)
        } else if embedded {
            (theme.glass_strong, theme.muted)
        } else {
            (theme.track, theme.muted)
        };
        painter.rounded_rect(rect, rect.h / 2.0, fill)?;
        if !active {
            painter.round_rect_stroke(rect, rect.h / 2.0, 1.0, theme.border)?;
        }
        let label = ellipsize(painter, text, font, 600, (rect.w - 6.0).max(0.0));
        painter.text(
            &label,
            rect,
            TextStyle::new(font, 600, color, Align::Center),
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

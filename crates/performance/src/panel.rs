//! Panel de Rendimiento: barra superior mínima (Extendido/Compacto, HUD, Métricas), popover
//! de configuración del HUD, rejilla de tarjetas agrupada por familias con umbrales de aviso,
//! selectores de métricas y ajustes de la superposición tipo Afterburner.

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
/// Botón que despliega el selector de métricas de la superposición.
pub const OVERLAY_METRICS_BUTTON: &str = "performance.overlay.metrics";
/// Interruptor de una métrica en la superposición; `extra` es el índice en [`METRIC_ORDER`].
pub const OVERLAY_METRIC: &str = "performance.overlay.metric";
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

/// Métricas con dato finito en la última muestra, en orden canónico. Los selectores de
/// métricas solo muestran estas: nada de interruptores para métricas sin sensor.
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
    show_overlay_metrics: bool,
    show_hud_popover: bool,
    notice: Option<String>,
    scroll: f32,
    grid_view_h: f32,
    grid_content_h: f32,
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
            scroll: 0.0,
            grid_view_h: 0.0,
            grid_content_h: 0.0,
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

    /// Verdadero si el selector de métricas de la superposición está desplegado.
    pub fn show_overlay_metrics(&self) -> bool {
        self.show_overlay_metrics
    }

    /// Verdadero si el popover de configuración del HUD está abierto.
    pub fn hud_popover_open(&self) -> bool {
        self.show_hud_popover
    }

    /// Métricas activas en la superposición, en orden canónico.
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

    /// Reemplaza las métricas de la superposición, persiste y vuelve a muestrear.
    pub fn set_overlay_visible(&mut self, kinds: Vec<MetricKind>) {
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_visible(kinds);
        self.apply_settings(settings);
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
    /// Con el popover del HUD abierto, un clic fuera de él solo lo cierra (no activa lo de
    /// debajo); el botón HUD sí lo alterna.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let Some(hit) = self.hits.hit(x, y) else {
            self.show_metrics = false;
            self.show_overlay_metrics = false;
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
                self.show_overlay_metrics = false;
                self.show_hud_popover = false;
                self.set_compact(false);
            }
            VIEW_COMPACT => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
                self.show_hud_popover = false;
                self.set_compact(true);
            }
            HUD_BUTTON => {
                self.show_hud_popover = !self.show_hud_popover;
                self.show_metrics = false;
                self.show_overlay_metrics = false;
            }
            METRICS_BUTTON => {
                self.show_metrics = !self.show_metrics;
                self.show_overlay_metrics = false;
                self.show_hud_popover = false;
            }
            OVERLAY_METRICS_BUTTON => {
                // Desde el popover del HUD: lo cierra y abre el selector de métricas del HUD.
                self.show_overlay_metrics = !self.show_overlay_metrics;
                self.show_hud_popover = false;
                self.show_metrics = false;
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
                self.show_overlay_metrics = false;
                self.show_hud_popover = false;
            }
        }
        None
    }

    /// Escape cierra primero el selector o el popover abierto (y consume la tecla).
    pub fn key(&mut self, vk: u32, _ctrl: bool, _shift: bool) -> bool {
        const VK_ESCAPE: u32 = 0x1B;
        if vk != VK_ESCAPE {
            return false;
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

    /// Desplaza la rejilla de tarjetas (si un selector está abierto, no hace nada).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.show_metrics || self.show_overlay_metrics {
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
    ///   lo pinta [`Self::draw_hud_popover`] después de la rejilla.
    /// - Selectores de métricas (panel o HUD) de 4 columnas × hasta 6 filas, encima de todo.
    ///
    /// Regiones: `VIEW_EXTENDED`, `VIEW_COMPACT`, `HUD_BUTTON`, `METRICS_BUTTON`,
    /// `HUD_POPOVER`, `OVERLAY_TOGGLE`, `OVERLAY_ANCHOR`, `OVERLAY_TRANSPARENCY`,
    /// `OVERLAY_LABELS_WHITE`, `OVERLAY_METRICS_BUTTON`, `METRIC_TOGGLE` y `OVERLAY_METRIC`
    /// (estas dos con extra = índice en [`METRIC_ORDER`]).
    ///
    /// Selectores de métricas: celdas de 24 DIP en embebido → 34 + 144 + 6 = 184 DIP de alto
    /// como máximo con 6 filas (4 columnas × 6 = 24 celdas; caben las 22 actuales y hasta
    /// 24), ancho máximo 600 DIP embebido / 640 DIP en ventana. Solo listan métricas con dato. El shell entrega el área en 628×324 y, tras las sub-pestañas
    /// (30 DIP), el panel recibe 628×294; el selector empieza en y≈42 y termina en y≈226 como
    /// mucho (6 filas), así que cabe sin scroll. Si aun así no cupiera abajo, se empuja hacia
    /// arriba.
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

        let available = metrics_with_data(&self.samples);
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
        let show_footer = count > 0 && !hidden.is_empty();
        let bottom_margin = if embedded { 6.0 } else { 22.0 };
        let footer_h = if show_footer { 18.0 } else { 0.0 };
        let grid_rect = Rect::new(
            margin,
            grid_top,
            inner_w,
            (height - grid_top - bottom_margin - footer_h).max(0.0),
        );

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

        // Pie con las métricas visibles que este equipo no sabe medir.
        if show_footer {
            let names: Vec<String> = hidden.iter().copied().map(metric_label).collect();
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

        // Popover de configuración del HUD (encima de la rejilla; los selectores van después).
        if self.show_hud_popover {
            self.draw_hud_popover(painter, theme, margin, inner_w, bar_y + bar_h, embedded)?;
        }

        // Selector flotante de métricas (visibles del panel o de la superposición), encima
        // de la rejilla y del popover. Solo lista las métricas con dato de la última muestra.
        if self.show_metrics || self.show_overlay_metrics {
            let metrics_mode = self.show_metrics;
            let title = if metrics_mode {
                tr("performance.metrics_title", "Métricas visibles")
            } else {
                tr(
                    "performance.overlay.metrics",
                    "Métricas de la superposición",
                )
            };
            // 4 columnas × hasta 6 filas (24 celdas: 22 actuales y hasta 24 previstas; celda
            // de 24 DIP en embebido -> máximo 34 + 144 + 6 = 184 DIP de alto). La geometría
            // se acota al alto visible.
            let preferred_y = bar_y + bar_h + 6.0;
            let layout =
                metric_popup_layout(available.len(), embedded, inner_w, preferred_y, height);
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
            if available.is_empty() {
                let message = tr(
                    "performance.no_data",
                    "Sin datos disponibles en este equipo",
                );
                let text = ellipsize(painter, &message, 11.5, 400, (rect.w - 32.0).max(0.0));
                painter.text(
                    &text,
                    Rect::new(rect.x + 16.0, rect.y + header_h, rect.w - 32.0, cell_h),
                    TextStyle::new(11.5, 400, theme.muted, Align::Left),
                )?;
            } else {
                let region = if metrics_mode {
                    METRIC_TOGGLE
                } else {
                    OVERLAY_METRIC
                };
                let cell_w = (rect.w - 20.0) / cols as f32;
                for (slot, kind) in available.iter().enumerate() {
                    let row = slot / cols;
                    let col = slot % cols;
                    let cell = Rect::new(
                        rect.x + 10.0 + col as f32 * cell_w,
                        rect.y + header_h + row as f32 * cell_h,
                        cell_w,
                        cell_h,
                    );
                    let on = if metrics_mode {
                        self.monitor.settings().is_visible(*kind)
                    } else {
                        self.monitor.settings().is_overlay_visible(*kind)
                    };
                    let sw_cell_w = if embedded { 34.0 } else { 40.0 };
                    let label_w = (cell.w - sw_cell_w - 16.0).max(0.0);
                    let label_font = if embedded { 11.0 } else { 12.5 };
                    let label = ellipsize(painter, &metric_label(*kind), label_font, 500, label_w);
                    let label_color = if on { theme.text } else { theme.muted };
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
                    widgets::switch(painter, theme, region, switch_rect, on)?;
                    let index = METRIC_ORDER
                        .iter()
                        .position(|item| item == kind)
                        .unwrap_or(0) as u64;
                    self.hits.add_painted(painter, region, cell, index);
                }
            }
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
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use dux_contracts::metrics::MetricsProvider;

    use crate::{HISTORY_LEN, MAX_REFRESH_MS};
    use dux_core::config::MIN_REFRESH_MS;

    struct FakeProvider {
        calls: Arc<AtomicUsize>,
        samples: Vec<MetricSample>,
    }

    impl MetricsProvider for FakeProvider {
        fn sample(&self) -> Vec<MetricSample> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.samples.clone()
        }
    }

    fn temp_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-performance-panel-{name}-{nanos}"));
        dir.join("performance.json")
    }

    fn fake_monitor(refresh_ms: u32) -> (Arc<AtomicUsize>, Monitor) {
        let calls = Arc::new(AtomicUsize::new(0));
        let samples = vec![
            MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%"),
            MetricSample::new(MetricKind::GpuUsage, Some(40.0), "%"),
            MetricSample::new(MetricKind::CpuTemperature, None, "°C"),
        ];
        let mut settings = PerformanceSettings::default();
        settings.set_refresh_ms(refresh_ms);
        let monitor = Monitor::new(
            Box::new(FakeProvider {
                calls: Arc::clone(&calls),
                samples,
            }),
            settings,
        );
        (calls, monitor)
    }

    #[test]
    fn muestra_inicial_y_ajustes_persisten() {
        let path = temp_file("ajustes");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (calls, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "muestra inicial");
        assert_eq!(panel.samples().len(), METRIC_ORDER.len());
        assert_eq!(panel.samples()[0].kind, MetricKind::CpuUsage);
        assert_eq!(panel.samples()[0].value, Some(42.0));
        assert_eq!(
            panel.samples()[0].unit,
            "%",
            "el panel no rellena ni cambia unidades"
        );
        assert!(!panel.show_metrics());
        assert!(!panel.hud_popover_open());
        assert!(!panel.overlay_enabled());
        assert_eq!(panel.overlay_anchor(), OverlayAnchor::TopCenter);
        assert_eq!(panel.overlay_transparency(), 12);
        assert_eq!(panel.overlay_opacity(), 88);
        assert!(!panel.is_typing());
        assert_eq!(panel.history().len(MetricKind::CpuUsage), 1);

        // Ocultar una métrica actualiza monitor, muestras y archivo.
        panel.toggle_metric(MetricKind::GpuUsage);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(!panel.settings().is_visible(MetricKind::GpuUsage));
        assert_eq!(panel.samples().len(), METRIC_ORDER.len() - 1);
        assert!(
            panel
                .samples()
                .iter()
                .all(|sample| sample.kind != MetricKind::GpuUsage)
        );
        let saved = PerformanceSettings::load(&path);
        assert_eq!(saved.visible, panel.settings().visible);
        assert!(!saved.is_visible(MetricKind::GpuUsage));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("ram_usage"));

        // Volver a mostrarla la devuelve en su posición canónica.
        panel.toggle_metric(MetricKind::GpuUsage);
        assert!(panel.settings().is_visible(MetricKind::GpuUsage));
        assert_eq!(panel.samples().len(), METRIC_ORDER.len());
        assert!(PerformanceSettings::load(&path).is_visible(MetricKind::GpuUsage));

        // Vista compacta y de vuelta.
        panel.set_compact(true);
        assert!(panel.settings().compact);
        assert!(PerformanceSettings::load(&path).compact);
        panel.set_compact(true);
        assert!(panel.settings().compact);
        panel.set_compact(false);
        assert!(!panel.settings().compact);
        assert!(!PerformanceSettings::load(&path).compact);
        assert_eq!(PerformanceSettings::load(&path).refresh_ms, MAX_REFRESH_MS);

        // Superposición y anclaje se guardan igual que el resto.
        panel.set_overlay(true);
        assert!(panel.overlay_enabled());
        assert!(PerformanceSettings::load(&path).overlay);
        panel.set_overlay(true);
        panel.set_overlay_anchor(OverlayAnchor::BottomRight);
        assert_eq!(panel.overlay_anchor(), OverlayAnchor::BottomRight);
        assert_eq!(
            PerformanceSettings::load(&path).overlay_anchor,
            OverlayAnchor::BottomRight
        );
        panel.set_overlay_anchor(OverlayAnchor::BottomRight);
        panel.set_overlay(false);
        assert!(!panel.overlay_enabled());
        assert!(!PerformanceSettings::load(&path).overlay);
        assert!(panel.notice.is_none());
    }

    #[test]
    fn clic_en_superposicion_alterna_y_guarda() {
        let path = temp_file("clic-overlay");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        panel
            .hits
            .add(OVERLAY_TOGGLE, Rect::new(10.0, 10.0, 100.0, 30.0), 0);
        assert_eq!(panel.click(20.0, 20.0), None);
        assert!(panel.overlay_enabled());
        assert!(PerformanceSettings::load(&path).overlay);
        // Un clic fuera de las regiones cierra el selector y no cambia la superposición.
        assert_eq!(panel.click(500.0, 500.0), None);
        assert!(panel.overlay_enabled());
        panel
            .hits
            .add(OVERLAY_TOGGLE, Rect::new(10.0, 10.0, 100.0, 30.0), 0);
        panel.click(20.0, 20.0);
        assert!(!panel.overlay_enabled());
        assert!(!PerformanceSettings::load(&path).overlay);
    }

    #[test]
    fn anclajes_de_la_superposicion_en_orden() {
        assert_eq!(
            OVERLAY_ANCHORS,
            [
                OverlayAnchor::TopCenter,
                OverlayAnchor::TopRight,
                OverlayAnchor::BottomRight,
                OverlayAnchor::BottomLeft,
            ]
        );
        let path = temp_file("anclajes");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        for (index, anchor) in OVERLAY_ANCHORS.iter().enumerate() {
            panel.hits.add(
                OVERLAY_ANCHOR,
                Rect::new(10.0, 10.0, 100.0, 26.0),
                index as u64,
            );
            assert_eq!(panel.click(20.0, 20.0), None);
            assert_eq!(panel.overlay_anchor(), *anchor, "indice {index}");
            assert_eq!(PerformanceSettings::load(&path).overlay_anchor, *anchor);
        }
        // Indice fuera de rango: no toca el anclaje actual.
        panel
            .hits
            .add(OVERLAY_ANCHOR, Rect::new(10.0, 10.0, 100.0, 26.0), 9);
        panel.click(20.0, 20.0);
        assert_eq!(panel.overlay_anchor(), OverlayAnchor::BottomLeft);
    }

    #[test]
    fn metricas_de_superposicion_por_clic_y_persistencia() {
        let path = temp_file("overlay-metricas");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());

        // El botón de métricas del HUD (ahora en el popover) abre el selector aunque la
        // superposición esté apagada; un segundo clic lo cierra.
        panel.hits.add(
            OVERLAY_METRICS_BUTTON,
            Rect::new(10.0, 10.0, 120.0, 26.0),
            0,
        );
        panel.click(20.0, 20.0);
        assert!(panel.show_overlay_metrics());
        panel.hits.add(
            OVERLAY_METRICS_BUTTON,
            Rect::new(10.0, 10.0, 120.0, 26.0),
            0,
        );
        panel.click(20.0, 20.0);
        assert!(!panel.show_overlay_metrics());

        // Botón Métricas abre el selector del panel; el del HUD lo cierra y abre el suyo.
        panel.set_overlay(true);
        panel
            .hits
            .add(METRICS_BUTTON, Rect::new(10.0, 10.0, 100.0, 32.0), 0);
        panel.click(20.0, 20.0);
        assert!(panel.show_metrics());
        panel.hits.add(
            OVERLAY_METRICS_BUTTON,
            Rect::new(10.0, 10.0, 120.0, 26.0),
            0,
        );
        panel.click(20.0, 20.0);
        assert!(panel.show_overlay_metrics());
        assert!(!panel.show_metrics());
        assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());

        // El aspa de una métrica usa el índice de METRIC_ORDER y persiste.
        let ram_index = METRIC_ORDER
            .iter()
            .position(|kind| *kind == MetricKind::RamUsage)
            .unwrap() as u64;
        panel.hits.add(
            OVERLAY_METRIC,
            Rect::new(10.0, 40.0, 200.0, 26.0),
            ram_index,
        );
        panel.click(20.0, 50.0);
        assert!(!panel.overlay_visible().contains(&MetricKind::RamUsage));
        assert!(!panel.settings().is_overlay_visible(MetricKind::RamUsage));
        assert!(!PerformanceSettings::load(&path).is_overlay_visible(MetricKind::RamUsage));
        assert!(
            panel.show_overlay_metrics(),
            "el selector sigue abierto tras alternar"
        );

        // Un clic fuera cierra los selectores sin tocar los ajustes.
        assert_eq!(panel.click(500.0, 500.0), None);
        assert!(!panel.show_overlay_metrics());

        // Volver a activarla la reinserta en orden canónico.
        panel.toggle_overlay_metric(MetricKind::RamUsage);
        assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());
        assert!(PerformanceSettings::load(&path).is_overlay_visible(MetricKind::RamUsage));

        // El extra de OVERLAY_METRIC es el índice en METRIC_ORDER: se prueba con métricas que
        // no vienen activas por defecto y con una del conjunto por defecto.
        for kind in [
            MetricKind::GpuFan,
            MetricKind::GpuClock,
            MetricKind::DiskRead,
            MetricKind::DiskWrite,
            MetricKind::CpuFrequency,
            MetricKind::SwapUsage,
            MetricKind::DiskUsage,
            MetricKind::NetDown,
            MetricKind::NetUp,
            MetricKind::Ping,
            MetricKind::ProcessCount,
            MetricKind::Battery,
            MetricKind::Uptime,
        ] {
            let index = METRIC_ORDER.iter().position(|item| *item == kind).unwrap();
            assert_eq!(METRIC_ORDER[index], kind);
            let before = panel.settings().is_overlay_visible(kind);
            panel.hits.add(
                OVERLAY_METRIC,
                Rect::new(10.0, 40.0, 200.0, 26.0),
                index as u64,
            );
            panel.click(20.0, 50.0);
            assert_eq!(
                panel.settings().is_overlay_visible(kind),
                !before,
                "{kind:?}"
            );
            assert_eq!(
                PerformanceSettings::load(&path).is_overlay_visible(kind),
                !before
            );
            panel.hits.add(
                OVERLAY_METRIC,
                Rect::new(10.0, 40.0, 200.0, 26.0),
                index as u64,
            );
            panel.click(20.0, 50.0);
            assert_eq!(
                panel.settings().is_overlay_visible(kind),
                before,
                "{kind:?}"
            );
            assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());
        }

        // Apagar la superposición cierra su selector.
        panel.hits.add(
            OVERLAY_METRICS_BUTTON,
            Rect::new(10.0, 10.0, 120.0, 26.0),
            0,
        );
        panel.click(20.0, 20.0);
        assert!(panel.show_overlay_metrics());
        panel.set_overlay(false);
        assert!(!panel.show_overlay_metrics());
    }

    #[test]
    fn controles_de_apariencia_de_la_superposicion_por_clic() {
        assert_eq!(OVERLAY_TRANSPARENCIES, [0, 12, 30, 50, 100]);
        let path = temp_file("apariencia-overlay");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        assert_eq!(panel.overlay_opacity(), 88);
        assert_eq!(panel.overlay_transparency(), 12);
        assert!(!panel.overlay_labels_white());

        // Interruptor de etiquetas blancas (dentro del popover del HUD).
        panel
            .hits
            .add(OVERLAY_LABELS_WHITE, Rect::new(10.0, 10.0, 140.0, 24.0), 0);
        assert_eq!(panel.click(20.0, 20.0), None);
        assert!(panel.overlay_labels_white());
        assert!(PerformanceSettings::load(&path).overlay_labels_white);
        panel
            .hits
            .add(OVERLAY_LABELS_WHITE, Rect::new(10.0, 10.0, 140.0, 24.0), 0);
        panel.click(20.0, 20.0);
        assert!(!panel.overlay_labels_white());
        assert!(!PerformanceSettings::load(&path).overlay_labels_white);

        // Chips de transparencia: 0→opacidad 100, 12→88, 30→70, 50→50, 100→0; se guarda
        // `overlay_opacity` en el JSON.
        for (index, transparency) in OVERLAY_TRANSPARENCIES.iter().enumerate() {
            let expected_opacity = 100 - *transparency;
            panel.hits.add(
                OVERLAY_TRANSPARENCY,
                Rect::new(10.0, 80.0, 50.0, 24.0),
                index as u64,
            );
            panel.click(20.0, 90.0);
            assert_eq!(
                panel.overlay_transparency(),
                *transparency,
                "indice {index}"
            );
            assert_eq!(panel.overlay_opacity(), expected_opacity, "indice {index}");
            let saved = PerformanceSettings::load(&path);
            assert_eq!(saved.overlay_opacity, expected_opacity);
            assert_eq!(saved.overlay_transparency(), *transparency);
        }

        // Indice fuera de rango: conserva la transparencia actual (100 % = opacidad 0).
        panel
            .hits
            .add(OVERLAY_TRANSPARENCY, Rect::new(10.0, 80.0, 50.0, 24.0), 9);
        panel.click(20.0, 90.0);
        assert_eq!(panel.overlay_transparency(), 100);
        assert_eq!(panel.overlay_opacity(), 0);
        assert!(panel.notice.is_none());

        // Setters directos: opacidad interna 0..=100 y transparencia 0..=100.
        panel.set_overlay_opacity(10);
        assert_eq!(panel.overlay_opacity(), 10);
        assert_eq!(panel.overlay_transparency(), 90);
        assert_eq!(PerformanceSettings::load(&path).overlay_opacity, 10);
        panel.set_overlay_opacity(10);
        assert_eq!(panel.overlay_opacity(), 10);
        panel.set_overlay_transparency(200);
        assert_eq!(panel.overlay_transparency(), 100);
        assert_eq!(panel.overlay_opacity(), 0);
        assert_eq!(PerformanceSettings::load(&path).overlay_opacity, 0);
        panel.set_overlay_transparency(30);
        assert_eq!(panel.overlay_transparency(), 30);
        assert_eq!(panel.overlay_opacity(), 70);
        panel.toggle_overlay_labels_white();
        assert!(panel.overlay_labels_white());
        let saved = PerformanceSettings::load(&path);
        assert_eq!(saved.overlay_opacity, 70);
        assert!(saved.overlay_labels_white);
    }

    #[test]
    fn metricas_con_dato_para_los_selectores() {
        let samples = vec![
            MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%"),
            MetricSample::new(MetricKind::CpuTemperature, None, "°C"),
            MetricSample::new(MetricKind::CpuFrequency, Some(3400.0), "MHz"),
            MetricSample::new(MetricKind::GpuUsage, Some(10.0), "%"),
            MetricSample::new(MetricKind::GpuPower, Some(f32::NAN), "W"),
            MetricSample::new(MetricKind::RamUsage, Some(50.0), "%"),
            MetricSample::new(MetricKind::VramUsage, Some(f32::INFINITY), "%"),
            MetricSample::new(MetricKind::SwapUsage, Some(52.0), "%"),
            MetricSample::new(MetricKind::DiskUsage, Some(90.0), "%"),
            MetricSample::new(MetricKind::NetDown, Some(0.5), "MB/s"),
            MetricSample::new(MetricKind::NetUp, Some(0.0), "MB/s"),
            MetricSample::new(MetricKind::Ping, Some(12.0), "ms"),
            MetricSample::new(MetricKind::ProcessCount, Some(312.0), ""),
            MetricSample::new(MetricKind::GpuFan, Some(45.0), "%"),
            MetricSample::new(MetricKind::GpuClock, Some(1830.0), "MHz"),
            MetricSample::new(MetricKind::DiskRead, Some(12.3), "MB/s"),
            MetricSample::new(MetricKind::DiskWrite, None, "MB/s"),
            MetricSample::new(MetricKind::Battery, Some(80.0), "%"),
            MetricSample::new(MetricKind::Uptime, Some(12_000.0), ""),
        ];
        assert_eq!(
            metrics_with_data(&samples),
            vec![
                MetricKind::CpuUsage,
                MetricKind::CpuFrequency,
                MetricKind::GpuUsage,
                MetricKind::GpuFan,
                MetricKind::GpuClock,
                MetricKind::RamUsage,
                MetricKind::SwapUsage,
                MetricKind::DiskUsage,
                MetricKind::DiskRead,
                MetricKind::NetDown,
                MetricKind::NetUp,
                MetricKind::Ping,
                MetricKind::ProcessCount,
                MetricKind::Battery,
                MetricKind::Uptime,
            ]
        );
        assert!(metrics_with_data(&[]).is_empty());
    }

    #[test]
    fn selector_de_metricas_cabe_en_el_area_embebida() {
        // Área total embebida 628×312; con las sub-pestañas de la app el panel recibe 628×294
        // (se prueba con la cota conservadora 282). La barra mide 32 DIP desde y = 4 y el
        // selector se abre en y = 42 (bar_y + 32 + 6), igual con HUD activo o no.
        let popup_y = 42.0;
        let panel_h = 294.0;
        // 4 columnas × 6 filas = 24 celdas: el catálogo actual tiene 22 métricas (21 previas
        // + Ping; FPS ya estaba) y con las 22 con dato son 6 filas; 23 y 24 también caben.
        // 20 serían 5 filas.
        let layout = metric_popup_layout(20, true, 600.0, popup_y, panel_h);
        assert_eq!(layout.cols, 4);
        assert_eq!(layout.rows, 5);
        assert_eq!(layout.header_h, 34.0);
        assert_eq!(layout.cell_h, 24.0);
        assert_eq!(layout.panel_w, 600.0);
        assert_eq!(layout.panel_h, 34.0 + 5.0 * 24.0 + 6.0);
        assert_eq!(layout.panel_y, popup_y);
        assert!(layout.panel_y + layout.panel_h <= panel_h);
        // Cota conservadora de 282: también cabe.
        let layout = metric_popup_layout(20, true, 600.0, popup_y, 282.0);
        assert_eq!(layout.panel_y, popup_y);
        assert!(layout.panel_y + layout.panel_h <= 282.0);

        // 17 métricas con dato (esta máquina) → 5 filas; 15 → 4 filas.
        let layout = metric_popup_layout(17, true, 600.0, popup_y, panel_h);
        assert_eq!(layout.rows, 5);
        assert_eq!(layout.panel_y, popup_y);
        assert!(layout.panel_y + layout.panel_h <= panel_h);
        let layout = metric_popup_layout(15, true, 600.0, popup_y, panel_h);
        assert_eq!(layout.rows, 4);
        assert!(layout.panel_y + layout.panel_h <= panel_h);

        // El catálogo completo con dato (22/22) llena 22 celdas de las 24 disponibles y cabe.
        let todas: Vec<MetricSample> = MetricKind::ALL
            .iter()
            .map(|kind| MetricSample::new(*kind, Some(1.0), ""))
            .collect();
        let con_dato = metrics_with_data(&todas);
        assert_eq!(con_dato.len(), 22);
        let layout = metric_popup_layout(con_dato.len(), true, 600.0, popup_y, panel_h);
        assert_eq!(layout.rows, 6);
        assert_eq!(layout.panel_y, popup_y);
        assert!(layout.panel_y + layout.panel_h <= 282.0);

        // El catálogo actual (22/22 con dato) y 23/24 caben en 6 filas (máximo 4×6 = 24 celdas).
        assert_eq!(METRIC_ORDER.len(), 22);
        assert_eq!(MetricKind::ALL.len(), 22);
        for count in [METRIC_ORDER.len(), 23, 24] {
            let layout = metric_popup_layout(count, true, 600.0, popup_y, panel_h);
            assert_eq!(layout.cols, 4);
            assert_eq!(layout.rows, 6, "count {count}");
            assert_eq!(layout.panel_h, 34.0 + 6.0 * 24.0 + 6.0, "count {count}");
            assert_eq!(layout.panel_y, popup_y, "count {count}");
            assert!(layout.panel_y + layout.panel_h <= panel_h, "count {count}");
            assert!(
                layout.panel_y + layout.panel_h <= 282.0,
                "count {count} tambien en la cota 282"
            );
        }
        // Incluso 7 filas (más allá de lo previsto) caben bajo la barra en 294 sin scroll.
        let layout = metric_popup_layout(25, true, 600.0, popup_y, panel_h);
        assert_eq!(layout.rows, 7);
        assert!(layout.panel_y + layout.panel_h <= panel_h);

        // Si no cabe abajo se empuja hacia arriba; nunca queda por encima del borde.
        let layout = metric_popup_layout(METRIC_ORDER.len(), true, 600.0, 200.0, 312.0);
        assert_eq!(layout.panel_y, 312.0 - layout.panel_h - 6.0);
        // En ventana: bajo cabecera y barra (82 + 32 + 6 = 120), celdas de 30 DIP, ancho 640.
        let layout = metric_popup_layout(METRIC_ORDER.len(), false, 772.0, 120.0, 560.0);
        assert_eq!(layout.cols, 4);
        assert_eq!(layout.rows, 6);
        assert_eq!(layout.header_h, 56.0);
        assert_eq!(layout.cell_h, 30.0);
        assert_eq!(layout.panel_w, 640.0);
        assert_eq!(layout.panel_y, 120.0);
        assert!(layout.panel_y + layout.panel_h <= 560.0);
        // Si la ventana es baja, el selector se pega arriba en lugar de salirse.
        let layout = metric_popup_layout(METRIC_ORDER.len(), false, 772.0, 120.0, 200.0);
        assert_eq!(layout.panel_y, 0.0);
    }

    #[test]
    fn boton_hud_abre_popover_y_clic_fuera_o_escape_lo_cierra() {
        let path = temp_file("popover-hud");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        assert!(!panel.hud_popover_open());

        // El botón HUD abre el popover (y cierra selectores si estaban abiertos).
        panel
            .hits
            .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
        panel
            .hits
            .add(METRICS_BUTTON, Rect::new(100.0, 10.0, 100.0, 32.0), 0);
        panel.click(20.0, 20.0);
        assert!(panel.hud_popover_open());
        assert!(!panel.show_metrics());
        assert!(!panel.show_overlay_metrics());

        // Un clic dentro del fondo del popover no lo cierra.
        panel
            .hits
            .add(HUD_POPOVER, Rect::new(200.0, 50.0, 300.0, 160.0), 0);
        panel.click(250.0, 100.0);
        assert!(panel.hud_popover_open());

        // Un clic fuera (sobre el botón Métricas de debajo) cierra el popover y NO activa
        // el botón de debajo.
        panel.click(120.0, 20.0);
        assert!(!panel.hud_popover_open());
        assert!(
            !panel.show_metrics(),
            "el clic fuera no debe activar lo de debajo"
        );

        // Volver a abrir con el botón HUD y alternar con otro clic en él.
        panel
            .hits
            .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
        panel.click(20.0, 20.0);
        assert!(panel.hud_popover_open());
        panel
            .hits
            .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
        panel.click(20.0, 20.0);
        assert!(!panel.hud_popover_open());

        // Escape cierra el popover (y el selector) y consume la tecla; sin nada abierto no.
        assert!(!panel.key(0x1B, false, false));
        panel
            .hits
            .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
        panel.click(20.0, 20.0);
        assert!(panel.hud_popover_open());
        assert!(panel.key(0x1B, false, false));
        assert!(!panel.hud_popover_open());
        assert!(!panel.key(0x1B, false, false));
        panel
            .hits
            .add(METRICS_BUTTON, Rect::new(100.0, 10.0, 100.0, 32.0), 0);
        panel.click(120.0, 20.0);
        assert!(panel.show_metrics());
        assert!(panel.key(0x1B, false, false));
        assert!(!panel.show_metrics());
        assert!(!panel.key(0x41, false, false), "otra tecla no se consume");
    }

    #[test]
    fn controles_del_popover_no_lo_cierran_y_mantienen_estado() {
        let path = temp_file("popover-controles");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        panel
            .hits
            .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
        panel.click(20.0, 20.0);
        assert!(panel.hud_popover_open());

        // Interruptor Superposición: cambia overlay y el popover sigue abierto.
        panel
            .hits
            .add(HUD_POPOVER, Rect::new(150.0, 40.0, 400.0, 170.0), 0);
        panel
            .hits
            .add(OVERLAY_TOGGLE, Rect::new(170.0, 52.0, 360.0, 26.0), 0);
        panel.click(200.0, 60.0);
        assert!(panel.overlay_enabled());
        assert!(panel.hud_popover_open());

        // Con el HUD apagado los controles del popover siguen siendo clicables.
        panel.click(200.0, 60.0);
        assert!(!panel.overlay_enabled());
        panel
            .hits
            .add(OVERLAY_ANCHOR, Rect::new(250.0, 86.0, 70.0, 24.0), 2);
        panel.click(260.0, 90.0);
        assert_eq!(panel.overlay_anchor(), OverlayAnchor::BottomRight);
        assert!(panel.hud_popover_open());
        panel
            .hits
            .add(OVERLAY_TRANSPARENCY, Rect::new(420.0, 116.0, 50.0, 24.0), 4);
        panel.click(430.0, 120.0);
        assert_eq!(panel.overlay_transparency(), 100);
        assert_eq!(panel.overlay_opacity(), 0);
        assert!(panel.hud_popover_open());

        // El botón de métricas del HUD cierra el popover y abre el selector del HUD.
        panel.hits.add(
            OVERLAY_METRICS_BUTTON,
            Rect::new(170.0, 170.0, 360.0, 28.0),
            0,
        );
        panel.click(200.0, 180.0);
        assert!(!panel.hud_popover_open());
        assert!(panel.show_overlay_metrics());
    }

    #[test]
    fn rejilla_agrupada_por_familias() {
        // Todas las métricas tienen familia y el orden de bloques es CPU, GPU, Memoria,
        // Sistema y Red.
        for kind in METRIC_ORDER {
            assert!(MetricGroup::ALL.contains(&metric_group(kind)), "{kind:?}");
        }
        assert_eq!(metric_group(MetricKind::CpuUsage), MetricGroup::Cpu);
        assert_eq!(metric_group(MetricKind::CpuTemperature), MetricGroup::Cpu);
        assert_eq!(metric_group(MetricKind::GpuUsage), MetricGroup::Gpu);
        assert_eq!(metric_group(MetricKind::GpuFan), MetricGroup::Gpu);
        assert_eq!(metric_group(MetricKind::GpuClock), MetricGroup::Gpu);
        assert_eq!(metric_group(MetricKind::Fps), MetricGroup::Gpu);
        assert_eq!(metric_group(MetricKind::RamUsage), MetricGroup::Memory);
        assert_eq!(metric_group(MetricKind::VramUsage), MetricGroup::Memory);
        assert_eq!(metric_group(MetricKind::SwapUsage), MetricGroup::Memory);
        assert_eq!(metric_group(MetricKind::DiskUsage), MetricGroup::System);
        assert_eq!(metric_group(MetricKind::ProcessCount), MetricGroup::System);
        assert_eq!(metric_group(MetricKind::Battery), MetricGroup::System);
        assert_eq!(metric_group(MetricKind::Uptime), MetricGroup::System);
        assert_eq!(metric_group(MetricKind::NetDown), MetricGroup::Network);
        assert_eq!(metric_group(MetricKind::NetUp), MetricGroup::Network);
        assert_eq!(metric_group(MetricKind::Ping), MetricGroup::Network);

        let counts: Vec<(MetricGroup, usize)> = MetricGroup::ALL
            .iter()
            .map(|group| {
                (
                    *group,
                    METRIC_ORDER
                        .iter()
                        .filter(|kind| metric_group(**kind) == *group)
                        .count(),
                )
            })
            .collect();
        // Todos los bloques tienen métricas y el total cubre el catálogo completo.
        assert!(counts.iter().all(|(_, count)| *count >= 2), "{counts:?}");
        assert_eq!(
            counts.iter().map(|(_, count)| *count).sum::<usize>(),
            METRIC_ORDER.len()
        );

        // Vista extendida en 2 columnas con rótulos: una tarjeta por métrica, una cabecera
        // por bloque y cada bloque arranca en su fila; sin huecos por bloques vacíos.
        let plan = plan_grouped_grid(&counts, 2, CARD_H_EXTENDED, true);
        assert_eq!(plan.headers.len(), MetricGroup::ALL.len());
        assert_eq!(plan.cards.len(), METRIC_ORDER.len());
        let mut y = 0.0_f32;
        let mut card_index = 0usize;
        for (position, (group, count)) in counts.iter().enumerate() {
            assert_eq!(plan.headers[position], (*group, y), "{group:?}");
            y += GROUP_LABEL_H;
            let rows = count.div_ceil(2);
            // Primera tarjeta del bloque: columna 0 y justo bajo su cabecera.
            assert_eq!(plan.cards[card_index], (y, 0), "{group:?}");
            for row in 0..rows {
                for col in 0..2 {
                    if row * 2 + col < *count {
                        assert_eq!(
                            plan.cards[card_index + row * 2 + col],
                            (y + row as f32 * (CARD_H_EXTENDED + CARD_GAP), col),
                            "{group:?}"
                        );
                    }
                }
            }
            card_index += *count;
            y += rows as f32 * CARD_H_EXTENDED + rows.saturating_sub(1) as f32 * CARD_GAP;
            if position + 1 < counts.len() {
                y += GROUP_GAP;
                assert_eq!(plan.headers[position + 1].1, y, "{group:?}");
            }
        }
        assert_eq!(plan.content_h, y);
        assert_eq!(card_index, METRIC_ORDER.len());
        // Orden de bloques fijo: CPU, GPU, Memoria, Sistema, Red.
        let headers: Vec<MetricGroup> = plan.headers.iter().map(|(group, _)| *group).collect();
        assert_eq!(headers, MetricGroup::ALL.to_vec());

        // Vista compacta sin rótulos: mismas tarjetas y menos alto.
        let compact = plan_grouped_grid(&counts, 3, CARD_H_COMPACT, false);
        assert!(compact.headers.is_empty());
        assert_eq!(compact.cards.len(), METRIC_ORDER.len());
        assert!(compact.content_h < plan.content_h);

        // Bloques vacíos no generan cabecera ni hueco.
        let solo_red = [(MetricGroup::Cpu, 0), (MetricGroup::Network, 2)];
        let plan = plan_grouped_grid(&solo_red, 2, CARD_H_EXTENDED, true);
        assert_eq!(plan.headers, vec![(MetricGroup::Network, 0.0)]);
        assert_eq!(plan.cards.len(), 2);
        assert_eq!(plan.content_h, GROUP_LABEL_H + CARD_H_EXTENDED);
        let vacio = [(MetricGroup::Cpu, 0), (MetricGroup::Gpu, 0)];
        let plan = plan_grouped_grid(&vacio, 2, CARD_H_EXTENDED, true);
        assert!(plan.headers.is_empty());
        assert!(plan.cards.is_empty());
        assert_eq!(plan.content_h, 0.0);

        // La red agrupada tiene bajada, subida y ping; el ping queda detrás de las tasas y
        // en 2 columnas ocupa la segunda fila del bloque sin cambiar el código del plan.
        let red: Vec<MetricKind> = METRIC_ORDER
            .iter()
            .copied()
            .filter(|kind| metric_group(*kind) == MetricGroup::Network)
            .collect();
        assert_eq!(
            red,
            vec![MetricKind::NetDown, MetricKind::NetUp, MetricKind::Ping]
        );
        let plan_red_3 = plan_grouped_grid(
            &[
                (MetricGroup::Cpu, 4),
                (MetricGroup::Gpu, 6),
                (MetricGroup::Memory, 3),
                (MetricGroup::System, 6),
                (MetricGroup::Network, 3),
            ],
            2,
            CARD_H_EXTENDED,
            true,
        );
        assert_eq!(plan_red_3.cards.len(), 22);
        assert_eq!(plan_red_3.headers.len(), 5);
        assert!(plan_red_3.content_h > plan.content_h - 1.0);
    }

    #[test]
    fn umbrales_de_aviso_por_metrica() {
        // CPU: > 90 aviso, > 97 peligro.
        assert_eq!(metric_alert(MetricKind::CpuUsage, 89.9), None);
        assert_eq!(metric_alert(MetricKind::CpuUsage, 90.0), None);
        assert_eq!(
            metric_alert(MetricKind::CpuUsage, 90.1),
            Some(MetricAlert::Warning)
        );
        assert_eq!(
            metric_alert(MetricKind::CpuUsage, 97.0),
            Some(MetricAlert::Warning)
        );
        assert_eq!(
            metric_alert(MetricKind::CpuUsage, 97.1),
            Some(MetricAlert::Danger)
        );
        // Temperaturas: > 85 aviso, > 95 peligro.
        assert_eq!(metric_alert(MetricKind::CpuTemperature, 85.0), None);
        assert_eq!(
            metric_alert(MetricKind::CpuTemperature, 85.1),
            Some(MetricAlert::Warning)
        );
        assert_eq!(
            metric_alert(MetricKind::GpuTemperature, 86.0),
            Some(MetricAlert::Warning)
        );
        assert_eq!(
            metric_alert(MetricKind::GpuTemperature, 95.1),
            Some(MetricAlert::Danger)
        );
        // RAM: > 90 aviso, > 97 peligro.
        assert_eq!(metric_alert(MetricKind::RamUsage, 90.0), None);
        assert_eq!(
            metric_alert(MetricKind::RamUsage, 91.0),
            Some(MetricAlert::Warning)
        );
        assert_eq!(
            metric_alert(MetricKind::RamUsage, 97.5),
            Some(MetricAlert::Danger)
        );
        // Disco: > 95 aviso, > 99 peligro.
        assert_eq!(metric_alert(MetricKind::DiskUsage, 95.0), None);
        assert_eq!(
            metric_alert(MetricKind::DiskUsage, 95.5),
            Some(MetricAlert::Warning)
        );
        assert_eq!(
            metric_alert(MetricKind::DiskUsage, 99.5),
            Some(MetricAlert::Danger)
        );
        // El resto de métricas nunca avisa y los valores no finitos tampoco.
        assert_eq!(metric_alert(MetricKind::GpuUsage, 100.0), None);
        assert_eq!(metric_alert(MetricKind::SwapUsage, 99.0), None);
        assert_eq!(metric_alert(MetricKind::CpuUsage, f32::NAN), None);
        assert_eq!(metric_alert(MetricKind::CpuUsage, f32::INFINITY), None);
        // La etiqueta de grupo tiene respaldo en los cinco bloques.
        for group in MetricGroup::ALL {
            assert!(!group.fallback().is_empty());
            assert!(group.label_key().starts_with("performance.group."));
            assert_eq!(group_label(group), group.fallback().to_uppercase());
        }
    }

    #[test]
    fn chips_y_alto_del_popover_caben_en_el_area_embebida() {
        // Popover embebido: ancho 420 dentro de inner_w = 600, área de 628×294 bajo la barra.
        let width = 600.0_f32.min(420.0);
        let inner = width - 24.0;
        let transparency_chip =
            (inner - POPOVER_TRANSPARENCY_LABEL_W - POPOVER_CHIP_GAP * 4.0) / 5.0;
        assert!(
            transparency_chip >= 24.0,
            "chip de transparencia demasiado estrecho: {transparency_chip}"
        );
        let anchor_chip = (inner - POPOVER_ANCHOR_LABEL_W - POPOVER_CHIP_GAP * 3.0) / 4.0;
        assert!(
            anchor_chip >= 80.0,
            "chip de ancla demasiado estrecho: {anchor_chip}"
        );
        // Alto: pad 12 + 26 + 6 + 24 + 6 + 24 + 6 + 24 + 6 + 28 + 12 = 174.
        let height = 12.0 + 26.0 + 6.0 + 24.0 + 6.0 + 24.0 + 6.0 + 24.0 + 6.0 + 28.0 + 12.0;
        assert_eq!(height, 174.0);
        // Bajo la barra (y = 42 en módulo) cabe de sobra en 294 y también en la cota 282.
        assert!(42.0 + height <= 282.0);
        // Y deja ver la rejilla por debajo: 42 + 174 = 216 < 294.
        assert_eq!(42.0 + height, 216.0);
    }

    #[test]
    fn etiquetas_y_formato_de_las_metricas_nuevas_en_tarjetas() {
        // value_parts da el formato compacto de uptime y las unidades nuevas.
        let uptime = MetricSample::new(MetricKind::Uptime, Some(12_000.0), "");
        assert_eq!(value_parts(&uptime), Some(("3h20m".to_string(), "")));
        assert_eq!(display_value(&uptime), "3 h 20 min");
        let fan = MetricSample::new(MetricKind::GpuFan, Some(45.0), "%");
        assert_eq!(value_parts(&fan), Some(("45".to_string(), "%")));
        let clock = MetricSample::new(MetricKind::GpuClock, Some(1830.0), "MHz");
        assert_eq!(value_parts(&clock), Some(("1830".to_string(), "MHz")));
        let read = MetricSample::new(MetricKind::DiskRead, Some(12.3), "MB/s");
        assert_eq!(value_parts(&read), Some(("12.30".to_string(), "MB/s")));
        let battery = MetricSample::new(MetricKind::Battery, Some(80.0), "%");
        assert_eq!(value_parts(&battery), Some(("80".to_string(), "%")));
        let ping = MetricSample::new(MetricKind::Ping, Some(12.0), "ms");
        assert_eq!(value_parts(&ping), Some(("12".to_string(), "ms")));
        assert_eq!(sample_text(&ping), "12 ms");
        let ping_bajo = MetricSample::new(MetricKind::Ping, Some(0.0), "ms");
        assert_eq!(value_parts(&ping_bajo), Some(("<1".to_string(), "ms")));
        assert_eq!(sample_text(&ping_bajo), "<1 ms");
        // Etiquetas de respaldo (sin i18n cargado) para las métricas nuevas.
        for (kind, label, key) in [
            (
                MetricKind::GpuFan,
                "Ventilador de GPU",
                "performance.metric.gpu_fan",
            ),
            (
                MetricKind::GpuClock,
                "Reloj de GPU",
                "performance.metric.gpu_clock",
            ),
            (
                MetricKind::DiskRead,
                "Disco (lectura)",
                "performance.metric.disk_read",
            ),
            (
                MetricKind::DiskWrite,
                "Disco (escritura)",
                "performance.metric.disk_write",
            ),
            (MetricKind::Battery, "Batería", "performance.metric.battery"),
            (
                MetricKind::Uptime,
                "Tiempo encendido",
                "performance.metric.uptime",
            ),
            (MetricKind::Ping, "Ping", "performance.metric.ping"),
        ] {
            assert_eq!(metric_label_key(kind), key);
            assert_eq!(metric_label(kind), label);
        }
    }

    #[test]
    fn sin_ruta_no_guarda_pero_aplica_los_cambios() {
        let (calls, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, None);
        let initial = calls.load(Ordering::SeqCst);
        panel.toggle_metric(MetricKind::Fps);
        assert!(!panel.settings().is_visible(MetricKind::Fps));
        assert_eq!(calls.load(Ordering::SeqCst), initial + 1);
        panel.set_compact(true);
        assert!(panel.settings().compact);
        panel.set_overlay(true);
        assert!(panel.overlay_enabled());
        assert_eq!(panel.click(1.0, 1.0), None);
        assert!(!panel.key(0x41, false, false));
        assert!(!panel.char_input('a'));
        assert!(!panel.paste("x"));
        assert!(!panel.wheel(-120));
        assert_eq!(panel.copy(), None);
    }

    #[test]
    fn tick_y_advance_respetan_el_refresco() {
        let (calls, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, None);
        let initial = calls.load(Ordering::SeqCst);
        assert_eq!(initial, 1);
        assert!(panel.wants_ticks());
        panel.tick();
        assert_eq!(calls.load(Ordering::SeqCst), initial);
        let last = panel.monitor.last_sample_ms().expect("muestra inicial");
        panel.advance(last + 999);
        assert_eq!(calls.load(Ordering::SeqCst), initial);
        panel.advance(last + MAX_REFRESH_MS as u64);
        assert_eq!(calls.load(Ordering::SeqCst), initial + 1);
        panel.advance(last + MAX_REFRESH_MS as u64 + 10);
        assert_eq!(calls.load(Ordering::SeqCst), initial + 1);
    }

    #[test]
    fn historial_crece_con_cada_muestra_y_se_acota() {
        let (_, monitor) = fake_monitor(MIN_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, None);
        assert_eq!(panel.history().len(MetricKind::CpuUsage), 1);
        let mut now = panel.monitor.last_sample_ms().unwrap();
        for _ in 0..(HISTORY_LEN + 10) {
            now += u64::from(MIN_REFRESH_MS);
            panel.advance(now);
        }
        assert_eq!(panel.history().len(MetricKind::CpuUsage), HISTORY_LEN);
        assert_eq!(
            panel.history().values(MetricKind::CpuUsage).back(),
            Some(&42.0)
        );
        // La métrica sin dato no acumula historial.
        assert!(panel.history().is_empty(MetricKind::CpuTemperature));
    }

    #[test]
    fn archivo_corrupto_no_rompe_el_panel() {
        let path = temp_file("corrupto");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ esto no es json").unwrap();
        let (_, monitor) = fake_monitor(MIN_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        panel.set_compact(true);
        assert!(
            panel.notice.is_none(),
            "guardar reemplaza el archivo corrupto"
        );
        assert!(PerformanceSettings::load(&path).compact);
    }

    #[test]
    fn formato_de_valor_con_na_traducido() {
        let percent = MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%");
        assert_eq!(sample_text(&percent), "42%");
        let power = MetricSample::new(MetricKind::CpuPower, Some(35.26), "W");
        assert_eq!(sample_text(&power), "35.3 W");
        let temp = MetricSample::new(MetricKind::CpuTemperature, Some(45.0), "°C");
        assert_eq!(sample_text(&temp), "45°C");
        let fps = MetricSample::new(MetricKind::Fps, Some(144.0), "FPS");
        assert_eq!(sample_text(&fps), "144 FPS");
        let na = tr("performance.na", "N/D");
        assert_eq!(
            sample_text(&MetricSample::new(MetricKind::CpuTemperature, None, "°C")),
            na
        );
        assert_eq!(
            sample_text(&MetricSample::new(MetricKind::Fps, Some(f32::NAN), "FPS")),
            na
        );
        assert_eq!(
            sample_text(&MetricSample::new(
                MetricKind::GpuPower,
                Some(f32::INFINITY),
                "W"
            )),
            na
        );

        // Separación número/unidad para las tarjetas; sin dato no hay partes.
        assert_eq!(value_parts(&percent), Some(("42".into(), "%")));
        assert_eq!(value_parts(&power), Some(("35.3".into(), "W")));
        assert_eq!(value_parts(&temp), Some(("45".into(), "°C")));
        assert_eq!(value_parts(&fps), Some(("144".into(), "FPS")));
        assert_eq!(
            value_parts(&MetricSample::new(
                MetricKind::CpuFrequency,
                Some(3399.6),
                "MHz"
            )),
            Some(("3400".into(), "MHz"))
        );
        assert_eq!(
            value_parts(&MetricSample::new(MetricKind::NetDown, Some(0.845), "MB/s")),
            Some(("0.85".into(), "MB/s"))
        );
        assert_eq!(
            value_parts(&MetricSample::new(MetricKind::NetUp, Some(123.45), "MB/s")),
            Some(("123.4".into(), "MB/s"))
        );
        assert_eq!(
            value_parts(&MetricSample::new(
                MetricKind::ProcessCount,
                Some(312.0),
                ""
            )),
            Some(("312".into(), ""))
        );
        assert_eq!(
            value_parts(&MetricSample::new(MetricKind::SwapUsage, Some(52.34), "%")),
            Some(("52.3".into(), "%"))
        );
        assert_eq!(
            value_parts(&MetricSample::new(MetricKind::DiskUsage, Some(90.01), "%")),
            Some(("90".into(), "%"))
        );
        // Unidad vacía en el contrato usa la unidad por defecto (procesos: sin unidad).
        assert_eq!(
            value_parts(&MetricSample::new(
                MetricKind::ProcessCount,
                Some(282.0),
                ""
            )),
            Some(("282".into(), ""))
        );
        assert_eq!(
            value_parts(&MetricSample::new(MetricKind::CpuTemperature, None, "°C")),
            None
        );
    }
}

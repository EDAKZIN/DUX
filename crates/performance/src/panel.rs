//! Panel de Rendimiento: tarjetas de métricas con color propio y mini gráficas,
//! selector de métricas visibles y conmutador de la superposición tipo Afterburner.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::metrics::{MetricKind, MetricSample};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::history::History;
use crate::palette::metric_rgba;
use crate::{
    METRIC_ORDER, Monitor, OverlayAnchor, PerformanceSettings, default_unit, display_value,
    format_mb_per_s, metric_label_key, trim_number,
};

/// Ids de región del panel.
pub const VIEW_EXTENDED: &str = "performance.view.extended";
pub const VIEW_COMPACT: &str = "performance.view.compact";
pub const METRICS_BUTTON: &str = "performance.metrics";
/// Interruptor de la superposición tipo Afterburner.
pub const OVERLAY_TOGGLE: &str = "performance.overlay";
/// `extra` es el índice en [`METRIC_ORDER`].
pub const METRIC_TOGGLE: &str = "performance.metric";
/// Chips de posición de la superposición; `extra` es el índice en [`OVERLAY_ANCHORS`].
pub const OVERLAY_ANCHOR: &str = "performance.overlay.anchor";
/// Botón que despliega el selector de métricas de la superposición.
pub const OVERLAY_METRICS_BUTTON: &str = "performance.overlay.metrics";
/// Interruptor de una métrica en la superposición; `extra` es el índice en [`METRIC_ORDER`].
pub const OVERLAY_METRIC: &str = "performance.overlay.metric";
/// Chips de opacidad del fondo de la superposición; `extra` es el índice en [`OVERLAY_OPACITIES`].
pub const OVERLAY_OPACITY: &str = "performance.overlay.opacity";
/// Interruptor de etiquetas blancas de métricas en la superposición.
pub const OVERLAY_LABELS_WHITE: &str = "performance.overlay.labels_white";

/// Posiciones de la superposición en el orden de los chips (extra de [`OVERLAY_ANCHOR`]).
pub const OVERLAY_ANCHORS: [OverlayAnchor; 4] = [
    OverlayAnchor::TopCenter,
    OverlayAnchor::TopRight,
    OverlayAnchor::BottomRight,
    OverlayAnchor::BottomLeft,
];

/// Porcentajes de los chips de opacidad (extra de [`OVERLAY_OPACITY`]).
pub const OVERLAY_OPACITIES: [u8; 4] = [50, 70, 88, 100];

// Geometría de las tarjetas y la rejilla.
const CARD_GAP: f32 = 10.0;
const CARD_H_EXTENDED: f32 = 112.0;
const CARD_H_COMPACT: f32 = 64.0;
const SPARK_H: f32 = 22.0;
const BAR_W: f32 = 3.0;
const BAR_GAP: f32 = 3.0;

/// Acciones que el panel delega en la aplicación.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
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
        MetricKind::Fps => "FPS",
        MetricKind::RamUsage => "Uso de RAM",
        MetricKind::VramUsage => "Uso de VRAM",
        MetricKind::SwapUsage => "Uso de swap",
        MetricKind::DiskUsage => "Uso de disco",
        MetricKind::NetDown => "Red (bajada)",
        MetricKind::NetUp => "Red (subida)",
        MetricKind::ProcessCount => "Procesos",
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
    let unit = if sample.unit.is_empty() {
        default_unit(sample.kind)
    } else {
        sample.unit
    };
    let parts = match unit {
        "FPS" | "fps" => (format!("{:.0}", value.max(0.0)), "FPS"),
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
        let label = ellipsize(painter, &label, 11.0, 700, label_w);
        painter.text(
            &label,
            Rect::new(label_x, top, label_w, 16.0),
            TextStyle::new(11.0, 700, color, Align::Left),
        )?;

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
        let label_w = (rect.x + pad + text_w - label_x).max(0.0);
        let label = ellipsize(painter, &label, 10.5, 700, label_w);
        painter.text(
            &label,
            Rect::new(label_x, top, label_w, 16.0),
            TextStyle::new(10.5, 700, color, Align::Left),
        )?;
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

    /// Verdadero si el selector de métricas está desplegado.
    pub fn show_metrics(&self) -> bool {
        self.show_metrics
    }

    /// Verdadero si el selector de métricas de la superposición está desplegado.
    pub fn show_overlay_metrics(&self) -> bool {
        self.show_overlay_metrics
    }

    /// Métricas activas en la superposición, en orden canónico.
    pub fn overlay_visible(&self) -> &[MetricKind] {
        &self.monitor.settings().overlay_visible
    }

    /// Opacidad vigente del fondo de la superposición (%).
    pub fn overlay_opacity(&self) -> u8 {
        self.monitor.settings().overlay_opacity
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

    /// Fija la opacidad del fondo de la superposición (acotada a 25..=100 %), persiste y
    /// conserva el resto de ajustes.
    pub fn set_overlay_opacity(&mut self, opacity: u8) {
        let mut settings = self.monitor.settings().clone();
        settings.set_overlay_opacity(opacity);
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
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let Some(hit) = self.hits.hit(x, y) else {
            self.show_metrics = false;
            self.show_overlay_metrics = false;
            return None;
        };
        match hit.id {
            VIEW_EXTENDED => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
                self.set_compact(false);
            }
            VIEW_COMPACT => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
                self.set_compact(true);
            }
            METRICS_BUTTON => {
                self.show_metrics = !self.show_metrics;
                self.show_overlay_metrics = false;
            }
            OVERLAY_METRICS_BUTTON => {
                if self.monitor.settings().overlay {
                    self.show_overlay_metrics = !self.show_overlay_metrics;
                } else {
                    self.show_overlay_metrics = false;
                }
                self.show_metrics = false;
            }
            OVERLAY_ANCHOR => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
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
            OVERLAY_OPACITY => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
                if let Some(opacity) = OVERLAY_OPACITIES.get(hit.extra as usize) {
                    self.set_overlay_opacity(*opacity);
                }
            }
            OVERLAY_LABELS_WHITE => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
                self.toggle_overlay_labels_white();
            }
            _ => {
                self.show_metrics = false;
                self.show_overlay_metrics = false;
            }
        }
        None
    }

    /// Sin edición de texto: no consume teclas.
    pub fn key(&mut self, _vk: u32, _ctrl: bool, _shift: bool) -> bool {
        false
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
    /// Layout: barra superior de 32 DIP y, con la superposición activa, dos filas compactas
    /// de configuración debajo:
    /// - Fila 1 (26 DIP embebido / 28 ventana): 4 chips de ancla (`OVERLAY_ANCHOR`, extra =
    ///   índice en [`OVERLAY_ANCHORS`]) y botón de métricas (`OVERLAY_METRICS_BUTTON`).
    /// - Fila 2 (24 DIP embebido / 26 ventana): interruptor "Etiquetas blancas"
    ///   (`OVERLAY_LABELS_WHITE`) a la izquierda y rótulo "Opacidad" con chips 50/70/88/100 %
    ///   (`OVERLAY_OPACITY`, extra = índice en [`OVERLAY_OPACITIES`], activo resaltado) a la
    ///   derecha. Si el ancho no alcanza, los rótulos se recortan y los chips se omiten por
    ///   debajo de 24 DIP de ancho.
    ///
    /// La rejilla empieza después y hace scroll.
    ///
    /// Regiones: `VIEW_EXTENDED`, `VIEW_COMPACT`, `METRICS_BUTTON`, `OVERLAY_TOGGLE`,
    /// `OVERLAY_ANCHOR`, `OVERLAY_METRICS_BUTTON`, `OVERLAY_LABELS_WHITE`, `OVERLAY_OPACITY`,
    /// `METRIC_TOGGLE` y `OVERLAY_METRIC` (estas dos con extra = índice en [`METRIC_ORDER`]).
    ///
    /// Selectores de métricas: rejilla de 3 columnas × hasta 5 filas con las 15 métricas
    /// (celdas de 27 DIP → 40 + 135 + 8 = 183 DIP de alto, ancho máximo 520 DIP). En el área
    /// embebida (628×312) con la superposición activa el selector empieza en y≈102 y termina
    /// en y≈285, así que cabe sin scroll; sin superposición empieza en y≈42.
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

        // Segmentado Extendido/Compacto a la izquierda.
        let seg_w = if embedded {
            150.0_f32.min(inner_w * 0.5)
        } else {
            220.0_f32.min(inner_w * 0.5)
        };
        let seg_rect = Rect::new(margin, bar_y, seg_w, 32.0);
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

        // Botón Métricas a la derecha.
        let button_w = if embedded {
            100.0_f32.min(inner_w * 0.35)
        } else {
            132.0_f32.min(inner_w * 0.4)
        };
        let button_rect = Rect::new(margin + inner_w - button_w, bar_y, button_w, 32.0);
        let (fill, color) = if self.show_metrics {
            (theme.accent, theme.on_accent)
        } else if embedded {
            (theme.glass_strong, theme.text)
        } else {
            (theme.card, theme.text)
        };
        painter.rounded_rect(button_rect, 16.0, fill)?;
        painter.icon(
            "\u{E713}",
            Rect::new(button_rect.x + 8.0, button_rect.y, 16.0, button_rect.h),
            13.0,
            color,
            Align::Center,
        )?;
        painter.text(
            &tr("performance.metrics_button", "Métricas"),
            Rect::new(
                button_rect.x + 24.0,
                button_rect.y,
                (button_rect.w - 32.0).max(0.0),
                button_rect.h,
            ),
            TextStyle::new(
                if embedded { 11.5 } else { 12.5 },
                600,
                color,
                Align::Center,
            ),
        )?;
        self.hits
            .add_painted(painter, METRICS_BUTTON, button_rect, 0);

        // Interruptor "Superposición" justo a la izquierda del botón Métricas.
        let overlay_label = tr("performance.overlay", "Superposición");
        let sw_w = if embedded { 36.0 } else { 40.0 };
        let sw_h = if embedded { 20.0 } else { 22.0 };
        let overlay_label_w = painter.measure_text(&overlay_label, 11.5, 600);
        let toggle_w = overlay_label_w + 8.0 + sw_w;
        let toggle_rect = Rect::new(button_rect.x - 8.0 - toggle_w, bar_y, toggle_w, 32.0);
        let toggle_color = if overlay_on { theme.text } else { theme.muted };
        let toggle_text = ellipsize(painter, &overlay_label, 11.5, 600, overlay_label_w + 2.0);
        painter.text(
            &toggle_text,
            Rect::new(toggle_rect.x, bar_y, overlay_label_w + 2.0, 32.0),
            TextStyle::new(11.5, 600, toggle_color, Align::Left),
        )?;
        let switch_rect = Rect::new(
            toggle_rect.x + toggle_w - sw_w,
            bar_y + (32.0 - sw_h) / 2.0,
            sw_w,
            sw_h,
        );
        widgets::switch(painter, theme, OVERLAY_TOGGLE, switch_rect, overlay_on)?;
        self.hits
            .add_painted(painter, OVERLAY_TOGGLE, toggle_rect, 0);

        // Centro de la barra: aviso de guardado o título compacto en modo embebido.
        let mid_x = seg_rect.x + seg_rect.w + 10.0;
        let mid_w = (toggle_rect.x - 8.0 - mid_x).max(0.0);
        if let Some(notice) = &self.notice {
            if mid_w > 30.0 {
                let text = ellipsize(painter, notice, 11.0, 500, mid_w);
                painter.text(
                    &text,
                    Rect::new(mid_x, bar_y, mid_w, 32.0),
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
                Rect::new(mid_x, bar_y, mid_w, 32.0),
                TextStyle::new(14.5, 600, theme.text, Align::Left),
            )?;
        }

        // Fila de configuración de la superposición (solo si está activa). En embebido son
        // dos líneas compactas bajo la barra superior que empujan la rejilla (con scroll).
        let available = metrics_with_data(&self.samples);
        let mut top_after_bar = bar_y + 32.0;
        if overlay_on {
            let row_y = top_after_bar + 6.0;
            let row_h = if embedded { 26.0 } else { 28.0 };
            let gap = if embedded { 4.0 } else { 6.0 };
            let row_gap = if embedded { 4.0 } else { 6.0 };
            let chip_font = if embedded { 10.5 } else { 11.5 };
            let button_text = tr(
                "performance.overlay.metrics",
                "Métricas de la superposición",
            );
            let button_w = (painter.measure_text(&button_text, chip_font, 600)
                + if embedded { 18.0 } else { 24.0 })
            .min((inner_w * 0.45).max(72.0));
            let button_rect = Rect::new(margin + inner_w - button_w, row_y, button_w, row_h);
            let chips_w = (button_rect.x - gap - margin).max(0.0);
            let chip_w = ((chips_w - gap * 3.0) / 4.0).max(0.0);
            for (index, anchor) in OVERLAY_ANCHORS.iter().enumerate() {
                if chip_w < 8.0 {
                    continue;
                }
                let rect = Rect::new(margin + index as f32 * (chip_w + gap), row_y, chip_w, row_h);
                let active = self.monitor.settings().overlay_anchor == *anchor;
                let (fill, color) = if active {
                    (theme.accent, theme.on_accent)
                } else if embedded {
                    (theme.glass_strong, theme.muted)
                } else {
                    (theme.card, theme.muted)
                };
                painter.rounded_rect(rect, row_h / 2.0, fill)?;
                if !active {
                    painter.round_rect_stroke(rect, row_h / 2.0, 1.0, theme.border)?;
                }
                let label = ellipsize(
                    painter,
                    &anchor_label(*anchor),
                    chip_font,
                    600,
                    (rect.w - 8.0).max(0.0),
                );
                painter.text(
                    &label,
                    rect,
                    TextStyle::new(chip_font, 600, color, Align::Center),
                )?;
                self.hits
                    .add_painted(painter, OVERLAY_ANCHOR, rect, index as u64);
            }
            let (fill, color) = if self.show_overlay_metrics {
                (theme.accent, theme.on_accent)
            } else if embedded {
                (theme.glass_strong, theme.text)
            } else {
                (theme.card, theme.text)
            };
            painter.rounded_rect(button_rect, row_h / 2.0, fill)?;
            if !self.show_overlay_metrics {
                painter.round_rect_stroke(button_rect, row_h / 2.0, 1.0, theme.border)?;
            }
            let label = ellipsize(
                painter,
                &button_text,
                chip_font,
                600,
                (button_rect.w - 12.0).max(0.0),
            );
            painter.text(
                &label,
                button_rect,
                TextStyle::new(chip_font, 600, color, Align::Center),
            )?;
            self.hits
                .add_painted(painter, OVERLAY_METRICS_BUTTON, button_rect, 0);
            top_after_bar = row_y + row_h;

            // Segunda fila: "Etiquetas blancas" (izquierda) y opacidad (derecha).
            let row2_y = top_after_bar + row_gap;
            let row2_h = if embedded { 24.0 } else { 26.0 };
            let switch_w = if embedded { 36.0 } else { 40.0 };
            let switch_h = if embedded { 20.0 } else { 22.0 };
            let row2_font = if embedded { 10.5 } else { 11.5 };
            // El interruptor con su rótulo cabe en media fila dejando 12 DIP de centro.
            let max_text_w = (((inner_w - 12.0) / 2.0) - switch_w - 8.0).max(0.0);

            let labels_text = tr("performance.overlay.labels_white", "Etiquetas blancas");
            let labels_text_w = painter
                .measure_text(&labels_text, row2_font, 600)
                .min(max_text_w);
            let labels_on = self.monitor.settings().overlay_labels_white;
            let labels_group_w = labels_text_w + 8.0 + switch_w;
            let labels_rect = Rect::new(margin, row2_y, labels_group_w, row2_h);
            painter.text(
                &ellipsize(painter, &labels_text, row2_font, 600, labels_text_w),
                Rect::new(margin, row2_y, labels_text_w, row2_h),
                TextStyle::new(
                    row2_font,
                    600,
                    if labels_on { theme.text } else { theme.muted },
                    Align::Left,
                ),
            )?;
            widgets::switch(
                painter,
                theme,
                OVERLAY_LABELS_WHITE,
                Rect::new(
                    margin + labels_text_w + 8.0,
                    row2_y + (row2_h - switch_h) / 2.0,
                    switch_w,
                    switch_h,
                ),
                labels_on,
            )?;
            self.hits
                .add_painted(painter, OVERLAY_LABELS_WHITE, labels_rect, 0);

            // Opacidad a la derecha del interruptor: rótulo y chips 50/70/88/100 %.
            let mid_x = margin + labels_group_w + 12.0;
            let mid_right = margin + inner_w;
            let mid_w = (mid_right - mid_x).max(0.0);
            let opacity_text = tr("performance.overlay.opacity", "Opacidad");
            let opacity_label_w =
                (painter.measure_text(&opacity_text, row2_font, 600) + 6.0).min(mid_w);
            if opacity_label_w > 0.0 {
                painter.text(
                    &ellipsize(painter, &opacity_text, row2_font, 600, opacity_label_w),
                    Rect::new(mid_x, row2_y, opacity_label_w, row2_h),
                    TextStyle::new(row2_font, 600, theme.muted, Align::Left),
                )?;
            }
            let chips_x = mid_x + opacity_label_w;
            let chips_w = (mid_right - chips_x).max(0.0);
            let chip_gap = if embedded { 4.0 } else { 6.0 };
            let opacity_chip_w =
                ((chips_w - chip_gap * 3.0) / 4.0).min(if embedded { 54.0 } else { 62.0 });
            if opacity_chip_w >= 24.0 {
                let current = self.monitor.settings().overlay_opacity;
                for (index, value) in OVERLAY_OPACITIES.iter().enumerate() {
                    let rect = Rect::new(
                        chips_x + index as f32 * (opacity_chip_w + chip_gap),
                        row2_y,
                        opacity_chip_w,
                        row2_h,
                    );
                    let active = current == *value;
                    let (fill, color) = if active {
                        (theme.accent, theme.on_accent)
                    } else if embedded {
                        (theme.glass_strong, theme.muted)
                    } else {
                        (theme.card, theme.muted)
                    };
                    painter.rounded_rect(rect, row2_h / 2.0, fill)?;
                    if !active {
                        painter.round_rect_stroke(rect, row2_h / 2.0, 1.0, theme.border)?;
                    }
                    painter.text(
                        &format!("{value}%"),
                        rect,
                        TextStyle::new(row2_font, 600, color, Align::Center),
                    )?;
                    self.hits
                        .add_painted(painter, OVERLAY_OPACITY, rect, index as u64);
                }
            }
            top_after_bar = row2_y + row2_h;
        }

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
        let grid_top = if overlay_on {
            top_after_bar + if embedded { 6.0 } else { 10.0 }
        } else if embedded {
            top_after_bar + 8.0
        } else {
            126.0
        };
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
        let rows = count.div_ceil(cols);
        let content_h = if count == 0 {
            0.0
        } else {
            rows as f32 * card_h + rows.saturating_sub(1) as f32 * CARD_GAP
        };
        self.grid_view_h = grid_rect.h;
        self.grid_content_h = content_h;
        let max_scroll = (content_h - grid_rect.h).max(0.0);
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
            for (index, sample) in shown.iter().enumerate() {
                let row = index / cols;
                let col = index % cols;
                let rect = Rect::new(
                    grid_rect.x + col as f32 * (card_w + CARD_GAP),
                    grid_rect.y - self.scroll + row as f32 * (card_h + CARD_GAP),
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
                let thumb = (track * track / content_h).clamp(24.0_f32.min(track), track);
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

        // Selector flotante de métricas (visibles del panel o de la superposición), encima
        // de la rejilla. Solo lista las métricas con dato de la última muestra.
        let overlay_selector = overlay_on && self.show_overlay_metrics;
        if self.show_metrics || overlay_selector {
            let metrics_mode = self.show_metrics;
            let title = if metrics_mode {
                tr("performance.metrics_title", "Métricas visibles")
            } else {
                tr(
                    "performance.overlay.metrics",
                    "Métricas de la superposición",
                )
            };
            // 3 columnas × hasta 5 filas con las 15 métricas (máximo 183 DIP de alto embebido).
            let panel_w = 520.0_f32.min(inner_w);
            let panel_x = margin + inner_w - panel_w;
            // Bajo la barra superior; si la fila de superposición está visible, debajo de ella.
            let panel_y = if overlay_on {
                top_after_bar + if embedded { 6.0 } else { 8.0 }
            } else {
                bar_y + 38.0
            };
            let header_h = if embedded { 40.0 } else { 56.0 };
            let cell_h = if embedded { 27.0 } else { 34.0 };
            let bottom_pad = if embedded { 8.0 } else { 12.0 };
            let cols = 3usize;
            let rows = available.len().div_ceil(cols).max(1);
            let panel_h = header_h + rows as f32 * cell_h + bottom_pad;
            let rect = Rect::new(panel_x, panel_y, panel_w, panel_h);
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
                    let label_w = (cell.w - sw_cell_w - 24.0).max(0.0);
                    let label = ellipsize(
                        painter,
                        &metric_label(*kind),
                        if embedded { 11.5 } else { 12.5 },
                        500,
                        label_w,
                    );
                    let label_color = if on { theme.text } else { theme.muted };
                    painter.text(
                        &label,
                        Rect::new(cell.x + 4.0, cell.y, label_w, cell.h),
                        TextStyle::new(
                            if embedded { 11.5 } else { 12.5 },
                            500,
                            label_color,
                            Align::Left,
                        ),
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
        assert!(!panel.overlay_enabled());
        assert_eq!(panel.overlay_anchor(), OverlayAnchor::TopCenter);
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
        assert_eq!(panel.overlay_visible(), METRIC_ORDER.as_slice());

        // Sin superposición activa el botón no despliega el selector.
        panel.hits.add(
            OVERLAY_METRICS_BUTTON,
            Rect::new(10.0, 10.0, 120.0, 26.0),
            0,
        );
        panel.click(20.0, 20.0);
        assert!(!panel.show_overlay_metrics());

        // Con la superposición activa abre el selector y cierra el de métricas.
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
        assert_eq!(panel.overlay_visible(), METRIC_ORDER.as_slice());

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
        assert_eq!(panel.overlay_visible(), METRIC_ORDER.as_slice());
        assert!(PerformanceSettings::load(&path).is_overlay_visible(MetricKind::RamUsage));

        // Las métricas nuevas usan su índice en METRIC_ORDER (extra de OVERLAY_METRIC).
        for kind in [
            MetricKind::CpuFrequency,
            MetricKind::SwapUsage,
            MetricKind::DiskUsage,
            MetricKind::NetDown,
            MetricKind::NetUp,
            MetricKind::ProcessCount,
        ] {
            let index = METRIC_ORDER.iter().position(|item| *item == kind).unwrap();
            assert_eq!(METRIC_ORDER[index], kind);
            panel.hits.add(
                OVERLAY_METRIC,
                Rect::new(10.0, 40.0, 200.0, 26.0),
                index as u64,
            );
            panel.click(20.0, 50.0);
            assert!(!panel.settings().is_overlay_visible(kind), "{kind:?}");
            assert!(!PerformanceSettings::load(&path).is_overlay_visible(kind));
            panel.hits.add(
                OVERLAY_METRIC,
                Rect::new(10.0, 40.0, 200.0, 26.0),
                index as u64,
            );
            panel.click(20.0, 50.0);
            assert!(panel.settings().is_overlay_visible(kind), "{kind:?}");
            assert_eq!(panel.overlay_visible(), METRIC_ORDER.as_slice());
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
        assert_eq!(OVERLAY_OPACITIES, [50, 70, 88, 100]);
        let path = temp_file("apariencia-overlay");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
        let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
        assert_eq!(panel.overlay_opacity(), 88);
        assert!(!panel.overlay_labels_white());

        // Interruptor de etiquetas blancas.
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

        // Chips de opacidad: cada indice fija su porcentaje y persiste.
        for (index, opacity) in OVERLAY_OPACITIES.iter().enumerate() {
            panel.hits.add(
                OVERLAY_OPACITY,
                Rect::new(10.0, 80.0, 50.0, 24.0),
                index as u64,
            );
            panel.click(20.0, 90.0);
            assert_eq!(panel.overlay_opacity(), *opacity, "indice {index}");
            assert_eq!(PerformanceSettings::load(&path).overlay_opacity, *opacity);
        }

        // Indice fuera de rango: conserva la opacidad actual.
        panel
            .hits
            .add(OVERLAY_OPACITY, Rect::new(10.0, 80.0, 50.0, 24.0), 9);
        panel.click(20.0, 90.0);
        assert_eq!(panel.overlay_opacity(), 100);
        assert!(panel.notice.is_none());

        // Setters directos: acotan la opacidad y guardan los booleanos.
        panel.set_overlay_opacity(10);
        assert_eq!(panel.overlay_opacity(), 25);
        assert_eq!(PerformanceSettings::load(&path).overlay_opacity, 25);
        panel.set_overlay_opacity(25);
        assert_eq!(panel.overlay_opacity(), 25);
        panel.toggle_overlay_labels_white();
        assert!(panel.overlay_labels_white());
        let saved = PerformanceSettings::load(&path);
        assert_eq!(saved.overlay_opacity, 25);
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
            MetricSample::new(MetricKind::ProcessCount, Some(312.0), ""),
        ];
        assert_eq!(
            metrics_with_data(&samples),
            vec![
                MetricKind::CpuUsage,
                MetricKind::CpuFrequency,
                MetricKind::GpuUsage,
                MetricKind::RamUsage,
                MetricKind::SwapUsage,
                MetricKind::DiskUsage,
                MetricKind::NetDown,
                MetricKind::NetUp,
                MetricKind::ProcessCount,
            ]
        );
        assert!(metrics_with_data(&[]).is_empty());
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

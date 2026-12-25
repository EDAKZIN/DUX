//! Panel de Rendimiento: tarjetas de métricas del sistema y selector de métricas visibles.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::metrics::{MetricKind, MetricSample};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::{
    METRIC_ORDER, Monitor, PerformanceSettings, default_unit, display_value, metric_label_key,
};

/// Ids de región del panel.
pub const VIEW_EXTENDED: &str = "performance.view.extended";
pub const VIEW_COMPACT: &str = "performance.view.compact";
pub const METRICS_BUTTON: &str = "performance.metrics";
/// `extra` es el índice en [`METRIC_ORDER`].
pub const METRIC_TOGGLE: &str = "performance.metric";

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
        MetricKind::GpuUsage => "Uso de GPU",
        MetricKind::GpuTemperature => "Temperatura de GPU",
        MetricKind::GpuPower => "Consumo de GPU",
        MetricKind::Fps => "FPS",
        MetricKind::RamUsage => "Uso de RAM",
        MetricKind::VramUsage => "Uso de VRAM",
    };
    tr(metric_label_key(kind), fallback)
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

fn draw_metric_card(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    sample: &MetricSample,
    extended: bool,
) -> Result<()> {
    painter.rounded_rect(rect, 16.0, theme.card)?;
    let label = metric_label(sample.kind);
    let unit = if sample.unit.is_empty() {
        default_unit(sample.kind)
    } else {
        sample.unit
    };
    let available = sample.value.is_some_and(f32::is_finite);
    let text = sample_text(sample);
    let value_color = if available { theme.text } else { theme.muted };

    if extended {
        let header_y = rect.y + 14.0;
        let unit_w = 56.0_f32.min(rect.w * 0.3);
        let label_w = (rect.w - 36.0 - unit_w - 8.0).max(0.0);
        let label = ellipsize(painter, &label, 13.0, 600, label_w);
        painter.text(
            &label,
            Rect::new(rect.x + 18.0, header_y, label_w, 20.0),
            TextStyle::new(13.0, 600, theme.text, Align::Left),
        )?;
        let unit = ellipsize(painter, unit, 11.5, 600, unit_w);
        painter.text(
            &unit,
            Rect::new(rect.x + rect.w - 18.0 - unit_w, header_y, unit_w, 20.0),
            TextStyle::new(11.5, 600, theme.muted, Align::Right),
        )?;
        let value_w = (rect.w - 36.0).max(0.0);
        let value_text = ellipsize(painter, &text, 32.0, 700, value_w);
        painter.text(
            &value_text,
            Rect::new(rect.x + 18.0, rect.y + 42.0, value_w, 42.0),
            TextStyle::new(32.0, 700, value_color, Align::Left),
        )?;
        if let Some(detail) = sample.detail.as_deref()
            && !detail.is_empty()
        {
            let detail = ellipsize(painter, detail, 11.5, 400, value_w);
            painter.text(
                &detail,
                Rect::new(rect.x + 18.0, rect.y + 92.0, value_w, 20.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
        }
    } else {
        let header_y = rect.y + 9.0;
        let unit_w = 42.0_f32.min(rect.w * 0.3);
        let label_w = (rect.w - 28.0 - unit_w - 6.0).max(0.0);
        let label = ellipsize(painter, &label, 11.5, 600, label_w);
        painter.text(
            &label,
            Rect::new(rect.x + 14.0, header_y, label_w, 17.0),
            TextStyle::new(11.5, 600, theme.text, Align::Left),
        )?;
        let unit = ellipsize(painter, unit, 10.5, 600, unit_w);
        painter.text(
            &unit,
            Rect::new(rect.x + rect.w - 14.0 - unit_w, header_y, unit_w, 17.0),
            TextStyle::new(10.5, 600, theme.muted, Align::Right),
        )?;
        let value_w = (rect.w - 28.0).max(0.0);
        let value_text = ellipsize(painter, &text, 21.0, 700, value_w);
        painter.text(
            &value_text,
            Rect::new(rect.x + 14.0, rect.y + 30.0, value_w, 36.0),
            TextStyle::new(21.0, 700, value_color, Align::Left),
        )?;
    }
    Ok(())
}

/// Panel de Rendimiento. Recibe un [`Monitor`] ya construido (el panel no conoce sensores) y,
/// opcionalmente, la ruta del JSON de ajustes para persistir los cambios de vista y métricas.
pub struct PerformancePanel {
    monitor: Monitor,
    settings_path: Option<PathBuf>,
    samples: Vec<MetricSample>,
    show_metrics: bool,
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
            show_metrics: false,
            notice: None,
            scroll: 0.0,
            grid_view_h: 0.0,
            grid_content_h: 0.0,
            hits: Hits::default(),
        };
        panel.advance(now_ms());
        if panel.samples.is_empty() {
            panel.samples = panel.monitor.sample();
        }
        panel
    }

    fn advance(&mut self, now_ms: u64) {
        if self.monitor.tick(now_ms) {
            self.samples = self.monitor.sample();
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

    /// Verdadero si el selector de métricas está desplegado.
    pub fn show_metrics(&self) -> bool {
        self.show_metrics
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
            return None;
        };
        match hit.id {
            VIEW_EXTENDED => {
                self.show_metrics = false;
                self.set_compact(false);
            }
            VIEW_COMPACT => {
                self.show_metrics = false;
                self.set_compact(true);
            }
            METRICS_BUTTON => self.show_metrics = !self.show_metrics,
            METRIC_TOGGLE => {
                if let Some(kind) = METRIC_ORDER.get(hit.extra as usize) {
                    self.toggle_metric(*kind);
                }
            }
            _ => self.show_metrics = false,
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

    /// Desplaza la rejilla de tarjetas (si el selector de métricas está abierto, no hace nada).
    pub fn wheel(&mut self, delta: i32) -> bool {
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
        let (width, height) = size;
        painter.clear(theme.window);
        self.hits.clear();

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

        let margin = 24.0;
        let inner_w = (width - margin * 2.0).max(0.0);
        if inner_w < 240.0 || height < 260.0 {
            return Ok(());
        }

        let compact = self.monitor.settings().compact;

        // Barra superior: vista y botón de métricas visibles.
        let bar_y = 82.0;
        let seg_w = 220.0_f32.min(inner_w * 0.5);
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

        let button_w = 132.0_f32.min(inner_w * 0.4);
        let button_rect = Rect::new(margin + inner_w - button_w, bar_y, button_w, 32.0);
        let (fill, color) = if self.show_metrics {
            (theme.accent, theme.on_accent)
        } else {
            (theme.card, theme.text)
        };
        painter.rounded_rect(button_rect, 16.0, fill)?;
        painter.icon(
            "\u{E713}",
            Rect::new(button_rect.x + 10.0, button_rect.y, 18.0, button_rect.h),
            13.0,
            color,
            Align::Center,
        )?;
        painter.text(
            &tr("performance.metrics_button", "Métricas"),
            Rect::new(
                button_rect.x + 28.0,
                button_rect.y,
                (button_rect.w - 36.0).max(0.0),
                button_rect.h,
            ),
            TextStyle::new(12.5, 600, color, Align::Center),
        )?;
        self.hits
            .add_painted(painter, METRICS_BUTTON, button_rect, 0);

        // Aviso de error al guardar (entre el segmentado y el botón).
        if let Some(notice) = &self.notice {
            let notice_x = seg_rect.x + seg_rect.w + 12.0;
            let notice_w = (button_rect.x - 12.0 - notice_x).max(0.0);
            if notice_w > 40.0 {
                let text = ellipsize(painter, notice, 11.5, 500, notice_w);
                painter.text(
                    &text,
                    Rect::new(notice_x, bar_y, notice_w, 32.0),
                    TextStyle::new(11.5, 500, theme.danger, Align::Left),
                )?;
            }
        }

        // Rejilla de tarjetas por métrica visible.
        let grid_top = 126.0;
        let grid_rect = Rect::new(
            margin,
            grid_top,
            inner_w,
            (height - grid_top - 20.0).max(0.0),
        );
        let cols: usize = if !compact {
            if inner_w >= 660.0 { 3 } else { 2 }
        } else if inner_w >= 680.0 {
            4
        } else {
            3
        };
        let gap = 12.0;
        let card_h = if compact { 76.0 } else { 128.0 };
        let card_w = ((inner_w - gap * (cols as f32 - 1.0)) / cols as f32).max(0.0);
        let count = self.samples.len();
        let rows = count.div_ceil(cols);
        let content_h = if count == 0 {
            0.0
        } else {
            rows as f32 * card_h + rows.saturating_sub(1) as f32 * gap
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
            painter.text(
                &tr("performance.no_metrics", "Sin métricas visibles"),
                grid_rect,
                TextStyle::new(13.0, 400, theme.muted, Align::Center),
            )?;
        } else {
            painter.push_clip(grid_rect);
            for index in 0..count {
                let row = index / cols;
                let col = index % cols;
                let rect = Rect::new(
                    grid_rect.x + col as f32 * (card_w + gap),
                    grid_rect.y - self.scroll + row as f32 * (card_h + gap),
                    card_w,
                    card_h,
                );
                if rect.y + rect.h < grid_rect.y || rect.y > grid_rect.y + grid_rect.h {
                    continue;
                }
                draw_metric_card(painter, theme, rect, &self.samples[index], !compact)?;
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

        // Selector flotante de métricas visibles (se dibuja encima de la rejilla).
        if self.show_metrics {
            let panel_w = 420.0_f32.min(inner_w);
            let panel_x = margin + inner_w - panel_w;
            let panel_y = 122.0;
            let header_h = 56.0;
            let cell_h = 36.0;
            let cols = 2usize;
            let rows = METRIC_ORDER.len().div_ceil(cols);
            let panel_h = header_h + rows as f32 * cell_h + 12.0;
            let rect = Rect::new(panel_x, panel_y, panel_w, panel_h);
            painter.rounded_rect(
                Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0),
                17.0,
                theme.track,
            )?;
            painter.rounded_rect(rect, 16.0, theme.card)?;
            painter.text(
                &tr("performance.metrics_title", "Métricas visibles"),
                Rect::new(rect.x + 18.0, rect.y + 10.0, rect.w - 36.0, 22.0),
                TextStyle::new(14.0, 600, theme.text, Align::Left),
            )?;
            painter.text(
                &tr("performance.metrics_hint", "Elige qué métricas mostrar"),
                Rect::new(rect.x + 18.0, rect.y + 31.0, rect.w - 36.0, 16.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
            let cell_w = (rect.w - 24.0) / cols as f32;
            for (index, kind) in METRIC_ORDER.iter().enumerate() {
                let row = index / cols;
                let col = index % cols;
                let cell = Rect::new(
                    rect.x + 12.0 + col as f32 * cell_w,
                    rect.y + header_h + row as f32 * cell_h,
                    cell_w,
                    cell_h,
                );
                let on = self.monitor.settings().is_visible(*kind);
                let label_w = (cell.w - 62.0).max(0.0);
                let label = ellipsize(painter, &metric_label(*kind), 12.5, 500, label_w);
                let label_color = if on { theme.text } else { theme.muted };
                painter.text(
                    &label,
                    Rect::new(cell.x + 8.0, cell.y, label_w, cell.h),
                    TextStyle::new(12.5, 500, label_color, Align::Left),
                )?;
                let switch_rect = Rect::new(
                    cell.x + cell.w - 46.0,
                    cell.y + (cell.h - 22.0) / 2.0,
                    40.0,
                    22.0,
                );
                widgets::switch(painter, theme, METRIC_TOGGLE, switch_rect, on)?;
                self.hits
                    .add_painted(painter, METRIC_TOGGLE, cell, index as u64);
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

    use crate::MAX_REFRESH_MS;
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
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("gpu_usage"));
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
        assert!(panel.notice.is_none());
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
    }
}

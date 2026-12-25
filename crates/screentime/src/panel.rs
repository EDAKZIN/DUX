//! Panel de Tiempo de pantalla: resumen diario y aplicaciones más usadas.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate};
use dux_core::format::human_duration;
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::{Result, Theme};

use crate::service::ScreenTimeService;
use crate::tracker::DayUsage;

/// Días que ofrece el selector: hoy y los seis anteriores.
pub const DAYS: u32 = 7;
/// Cada cuánto se vuelve a consultar el resumen del servicio.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(5);

/// Id de región de cada chip de día; `extra` es el desplazamiento (0 = hoy, hasta 6).
pub const DAY: &str = "screentime.day";

// Modo embebido dentro de la isla: sin cabecera, margen lateral 14 y filas compactas.
// En 536x238 caben 5 filas de 18 DIP (el máximo duro es 6); las apps restantes no se
// dibujan porque la rueda no desplaza esta lista.
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 4.0;
const EMBED_BOTTOM: f32 = 4.0;
const EMBED_CHIPS_H: f32 = 28.0;
const EMBED_SUMMARY_H: f32 = 62.0;
const EMBED_ROW_H: f32 = 18.0;
const EMBED_MAX_ROWS: usize = 6;

/// Paleta local de acentos para las barras por aplicación (6 colores, tema oscuro).
const APP_COLORS_DARK: [Rgba; 6] = [
    Rgba(216, 180, 254, 255),
    Rgba(125, 211, 252, 255),
    Rgba(134, 239, 172, 255),
    Rgba(253, 230, 138, 255),
    Rgba(253, 186, 116, 255),
    Rgba(147, 197, 253, 255),
];

/// Variantes oscurecidas de la paleta de apps para el tema claro.
const APP_COLORS_LIGHT: [Rgba; 6] = [
    Rgba(192, 38, 211, 255),
    Rgba(8, 145, 178, 255),
    Rgba(101, 163, 13, 255),
    Rgba(180, 83, 9, 255),
    Rgba(194, 65, 12, 255),
    Rgba(37, 99, 235, 255),
];

/// Color de la barra de la app en la posición `index` (rota entre los 6 acentos).
fn app_color(index: usize, theme: &Theme) -> Rgba {
    let palette = if theme.is_light {
        &APP_COLORS_LIGHT
    } else {
        &APP_COLORS_DARK
    };
    palette[index % palette.len()]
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

/// Resumen ya preparado para pintar un día.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DayView {
    /// Segundos activos sumados de todas las aplicaciones.
    pub total_secs: u64,
    /// Segundos con el usuario inactivo.
    pub idle_secs: u64,
    /// Hasta diez aplicaciones ordenadas de mayor a menor uso.
    pub apps: Vec<(String, u64)>,
}

impl DayView {
    /// Construye la vista desde el resumen de un día (`None` = día sin datos).
    pub fn from_summary(summary: Option<&DayUsage>) -> Self {
        match summary {
            Some(summary) => Self {
                total_secs: summary.total_secs(),
                idle_secs: summary.idle_secs,
                apps: summary.top(10),
            },
            None => Self::default(),
        }
    }

    /// Verdadero si el día no tiene ni uso activo ni inactividad.
    pub fn is_empty(&self) -> bool {
        self.total_secs == 0 && self.idle_secs == 0
    }

    /// Segundos de la aplicación con más uso (0 si no hay aplicaciones).
    pub fn max_secs(&self) -> u64 {
        self.apps.iter().map(|(_, secs)| *secs).max().unwrap_or(0)
    }
}

/// Fracción `0..=1` de una barra proporcional respecto al máximo del día.
pub fn bar_fraction(seconds: u64, max_seconds: u64) -> f32 {
    if max_seconds == 0 {
        return 0.0;
    }
    (seconds as f32 / max_seconds as f32).clamp(0.0, 1.0)
}

/// Fecha del chip `offset` (0 = hoy), acotado a los últimos [`DAYS`] días.
pub fn day_date(today: NaiveDate, offset: u32) -> NaiveDate {
    today - ChronoDuration::days(i64::from(offset.min(DAYS - 1)))
}

/// Etiqueta del chip de día: "Hoy" para el actual y "dd/mm" para los anteriores.
pub fn day_label(today: NaiveDate, offset: u32) -> String {
    if offset == 0 {
        return tr("screentime.today", "Hoy");
    }
    let day = day_date(today, offset);
    format!("{:02}/{:02}", day.day(), day.month())
}

/// Nombre visible de una clave de aplicación (la clave está en minúsculas y sin `.exe`).
pub fn display_app_name(key: &str) -> String {
    let trimmed = key.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => tr("screentime.unknown_app", "Desconocida"),
    }
}

/// Panel de Tiempo de pantalla. Comparte el servicio con la aplicación mediante `Arc`; el panel
/// no lo arranca, detiene ni cambia su estado de activación (eso se hace en Ajustes).
pub struct ScreenTimePanel {
    service: Arc<ScreenTimeService>,
    today: NaiveDate,
    offset: u32,
    view: DayView,
    last_refresh: Option<Instant>,
    hits: Hits,
}

impl ScreenTimePanel {
    /// Crea el panel con el servicio compartido y el día de hoy seleccionado.
    pub fn new(service: Arc<ScreenTimeService>) -> Self {
        let today = Local::now().date_naive();
        let mut panel = Self {
            service,
            today,
            offset: 0,
            view: DayView::default(),
            last_refresh: None,
            hits: Hits::default(),
        };
        panel.refresh();
        panel
    }

    /// Recupera el servicio compartido (por si la aplicación no conservaba otra copia).
    pub fn into_service(self) -> Arc<ScreenTimeService> {
        self.service
    }

    /// Referencia al servicio compartido.
    pub fn service(&self) -> &Arc<ScreenTimeService> {
        &self.service
    }

    /// Desplazamiento de día seleccionado (0 = hoy).
    pub fn selected_offset(&self) -> u32 {
        self.offset
    }

    /// Vista (resumen) del día seleccionado.
    pub fn view(&self) -> &DayView {
        &self.view
    }

    /// Reconsulta el resumen del día seleccionado en el servicio.
    pub fn refresh(&mut self) {
        self.today = Local::now().date_naive();
        let day = day_date(self.today, self.offset);
        self.view = DayView::from_summary(self.service.summary(day).as_ref());
        self.last_refresh = Some(Instant::now());
    }

    /// Selecciona un día por desplazamiento respecto a hoy y refresca el resumen.
    pub fn select_day(&mut self, offset: u32) {
        self.offset = offset.min(DAYS - 1);
        self.refresh();
    }

    /// Pide repintado periódico (el resumen avanza mientras el panel está abierto).
    pub fn wants_ticks(&self) -> bool {
        true
    }

    /// Refresca el resumen como mucho cada [`REFRESH_INTERVAL`].
    pub fn tick(&mut self) {
        if self
            .last_refresh
            .is_none_or(|instant| instant.elapsed() >= REFRESH_INTERVAL)
        {
            self.refresh();
        }
    }

    /// Aplica un clic en coordenadas del panel usando las regiones de la última vista dibujada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        if let Some(hit) = self.hits.hit(x, y)
            && hit.id == DAY
        {
            self.select_day(hit.extra as u32);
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

    /// Sin listas desplazables: la rueda no hace nada.
    pub fn wheel(&mut self, _delta: i32) -> bool {
        false
    }

    /// Sin edición de texto: no pega nada.
    pub fn paste(&mut self, _text: &str) -> bool {
        false
    }

    /// Sin edición de texto: no hay nada que copiar.
    pub fn copy(&self) -> Option<String> {
        None
    }

    /// Sin campos de texto enfocados.
    pub fn is_typing(&self) -> bool {
        false
    }

    /// Dibuja la vista completa en `size` DIPs.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        if self
            .last_refresh
            .is_none_or(|instant| instant.elapsed() >= REFRESH_INTERVAL)
        {
            self.refresh();
        }
        painter.clear(theme.window);
        self.draw_view(painter, theme, size, false)
    }

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera, tarjetas de vidrio
    /// y filas compactas (máximo [`EMBED_MAX_ROWS`] apps visibles sin scroll).
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        if self
            .last_refresh
            .is_none_or(|instant| instant.elapsed() >= REFRESH_INTERVAL)
        {
            self.refresh();
        }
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
                "\u{E916}",
                &tr("screentime.title", "Tiempo de pantalla"),
                &tr("screentime.subtitle", "Uso del equipo por aplicación"),
                width,
            )?;
        }

        let margin = if embedded { EMBED_PAD } else { 24.0 };
        let inner_w = (width - margin * 2.0).max(0.0);
        if inner_w < 200.0 || height < if embedded { 120.0 } else { 300.0 } {
            return Ok(());
        }

        // Selector de día: hoy y los seis anteriores.
        let chips_y = if embedded { EMBED_TOP } else { 84.0 };
        let chips_h = if embedded { EMBED_CHIPS_H } else { 32.0 };
        let chip_gap = if embedded { 6.0 } else { 8.0 };
        let chip_size = if embedded { 11.5 } else { 12.5 };
        let chip_w = ((inner_w - chip_gap * (DAYS as f32 - 1.0)) / DAYS as f32).max(0.0);
        for offset in 0..DAYS {
            let rect = Rect::new(
                margin + offset as f32 * (chip_w + chip_gap),
                chips_y,
                chip_w,
                chips_h,
            );
            let active = offset == self.offset;
            let color = if active { theme.on_accent } else { theme.muted };
            if active {
                painter.rounded_rect(rect, chips_h / 2.0, theme.accent)?;
            } else if embedded {
                glass_card(painter, theme, rect, chips_h / 2.0)?;
            } else {
                painter.rounded_rect(rect, chips_h / 2.0, theme.card)?;
            }
            let label = ellipsize(
                painter,
                &day_label(self.today, offset),
                chip_size,
                600,
                chip_w - 8.0,
            );
            painter.text(
                &label,
                rect,
                TextStyle::new(chip_size, 600, color, Align::Center),
            )?;
            self.hits.add_painted(painter, DAY, rect, u64::from(offset));
        }

        // Tarjeta de resumen: tiempo activo e inactivo del día seleccionado.
        let summary_gap = if embedded { 8.0 } else { 14.0 };
        let summary_top = chips_y + chips_h + summary_gap;
        let summary_h = if embedded { EMBED_SUMMARY_H } else { 96.0 };
        let summary = Rect::new(margin, summary_top, inner_w, summary_h);
        if embedded {
            glass_card(painter, theme, summary, 14.0)?;
            let left_w = (summary.w * 0.55).max(0.0);
            painter.text(
                &tr("screentime.total_label", "Tiempo activo"),
                Rect::new(summary.x + 16.0, summary.y + 7.0, left_w, 14.0),
                TextStyle::new(10.5, 500, theme.muted, Align::Left),
            )?;
            painter.text(
                &human_duration(self.view.total_secs as f64),
                Rect::new(summary.x + 16.0, summary.y + 20.0, left_w, 34.0),
                TextStyle::new(24.0, 700, theme.text, Align::Left),
            )?;
            let idle_w = 140.0_f32.min(summary.w * 0.35);
            painter.rounded_rect(
                Rect::new(
                    summary.x + summary.w - idle_w - 18.0,
                    summary.y + 14.0,
                    1.0,
                    (summary.h - 28.0).max(0.0),
                ),
                0.5,
                theme.line,
            )?;
            let idle_rect = Rect::new(
                summary.x + summary.w - idle_w - 14.0,
                summary.y + 7.0,
                idle_w,
                14.0,
            );
            painter.text(
                &tr("screentime.idle_label", "Inactivo"),
                idle_rect,
                TextStyle::new(10.5, 500, theme.muted, Align::Right),
            )?;
            painter.text(
                &human_duration(self.view.idle_secs as f64),
                Rect::new(idle_rect.x, summary.y + 22.0, idle_rect.w, 26.0),
                TextStyle::new(17.0, 600, theme.text, Align::Right),
            )?;
        } else {
            painter.rounded_rect(summary, 16.0, theme.card)?;
            painter.text(
                &tr("screentime.total_label", "Tiempo activo"),
                Rect::new(summary.x + 22.0, summary.y + 14.0, summary.w - 44.0, 18.0),
                TextStyle::new(12.0, 500, theme.muted, Align::Left),
            )?;
            painter.text(
                &human_duration(self.view.total_secs as f64),
                Rect::new(summary.x + 22.0, summary.y + 36.0, summary.w - 44.0, 46.0),
                TextStyle::new(30.0, 700, theme.text, Align::Left),
            )?;
            let idle_w = 220.0_f32.min(summary.w * 0.4);
            if summary.w > 420.0 {
                painter.rounded_rect(
                    Rect::new(
                        summary.x + summary.w - idle_w - 30.0,
                        summary.y + 18.0,
                        1.0,
                        summary.h - 36.0,
                    ),
                    0.5,
                    theme.line,
                )?;
            }
            let idle_rect = Rect::new(
                summary.x + summary.w - idle_w - 4.0,
                summary.y + 14.0,
                idle_w - 18.0,
                18.0,
            );
            painter.text(
                &tr("screentime.idle_label", "Inactivo"),
                idle_rect,
                TextStyle::new(12.0, 500, theme.muted, Align::Right),
            )?;
            painter.text(
                &human_duration(self.view.idle_secs as f64),
                Rect::new(idle_rect.x, summary.y + 38.0, idle_rect.w, 36.0),
                TextStyle::new(21.0, 600, theme.text, Align::Right),
            )?;
        }

        // Tarjeta de aplicaciones ordenadas por tiempo con barras de color por app.
        let apps_gap = if embedded { 8.0 } else { 14.0 };
        let apps_top = summary_top + summary_h + apps_gap;
        let apps_h = height - apps_top - if embedded { EMBED_BOTTOM } else { 24.0 };
        if apps_h < if embedded { 34.0 } else { 70.0 } {
            return Ok(());
        }
        let apps = Rect::new(margin, apps_top, inner_w, apps_h);
        if embedded {
            glass_card(painter, theme, apps, 14.0)?;
            painter.text(
                &tr("screentime.apps_title", "Aplicaciones"),
                Rect::new(apps.x + 14.0, apps.y + 7.0, apps.w - 28.0, 16.0),
                TextStyle::new(11.5, 600, theme.text, Align::Left),
            )?;
        } else {
            painter.rounded_rect(apps, 16.0, theme.card)?;
            painter.text(
                &tr("screentime.apps_title", "Aplicaciones"),
                Rect::new(apps.x + 20.0, apps.y + 10.0, apps.w - 40.0, 24.0),
                TextStyle::new(13.5, 600, theme.text, Align::Left),
            )?;
        }
        let pad_x = if embedded { 14.0 } else { 20.0 };
        let rows_top = apps.y + if embedded { 26.0 } else { 40.0 };
        let rows_bottom = apps.y + apps.h - if embedded { 6.0 } else { 10.0 };
        let available_h = (rows_bottom - rows_top).max(0.0);
        let row_h = if embedded { EMBED_ROW_H } else { 38.0 };
        let cap = if embedded { EMBED_MAX_ROWS } else { usize::MAX };
        let max_rows = ((available_h / row_h).floor() as usize).min(cap);
        if self.view.apps.is_empty() {
            let empty = tr("screentime.empty", "Sin datos todavía");
            painter.text(
                &empty,
                Rect::new(
                    apps.x + pad_x,
                    rows_top,
                    apps.w - pad_x * 2.0,
                    available_h.max(row_h),
                ),
                TextStyle::new(
                    if embedded { 12.0 } else { 13.0 },
                    400,
                    theme.muted,
                    Align::Center,
                ),
            )?;
            return Ok(());
        }

        let max_secs = self.view.max_secs();
        let name_w = if embedded {
            (apps.w * 0.3).clamp(90.0, 180.0)
        } else {
            (apps.w * 0.3).clamp(110.0, 240.0)
        };
        let time_w = if embedded { 70.0 } else { 96.0 };
        let name_size = if embedded { 12.0 } else { 13.0 };
        let name_weight = if embedded { 600 } else { 500 };
        let bar_h = if embedded { 4.0 } else { 8.0 };
        let bar_gap = if embedded { 10.0 } else { 16.0 };
        let bar_x = apps.x + pad_x + name_w + bar_gap;
        let bar_right = apps.x + apps.w - pad_x - time_w - if embedded { 10.0 } else { 14.0 };
        let bar_w = (bar_right - bar_x).max(0.0);
        for (index, (app, secs)) in self.view.apps.iter().take(max_rows).enumerate() {
            let row = Rect::new(
                apps.x + pad_x,
                rows_top + index as f32 * row_h,
                apps.w - pad_x * 2.0,
                row_h,
            );
            let name = ellipsize(
                painter,
                &display_app_name(app),
                name_size,
                name_weight,
                name_w,
            );
            painter.text(
                &name,
                Rect::new(row.x, row.y, name_w, row_h),
                TextStyle::new(name_size, name_weight, theme.text, Align::Left),
            )?;
            let fraction = bar_fraction(*secs, max_secs);
            let bar_y = row.y + (row_h - bar_h) / 2.0;
            if bar_w > 0.0 {
                let track_color = if embedded {
                    theme.track.with_alpha(96)
                } else {
                    theme.track
                };
                painter.rounded_rect(
                    Rect::new(bar_x, bar_y, bar_w, bar_h),
                    bar_h / 2.0,
                    track_color,
                )?;
                let fill_w = bar_w * fraction;
                if fill_w > 0.5 {
                    let fill_color = if embedded {
                        app_color(index, theme).with_alpha(204)
                    } else {
                        app_color(index, theme)
                    };
                    painter.rounded_rect(
                        Rect::new(bar_x, bar_y, fill_w.max(bar_h.min(bar_w)).min(bar_w), bar_h),
                        bar_h / 2.0,
                        fill_color,
                    )?;
                }
            }
            painter.text(
                &human_duration(*secs as f64),
                Rect::new(row.x + row.w - time_w, row.y, time_w, row_h),
                TextStyle::new(
                    if embedded { 11.0 } else { 12.5 },
                    if embedded { 600 } else { 500 },
                    if embedded { theme.text } else { theme.muted },
                    Align::Right,
                ),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sampler::{Sample, Sampler};
    use crate::tracker::{DEFAULT_IDLE_THRESHOLD_SECS, Tracker};

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("fecha valida")
    }

    struct IdleSampler;

    impl Sampler for IdleSampler {
        fn sample(&self) -> Sample {
            Sample {
                app: None,
                idle_secs: 0,
            }
        }
    }

    #[test]
    fn vista_ordenada_y_limitada_a_diez_apps() {
        let today = day(2026, 12, 24);
        let yesterday = day(2026, 12, 23);
        let mut tracker = Tracker::new(yesterday, true);
        let at_yesterday = yesterday.and_hms_opt(18, 0, 0).expect("hora valida");
        tracker.record(
            at_yesterday,
            Some("chrome.exe"),
            120,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at_yesterday,
            Some("Code.EXE"),
            300,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at_yesterday,
            Some("chrome"),
            30,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // Inactivo: no suma a ninguna app.
        tracker.record(
            at_yesterday,
            Some("chrome"),
            45,
            120,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.roll_to(today);
        let at_today = today.and_hms_opt(10, 0, 0).expect("hora valida");
        for index in 0..12u64 {
            let app = format!("app{index:02}");
            tracker.record(
                at_today,
                Some(&app),
                10 + index,
                0,
                DEFAULT_IDLE_THRESHOLD_SECS,
            );
        }
        tracker.record(
            at_today,
            Some("chrome"),
            500,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );

        let today_view = DayView::from_summary(tracker.summary(today).as_ref());
        assert_eq!(today_view.apps.len(), 10, "como maximo diez aplicaciones");
        assert_eq!(today_view.apps[0], ("chrome".to_string(), 500));
        assert_eq!(today_view.apps[1], ("app11".to_string(), 21));
        assert_eq!(today_view.apps[9], ("app03".to_string(), 13));
        assert_eq!(today_view.total_secs, 500 + (10..22).sum::<u64>());
        assert_eq!(today_view.idle_secs, 0);
        assert!(!today_view.is_empty());
        assert_eq!(today_view.max_secs(), 500);

        let yesterday_view = DayView::from_summary(tracker.summary(yesterday).as_ref());
        assert_eq!(
            yesterday_view.apps,
            vec![("code".to_string(), 300), ("chrome".to_string(), 150)]
        );
        assert_eq!(yesterday_view.total_secs, 450);
        assert_eq!(yesterday_view.idle_secs, 45);

        // Un día sin datos deja la vista vacía.
        let empty_view = DayView::from_summary(tracker.summary(day(2026, 12, 20)).as_ref());
        assert!(empty_view.is_empty());
        assert!(empty_view.apps.is_empty());
        assert_eq!(empty_view.max_secs(), 0);
    }

    #[test]
    fn fechas_etiquetas_y_nombres() {
        let today = day(2026, 12, 24);
        assert_eq!(day_date(today, 0), today);
        assert_eq!(day_date(today, 1), day(2026, 12, 23));
        assert_eq!(day_date(today, 6), day(2026, 12, 18));
        assert_eq!(day_date(today, 99), day(2026, 12, 18));
        assert_eq!(day_date(day(2026, 1, 2), 2), day(2025, 12, 31));
        assert_eq!(day_label(today, 0), tr("screentime.today", "Hoy"));
        assert_eq!(day_label(today, 1), "23/12");
        assert_eq!(day_label(today, 6), "18/12");
        assert_eq!(day_label(day(2026, 1, 2), 2), "31/12");

        assert_eq!(display_app_name("chrome"), "Chrome");
        assert_eq!(display_app_name("vscode"), "Vscode");
        assert_eq!(display_app_name("Çedilla"), "Çedilla");
        assert_eq!(
            display_app_name("  "),
            tr("screentime.unknown_app", "Desconocida")
        );
    }

    #[test]
    fn fraccion_de_barra() {
        assert_eq!(bar_fraction(0, 0), 0.0);
        assert_eq!(bar_fraction(60, 0), 0.0);
        assert_eq!(bar_fraction(60, 120), 0.5);
        assert_eq!(bar_fraction(120, 120), 1.0);
        assert_eq!(bar_fraction(200, 120), 1.0);
    }

    #[test]
    fn paleta_de_barras_rota_por_app() {
        let dark = Theme::dark();
        let light = Theme::light();
        assert_eq!(app_color(0, &dark), APP_COLORS_DARK[0]);
        assert_eq!(app_color(5, &dark), APP_COLORS_DARK[5]);
        assert_eq!(app_color(6, &dark), APP_COLORS_DARK[0]);
        assert_eq!(app_color(7, &light), APP_COLORS_LIGHT[1]);
    }

    #[test]
    fn panel_comparte_y_devuelve_el_servicio() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ScreenTimeService>();

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-screentime-panel-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let service = Arc::new(ScreenTimeService::with_sampler(
            dir.join("screentime.json"),
            true,
            Box::new(IdleSampler),
            Duration::from_millis(50),
            Duration::from_millis(50),
        ));
        assert_eq!(Arc::strong_count(&service), 1);
        let mut panel = ScreenTimePanel::new(Arc::clone(&service));
        assert_eq!(Arc::strong_count(&service), 2);
        assert_eq!(panel.selected_offset(), 0);
        assert!(panel.view().is_empty());
        panel.select_day(99);
        assert_eq!(panel.selected_offset(), DAYS - 1);
        panel.select_day(0);
        assert!(panel.wants_ticks());
        assert!(!panel.is_typing());
        panel.tick();
        assert!(!panel.key(0x41, false, false));
        assert!(!panel.char_input('a'));
        assert!(!panel.wheel(-120));
        assert!(!panel.paste("x"));
        assert_eq!(panel.copy(), None);
        assert_eq!(panel.click(5.0, 5.0), None);
        let returned = panel.into_service();
        assert_eq!(Arc::strong_count(&service), 2);
        drop(returned);
        assert_eq!(Arc::strong_count(&service), 1);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

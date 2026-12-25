//! Panel de Tiempo de pantalla: resumen diario, selector de días y lista desplazable
//! de aplicaciones con tiempo, barra proporcional y porcentaje.
//!
//! Semántica visible: el total grande es tiempo activo real; el tiempo de cada app
//! suma el intervalo completo si la app estuvo activa (primer plano o audio en segundo
//! plano). Si dos apps coinciden, ambas suman y la suma por app puede superar al total.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate};
use dux_ui::list::{ListState, visible_range};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::{Result, Theme, glass_card};

use crate::icons::AppIcons;
use crate::service::ScreenTimeService;
use crate::tracker::DayUsage;

/// Días que ofrece el selector: hoy y los seis anteriores.
pub const DAYS: u32 = 7;
/// Cada cuánto se vuelve a consultar el resumen del servicio.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(5);

/// Id de región de cada chip de día; `extra` es el desplazamiento (0 = hoy, hasta 6).
pub const DAY: &str = "screentime.day";

// Modo embebido dentro de la isla: margen lateral 14, resumen compacto y lista con scroll.
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 2.0;
const EMBED_CHIPS_H: f32 = 26.0;
const EMBED_CHIPS_GAP: f32 = 6.0;
const EMBED_SUMMARY_H: f32 = 60.0;
const EMBED_ROW_H: f32 = 28.0;
const WINDOW_CHIPS_Y: f32 = 84.0;
const WINDOW_CHIPS_H: f32 = 32.0;
const WINDOW_SUMMARY_H: f32 = 116.0;
const WINDOW_ROW_H: f32 = 42.0;

/// Espacio reservado a la derecha de la lista cuando hay barra de scroll.
const SCROLLBAR_SPACE: f32 = 8.0;
const THUMB_WIDTH: f32 = 4.0;
const THUMB_MIN: f32 = 22.0;
/// Número de aplicaciones con color propio en la barra apilada del resumen.
const STACKED_TOP: usize = 5;

/// Paleta pastel de acentos por app para el tema oscuro (10 colores).
const APP_COLORS_DARK: [Rgba; 10] = [
    Rgba(125, 211, 252, 255),
    Rgba(134, 239, 172, 255),
    Rgba(253, 230, 138, 255),
    Rgba(196, 181, 253, 255),
    Rgba(249, 168, 212, 255),
    Rgba(252, 211, 77, 255),
    Rgba(147, 197, 253, 255),
    Rgba(216, 180, 254, 255),
    Rgba(165, 243, 252, 255),
    Rgba(253, 186, 116, 255),
];

/// Variantes oscurecidas de la paleta de apps para el tema claro.
const APP_COLORS_LIGHT: [Rgba; 10] = [
    Rgba(2, 132, 199, 255),
    Rgba(22, 163, 74, 255),
    Rgba(161, 98, 7, 255),
    Rgba(124, 58, 237, 255),
    Rgba(190, 24, 93, 255),
    Rgba(180, 83, 9, 255),
    Rgba(37, 99, 235, 255),
    Rgba(126, 34, 206, 255),
    Rgba(14, 116, 144, 255),
    Rgba(194, 65, 12, 255),
];

/// Color de acento pastel de la app en la posición `index` del ranking (rota por la paleta).
/// Las diez primeras apps del día tienen colores distintos entre sí y coinciden con su
/// segmento de la barra apilada del resumen.
fn app_color(index: usize, theme: &Theme) -> Rgba {
    let palette = if theme.is_light {
        &APP_COLORS_LIGHT
    } else {
        &APP_COLORS_DARK
    };
    palette[index % palette.len()]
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

/// Última geometría de la lista de aplicaciones (la usa la rueda entre repintados).
#[derive(Clone, Copy, Debug, Default)]
struct ListLayout {
    /// Área visible de filas en coordenadas del panel.
    rows: Rect,
    row_h: f32,
    overflow: bool,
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
    let sub = ellipsize(painter, subtitle, 12.5, 400, text_w);
    painter.text(
        &sub,
        Rect::new(74.0, 48.0, text_w, 18.0),
        TextStyle::new(12.5, 400, theme.muted, Align::Left),
    )?;
    Ok(())
}

/// Resumen ya preparado para pintar un día.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DayView {
    /// Tiempo activo real (reloj) del día.
    pub total_secs: u64,
    /// Segundos con el usuario inactivo.
    pub idle_secs: u64,
    /// Todas las aplicaciones del día ordenadas de mayor a menor uso.
    pub apps: Vec<(String, u64)>,
}

impl DayView {
    /// Construye la vista desde el resumen de un día (`None` = día sin datos).
    pub fn from_summary(summary: Option<&DayUsage>) -> Self {
        match summary {
            Some(summary) => Self {
                total_secs: summary.total_secs(),
                idle_secs: summary.idle_secs,
                apps: summary.top(usize::MAX),
            },
            None => Self::default(),
        }
    }

    /// Verdadero si el día no tiene uso activo, inactividad ni aplicaciones.
    pub fn is_empty(&self) -> bool {
        self.total_secs == 0 && self.idle_secs == 0 && self.apps.is_empty()
    }

    /// Segundos de la aplicación con más uso (0 si no hay aplicaciones).
    pub fn max_secs(&self) -> u64 {
        self.apps.iter().map(|(_, secs)| *secs).max().unwrap_or(0)
    }

    /// Suma de los segundos de todas las apps (puede superar a `total_secs` por solapes).
    pub fn usage_total_secs(&self) -> u64 {
        self.apps
            .iter()
            .map(|(_, secs)| *secs)
            .fold(0u64, u64::saturating_add)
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

/// Etiqueta textual del chip de día: "Hoy" para el actual y "dd/mm" para los anteriores.
pub fn day_label(today: NaiveDate, offset: u32) -> String {
    if offset == 0 {
        return tr("screentime.today", "Hoy");
    }
    let day = day_date(today, offset);
    format!("{:02}/{:02}", day.day(), day.month())
}

fn weekday_short(day: NaiveDate) -> String {
    const FALLBACK: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
    let index = day.weekday().num_days_from_monday() as usize;
    tr(
        &format!("date.weekday.{}", index),
        FALLBACK[index.min(FALLBACK.len() - 1)],
    )
}

fn month_short(day: NaiveDate) -> String {
    const FALLBACK: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ];
    let index = (day.month().clamp(1, 12) - 1) as usize;
    tr(
        &format!("date.month.{}", index + 1),
        FALLBACK[index.min(FALLBACK.len() - 1)],
    )
}

/// Etiqueta visible del chip: "Hoy" o "jue 24".
fn day_chip_label(today: NaiveDate, offset: u32) -> String {
    if offset == 0 {
        return tr("screentime.today", "Hoy");
    }
    let day = day_date(today, offset);
    format!("{} {}", weekday_short(day), day.day())
}

/// Subtítulo con el día seleccionado, por ejemplo "Hoy · vie 25 dic" o "jue 24 dic".
fn day_subtitle(today: NaiveDate, offset: u32) -> String {
    let day = day_date(today, offset);
    let date = format!("{} {} {}", weekday_short(day), day.day(), month_short(day));
    if offset == 0 {
        format!("{} · {}", tr("screentime.today", "Hoy"), date)
    } else if day.year() != today.year() {
        format!("{date} {}", day.year())
    } else {
        date
    }
}

/// Nombre visible de una clave de aplicación (la clave está en minúsculas y sin `.exe`).
pub fn display_app_name(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return tr("screentime.unknown_app", "Desconocida");
    }
    let lowered = trimmed.to_lowercase();
    if let Some(name) = known_app_name(&lowered) {
        return name;
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => tr("screentime.unknown_app", "Desconocida"),
    }
}

/// Nombres amigables de apps conocidas (marcas sin traducir y apps del sistema con clave).
fn known_app_name(key: &str) -> Option<String> {
    let brand = match key {
        "spotify" => "Spotify",
        "chrome" | "google chrome" => "Google Chrome",
        "msedge" | "microsoft edge" => "Microsoft Edge",
        "firefox" => "Mozilla Firefox",
        "brave" => "Brave",
        "opera" => "Opera",
        "vivaldi" => "Vivaldi",
        "code" => "Visual Studio Code",
        "code - insiders" => "Visual Studio Code Insiders",
        "discord" => "Discord",
        "steam" => "Steam",
        "telegram" => "Telegram",
        "whatsapp" => "WhatsApp",
        "zoom" => "Zoom",
        "vlc" => "VLC",
        "obs64" | "obs32" => "OBS Studio",
        "windowsterminal" | "wt" => "Windows Terminal",
        "explorer" => return Some(tr("screentime.app.explorer", "Explorador de archivos")),
        "notepad" => return Some(tr("screentime.app.notepad", "Bloc de notas")),
        "calculator" | "calc" => {
            return Some(tr("screentime.app.calculator", "Calculadora"));
        }
        "systemsettings" | "settings" => {
            return Some(tr("screentime.app.settings", "Configuración"));
        }
        "cmd" => return Some(tr("screentime.app.cmd", "Símbolo del sistema")),
        "taskmgr" => {
            return Some(tr("screentime.app.taskmgr", "Administrador de tareas"));
        }
        "microsoft.zunemusic" | "music.ui" => {
            return Some(tr("screentime.app.media_player", "Reproductor multimedia"));
        }
        _ => return None,
    };
    Some(brand.to_string())
}

/// Duración compacta para el panel. En español: "2 h 15 min", "45 min", "30 s";
/// en inglés: "2h 15m", "45m", "30s". Cero se muestra como "0 min" / "0m".
pub fn format_duration_in(seconds: u64, english: bool) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        if minutes > 0 {
            if english {
                format!("{hours}h {minutes}m")
            } else {
                format!("{hours} h {minutes} min")
            }
        } else if english {
            format!("{hours}h")
        } else {
            format!("{hours} h")
        }
    } else if minutes > 0 {
        if english {
            format!("{minutes}m")
        } else {
            format!("{minutes} min")
        }
    } else if seconds > 0 {
        if english {
            format!("{seconds}s")
        } else {
            format!("{seconds} s")
        }
    } else if english {
        "0m".to_string()
    } else {
        "0 min".to_string()
    }
}

/// Duración compacta en el idioma activo de la interfaz.
pub fn format_duration(seconds: u64) -> String {
    format_duration_in(seconds, dux_core::i18n::language() == "en")
}

/// Porcentaje redondeado `0..=100` de una app respecto a la suma de tiempo por app.
pub fn app_percent(seconds: u64, apps_total: u64) -> u32 {
    if apps_total == 0 || seconds == 0 {
        return 0;
    }
    let pct = (u128::from(seconds) * 100 + u128::from(apps_total) / 2) / u128::from(apps_total);
    pct.min(100) as u32
}

fn format_percent(seconds: u64, apps_total: u64) -> String {
    if seconds == 0 || apps_total == 0 {
        return "0%".to_string();
    }
    let pct = app_percent(seconds, apps_total);
    if pct == 0 {
        "<1%".to_string()
    } else {
        format!("{pct}%")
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
    list: ListState,
    layout: ListLayout,
    hover_day: Option<u32>,
    hover_row: Option<usize>,
    icons: AppIcons,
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
            list: ListState::new(),
            layout: ListLayout::default(),
            hover_day: None,
            hover_row: None,
            icons: AppIcons::default(),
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

    /// Desplazamiento vertical actual de la lista de aplicaciones en DIPs.
    pub fn scroll_offset(&self) -> f32 {
        self.list.scroll
    }

    /// Desplazamiento máximo útil de la lista con la última geometría dibujada.
    pub fn scroll_max(&self) -> f32 {
        if self.layout.row_h <= 0.0 || self.layout.rows.h <= 0.0 {
            return 0.0;
        }
        ListState::max_scroll(self.layout.row_h, self.view.apps.len(), self.layout.rows.h)
    }

    /// Posición `0..=1` de la barra de scroll (0 arriba, 1 al final; 0 si no hay desbordamiento).
    pub fn scroll_fraction(&self) -> f32 {
        let max = self.scroll_max();
        if max <= 0.0 {
            0.0
        } else {
            (self.list.scroll / max).clamp(0.0, 1.0)
        }
    }

    /// Ruta del archivo de caché de rutas de iconos (junto a `screentime.json`).
    fn icons_file(&self) -> PathBuf {
        self.service
            .data_path()
            .with_file_name("screentime_icons.json")
    }

    fn clamp_scroll(&mut self) {
        let max = self.scroll_max();
        self.list.scroll = if self.list.scroll.is_finite() {
            self.list.scroll.clamp(0.0, max)
        } else {
            0.0
        };
    }

    /// Reconsulta el resumen del día seleccionado en el servicio.
    pub fn refresh(&mut self) {
        self.today = Local::now().date_naive();
        let day = day_date(self.today, self.offset);
        self.view = DayView::from_summary(self.service.summary(day).as_ref());
        let file = self.icons_file();
        self.icons.scan(&file, &self.view.apps);
        self.clamp_scroll();
        self.last_refresh = Some(Instant::now());
    }

    /// Selecciona un día por desplazamiento respecto a hoy y refresca el resumen.
    pub fn select_day(&mut self, offset: u32) {
        let offset = offset.min(DAYS - 1);
        if offset != self.offset {
            self.list.scroll = 0.0;
            self.hover_row = None;
        }
        self.offset = offset;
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

    /// Actualiza el hover de chips y filas con la posición del puntero en coordenadas del panel.
    /// La aplicación aún no reenvía el movimiento a este panel; queda listo para cuando lo haga.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let day = self
            .hits
            .hit(x, y)
            .and_then(|hit| (hit.id == DAY).then_some(hit.extra as u32));
        let row = if self.layout.rows.contains(x, y) && self.layout.row_h > 0.0 {
            let rel = y - self.layout.rows.y + self.list.scroll;
            if rel < 0.0 {
                None
            } else {
                let index = (rel / self.layout.row_h).floor() as usize;
                (index < self.view.apps.len()).then_some(index)
            }
        } else {
            None
        };
        let changed = day != self.hover_day || row != self.hover_row;
        self.hover_day = day;
        self.hover_row = row;
        changed
    }

    /// Quita el resaltado al salir el puntero de la isla; devuelve si había algo resaltado.
    pub fn clear_hover(&mut self) -> bool {
        let changed = self.hover_day.is_some() || self.hover_row.is_some();
        self.hover_day = None;
        self.hover_row = None;
        changed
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

    /// Teclas de desplazamiento de la lista (flechas, Re Pág/Av Pág, Inicio/Fin).
    pub fn key(&mut self, vk: u32, _ctrl: bool, _shift: bool) -> bool {
        if !self.layout.overflow {
            return false;
        }
        let page = self.layout.rows.h.max(self.layout.row_h);
        match vk {
            0x26 => self.scroll_by(-self.layout.row_h),
            0x28 => self.scroll_by(self.layout.row_h),
            0x21 => self.scroll_by(-page),
            0x22 => self.scroll_by(page),
            0x24 => self.set_scroll(0.0),
            0x23 => self.set_scroll(f32::MAX),
            _ => false,
        }
    }

    /// Sin edición de texto: no inserta caracteres.
    pub fn char_input(&mut self, _ch: char) -> bool {
        false
    }

    /// Desplaza la lista con la rueda (convención Win32: delta positivo sube, negativo baja).
    /// Devuelve verdadero solo si el desplazamiento cambió.
    pub fn wheel(&mut self, delta: i32) -> bool {
        if !self.layout.overflow
            || self.layout.row_h <= 0.0
            || self.layout.rows.h <= 0.0
            || delta == 0
        {
            return false;
        }
        let before = self.list.scroll;
        self.list.wheel(
            delta,
            self.layout.row_h,
            self.view.apps.len(),
            self.layout.rows.h,
        );
        self.clamp_scroll();
        let changed = (self.list.scroll - before).abs() > f32::EPSILON;
        if changed {
            self.hover_row = None;
        }
        changed
    }

    fn scroll_by(&mut self, delta: f32) -> bool {
        let before = self.list.scroll;
        self.set_scroll(before + delta)
    }

    fn set_scroll(&mut self, target: f32) -> bool {
        let before = self.list.scroll;
        let max = self.scroll_max();
        let next = if target.is_finite() {
            target.clamp(0.0, max)
        } else {
            max
        };
        self.list.scroll = next;
        let changed = (next - before).abs() > f32::EPSILON;
        if changed {
            self.hover_row = None;
        }
        changed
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

    /// Dibuja la vista completa en `size` DIPs (modo ventana).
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

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera, tarjetas planas
    /// translúcidas y lista compacta con scroll.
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

    /// Estado desactivado: aviso claro sin textos técnicos, centrado en una tarjeta.
    fn draw_disabled(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
        embedded: bool,
    ) -> Result<()> {
        let (x, y, w, h) = if embedded {
            (
                EMBED_PAD,
                EMBED_TOP,
                (width - EMBED_PAD * 2.0).max(0.0),
                (height - EMBED_TOP - 4.0).max(0.0),
            )
        } else {
            (
                24.0,
                WINDOW_CHIPS_Y,
                (width - 48.0).max(0.0),
                (height - WINDOW_CHIPS_Y - 24.0).max(0.0),
            )
        };
        if w < 140.0 || h < 84.0 {
            return Ok(());
        }
        let card = Rect::new(x, y, w, h);
        if embedded {
            glass_card(painter, theme, card, 14.0, None)?;
        } else {
            painter.rounded_rect(card, 16.0, theme.card)?;
        }
        let icon_side = if embedded { 34.0 } else { 48.0 };
        let title = tr("screentime.disabled_title", "Registro desactivado");
        let body = tr(
            "screentime.disabled_body",
            "Activa «Tiempo de pantalla» en Ajustes para registrar tu actividad.",
        );
        let title_size = if embedded { 13.0 } else { 15.0 };
        let body_size = if embedded { 11.0 } else { 12.5 };
        let block_h = icon_side + 10.0 + 18.0 + 6.0 + 16.0;
        let mut cy = card.y + ((card.h - block_h) / 2.0).max(10.0);
        let icon_rect = Rect::new(
            card.x + (card.w - icon_side) / 2.0,
            cy,
            icon_side,
            icon_side,
        );
        painter.rounded_rect(icon_rect, icon_side * 0.3, theme.accent_soft)?;
        painter.icon(
            "\u{E916}",
            icon_rect,
            icon_side * 0.46,
            theme.accent,
            Align::Center,
        )?;
        cy += icon_side + 10.0;
        let inner_w = (card.w - 32.0).max(0.0);
        let title_text = ellipsize(painter, &title, title_size, 600, inner_w);
        painter.text(
            &title_text,
            Rect::new(card.x + 16.0, cy, inner_w, 18.0),
            TextStyle::new(title_size, 600, theme.text, Align::Center),
        )?;
        cy += 18.0 + 6.0;
        let body_text = ellipsize(painter, &body, body_size, 400, inner_w);
        painter.text(
            &body_text,
            Rect::new(card.x + 16.0, cy, inner_w, 16.0),
            TextStyle::new(body_size, 400, theme.muted, Align::Center),
        )?;
        Ok(())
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
        self.layout = ListLayout::default();

        if !embedded {
            let subtitle = day_subtitle(self.today, self.offset);
            draw_header(
                painter,
                theme,
                "\u{E916}",
                &tr("screentime.title", "Tiempo de pantalla"),
                &subtitle,
                width,
            )?;
        }

        if !self.service.is_enabled() {
            return self.draw_disabled(painter, theme, width, height, embedded);
        }

        let margin = if embedded { EMBED_PAD } else { 24.0 };
        let inner_w = (width - margin * 2.0).max(0.0);
        if inner_w < 200.0 || height < if embedded { 120.0 } else { 300.0 } {
            return Ok(());
        }

        // Fila de chips: hoy y los seis días anteriores, con activo y hover.
        let chips_y = if embedded { EMBED_TOP } else { WINDOW_CHIPS_Y };
        let chips_h = if embedded {
            EMBED_CHIPS_H
        } else {
            WINDOW_CHIPS_H
        };
        let chip_gap = if embedded { EMBED_CHIPS_GAP } else { 8.0 };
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
            let hovered = !active && self.hover_day == Some(offset);
            let radius = chips_h / 2.0;
            let (fill, stroke, color) = if active {
                (theme.accent, None, theme.on_accent)
            } else if hovered {
                (
                    if embedded {
                        theme.glass_hover
                    } else {
                        theme.track
                    },
                    Some(theme.muted_faint),
                    theme.text,
                )
            } else {
                (
                    if embedded { theme.glass } else { theme.card },
                    Some(theme.border),
                    theme.muted,
                )
            };
            painter.rounded_rect(rect, radius, fill)?;
            if let Some(stroke) = stroke {
                painter.round_rect_stroke(rect, radius, 1.0, stroke)?;
            }
            let label = ellipsize(
                painter,
                &day_chip_label(self.today, offset),
                chip_size,
                600,
                (chip_w - 8.0).max(0.0),
            );
            painter.text(
                &label,
                rect,
                TextStyle::new(chip_size, 600, color, Align::Center),
            )?;
            self.hits.add_painted(painter, DAY, rect, u64::from(offset));
        }

        // Tarjeta de resumen: total activo en grande, inactivo, nº de apps y barra apilada.
        let section_gap = if embedded { 8.0 } else { 14.0 };
        let summary_top = chips_y + chips_h + section_gap;
        let summary_h = if embedded {
            EMBED_SUMMARY_H
        } else {
            WINDOW_SUMMARY_H
        };
        let summary = Rect::new(margin, summary_top, inner_w, summary_h);
        if embedded {
            glass_card(painter, theme, summary, 14.0, None)?;
        } else {
            painter.rounded_rect(summary, 16.0, theme.card)?;
        }
        let pad_x = if embedded { 14.0 } else { 24.0 };
        let metric_col_w = if embedded { 72.0 } else { 112.0 };
        let metric_gap = if embedded { 6.0 } else { 10.0 };
        let metrics_w = metric_col_w * 2.0 + metric_gap;
        let big_w = (summary.w - pad_x * 2.0 - metrics_w - 8.0).max(0.0);

        let label_text = if embedded {
            format!(
                "{} · {}",
                tr("screentime.total_label", "Tiempo activo"),
                day_subtitle(self.today, self.offset)
            )
        } else {
            tr("screentime.total_label", "Tiempo activo")
        };
        let label_size = if embedded { 10.0 } else { 12.0 };
        let label_rect = Rect::new(
            summary.x + pad_x,
            summary.y + if embedded { 6.0 } else { 14.0 },
            big_w,
            if embedded { 12.0 } else { 16.0 },
        );
        let label = ellipsize(painter, &label_text, label_size, 500, big_w);
        painter.text(
            &label,
            label_rect,
            TextStyle::new(label_size, 500, theme.muted, Align::Left),
        )?;
        let total_text = format_duration(self.view.total_secs);
        let total_size = if embedded { 25.0 } else { 36.0 };
        let total_rect = Rect::new(
            summary.x + pad_x,
            summary.y + if embedded { 17.0 } else { 32.0 },
            big_w,
            if embedded { 34.0 } else { 46.0 },
        );
        let total_label = ellipsize(painter, &total_text, total_size, 700, big_w);
        painter.text(
            &total_label,
            total_rect,
            TextStyle::new(total_size, 700, theme.text, Align::Left),
        )?;

        // Métricas a la derecha: inactivo y número de aplicaciones.
        let metrics_x = summary.x + summary.w - pad_x - metrics_w;
        if !embedded {
            let sep = Rect::new(metrics_x - 12.0, summary.y + 24.0, 1.0, 48.0);
            painter.rounded_rect(sep, 0.5, theme.line)?;
        }
        let metric_label_size = if embedded { 9.5 } else { 11.5 };
        let metric_value_size = if embedded { 13.5 } else { 20.0 };
        let metric_label_y = summary.y + if embedded { 10.0 } else { 24.0 };
        let metric_value_y = summary.y + if embedded { 22.0 } else { 44.0 };
        let metric_value_h = if embedded { 22.0 } else { 30.0 };
        let idle_value = format_duration(self.view.idle_secs);
        let apps_value = self.view.apps.len().to_string();
        let metrics = [
            (tr("screentime.idle_label", "Inactivo"), idle_value),
            (tr("screentime.apps_title", "Aplicaciones"), apps_value),
        ];
        for (index, (name, value)) in metrics.iter().enumerate() {
            let col_x = metrics_x + index as f32 * (metric_col_w + metric_gap);
            let name_text = ellipsize(painter, name, metric_label_size, 500, metric_col_w);
            painter.text(
                &name_text,
                Rect::new(col_x, metric_label_y, metric_col_w, 12.0),
                TextStyle::new(metric_label_size, 500, theme.muted, Align::Right),
            )?;
            let value_text = ellipsize(painter, value, metric_value_size, 600, metric_col_w);
            painter.text(
                &value_text,
                Rect::new(col_x, metric_value_y, metric_col_w, metric_value_h),
                TextStyle::new(metric_value_size, 600, theme.text, Align::Right),
            )?;
        }

        // Barra apilada: reparto del tiempo por app (top 5 con color y resto atenuado).
        let bar_rect = if embedded {
            Rect::new(
                summary.x + pad_x,
                summary.y + summary.h - 12.0,
                summary.w - pad_x * 2.0,
                3.0,
            )
        } else {
            Rect::new(
                summary.x + pad_x,
                summary.y + summary.h - 22.0,
                summary.w - pad_x * 2.0,
                6.0,
            )
        };
        let track_color = if embedded {
            theme.track.with_alpha(80)
        } else {
            theme.track
        };
        painter.rounded_rect(bar_rect, bar_rect.h / 2.0, track_color)?;
        let apps_total = self.view.usage_total_secs();
        if apps_total > 0 && bar_rect.w > 2.0 {
            let mut segments: Vec<(Rgba, u64)> = self
                .view
                .apps
                .iter()
                .take(STACKED_TOP)
                .enumerate()
                .map(|(index, (_, secs))| (app_color(index, theme), *secs))
                .collect();
            let rest: u64 = self
                .view
                .apps
                .iter()
                .skip(STACKED_TOP)
                .map(|(_, secs)| *secs)
                .fold(0u64, u64::saturating_add);
            if rest > 0 {
                segments.push((theme.muted_faint, rest));
            }
            let mut x = bar_rect.x;
            let end = bar_rect.x + bar_rect.w;
            for (color, secs) in segments {
                if x >= end {
                    break;
                }
                let frac = secs as f32 / apps_total as f32;
                let width = (bar_rect.w * frac).min(end - x);
                if width > 0.5 {
                    let fill = if embedded {
                        color.with_alpha(230)
                    } else {
                        color
                    };
                    painter.rounded_rect(
                        Rect::new(x, bar_rect.y, width, bar_rect.h),
                        bar_rect.h / 2.0,
                        fill,
                    )?;
                    x += width;
                }
            }
        }

        // Tarjeta de aplicaciones con lista virtualizada, scroll y nota de semántica.
        let apps_top = summary_top + summary_h + section_gap;
        let apps_bottom = height - if embedded { 4.0 } else { 24.0 };
        let apps_h = apps_bottom - apps_top;
        if apps_h < if embedded { 54.0 } else { 90.0 } {
            return Ok(());
        }
        let apps = Rect::new(margin, apps_top, inner_w, apps_h);
        if embedded {
            glass_card(painter, theme, apps, 14.0, None)?;
        } else {
            painter.rounded_rect(apps, 16.0, theme.card)?;
        }
        let card_pad = if embedded { 14.0 } else { 20.0 };
        let title_size = if embedded { 11.5 } else { 13.5 };
        let title_top = if embedded { 5.0 } else { 10.0 };
        let title_h = if embedded { 16.0 } else { 22.0 };
        let count_text = tr("screentime.apps_count", "{n} apps")
            .replace("{n}", &self.view.apps.len().to_string());
        let count_size = if embedded { 10.0 } else { 11.5 };
        let max_count_w = (apps.w * 0.35).max(0.0);
        let count_w = painter
            .measure_text(&count_text, count_size, 500)
            .min(max_count_w);
        let title_w = (apps.w - card_pad * 2.0 - count_w - 8.0).max(0.0);
        let title_text = ellipsize(
            painter,
            &tr("screentime.apps_title", "Aplicaciones"),
            title_size,
            600,
            title_w,
        );
        painter.text(
            &title_text,
            Rect::new(apps.x + card_pad, apps.y + title_top, title_w, title_h),
            TextStyle::new(title_size, 600, theme.text, Align::Left),
        )?;
        if !self.view.apps.is_empty() && count_w > 0.0 {
            let count_label = ellipsize(painter, &count_text, count_size, 500, count_w);
            painter.text(
                &count_label,
                Rect::new(
                    apps.x + apps.w - card_pad - count_w,
                    apps.y + title_top,
                    count_w,
                    title_h,
                ),
                TextStyle::new(count_size, 500, theme.muted, Align::Right),
            )?;
        }

        let rows_top = apps.y + if embedded { 25.0 } else { 38.0 };
        // Nota de semántica al pie de la tarjeta, con margen inferior para no rozar el borde.
        let footer_size = if embedded { 9.0 } else { 10.5 };
        let footer_rect = if embedded {
            Rect::new(
                apps.x + card_pad,
                apps.y + apps.h - 15.0,
                apps.w - card_pad * 2.0,
                12.0,
            )
        } else {
            Rect::new(
                apps.x + card_pad,
                apps.y + apps.h - 26.0,
                apps.w - card_pad * 2.0,
                16.0,
            )
        };
        let footer_text = tr(
            "screentime.parallel_note",
            "Tiempo por app: si dos apps coinciden, ambas suman.",
        );
        let footer_label = ellipsize(painter, &footer_text, footer_size, 400, footer_rect.w);
        painter.text(
            &footer_label,
            footer_rect,
            TextStyle::new(footer_size, 400, theme.muted, Align::Left),
        )?;
        let rows_bottom = footer_rect.y - if embedded { 3.0 } else { 4.0 };
        let rows_width = (apps.w - card_pad * 2.0).max(0.0);
        let available_h = (rows_bottom - rows_top).max(0.0);
        let content_rect = Rect::new(apps.x + card_pad, rows_top, rows_width, available_h);

        // Estado vacío cuidado: icono, título según el día y explicación breve.
        if self.view.apps.is_empty() {
            let area = content_rect;
            if area.h < 20.0 || area.w < 80.0 {
                return Ok(());
            }
            let title_text = if self.offset == 0 {
                tr("screentime.empty_title", "Aún no hay actividad hoy")
            } else {
                tr("screentime.empty_day_title", "Sin actividad este día")
            };
            let hint_text = tr(
                "screentime.empty_hint",
                "Lo que uses aparecerá aquí en unos minutos.",
            );
            let title_size = if embedded { 12.0 } else { 14.0 };
            let hint_size = if embedded { 10.5 } else { 12.0 };
            let icon_side = if embedded { 30.0 } else { 46.0 };
            let with_icon = area.h >= icon_side + 8.0 + 16.0 + 4.0 + 14.0;
            let text_h = if with_icon {
                icon_side + 8.0 + 16.0 + 4.0 + 14.0
            } else {
                16.0 + 4.0 + 14.0
            };
            let mut cy = area.y + ((area.h - text_h) / 2.0).max(0.0);
            if with_icon {
                let icon_rect = Rect::new(
                    area.x + (area.w - icon_side) / 2.0,
                    cy,
                    icon_side,
                    icon_side,
                );
                painter.rounded_rect(icon_rect, icon_side * 0.3, theme.accent_soft)?;
                painter.icon(
                    "\u{E916}",
                    icon_rect,
                    icon_side * 0.46,
                    theme.accent,
                    Align::Center,
                )?;
                cy += icon_side + 8.0;
            }
            let title_label = ellipsize(painter, &title_text, title_size, 600, area.w);
            painter.text(
                &title_label,
                Rect::new(area.x, cy, area.w, 16.0),
                TextStyle::new(title_size, 600, theme.text, Align::Center),
            )?;
            cy += 16.0 + 4.0;
            let hint_label = ellipsize(painter, &hint_text, hint_size, 400, area.w);
            painter.text(
                &hint_label,
                Rect::new(area.x, cy, area.w, 14.0),
                TextStyle::new(hint_size, 400, theme.muted, Align::Center),
            )?;
            return Ok(());
        }

        let row_h = if embedded { EMBED_ROW_H } else { WINDOW_ROW_H };
        // Solo se muestran filas completas para no cortar nombres ni tiempos junto a la
        // nota del pie; la barra de scroll y la rueda indican que hay más apps.
        let list_h = (available_h / row_h).floor() * row_h;
        if list_h < row_h || rows_width < 120.0 {
            return Ok(());
        }
        let rows_rect = Rect::new(content_rect.x, content_rect.y, rows_width, list_h);
        let max_scroll = ListState::max_scroll(row_h, self.view.apps.len(), list_h);
        self.list.scroll = if self.list.scroll.is_finite() {
            self.list.scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let has_bar = max_scroll > 0.0;
        self.layout = ListLayout {
            rows: rows_rect,
            row_h,
            overflow: has_bar,
        };
        let row_w = (rows_rect.w - if has_bar { SCROLLBAR_SPACE } else { 0.0 }).max(0.0);
        let (first, last) =
            visible_range(self.list.scroll, row_h, rows_rect.h, self.view.apps.len());
        let visible: Vec<(usize, String, u64)> = (first..last)
            .filter_map(|index| {
                self.view
                    .apps
                    .get(index)
                    .map(|(app, secs)| (index, app.clone(), *secs))
            })
            .collect();

        let icons_file = self.icons_file();
        self.icons.load(&icons_file);

        let apps_total = self.view.usage_total_secs();
        let max_secs = self.view.max_secs();
        let show_pct = rows_rect.w >= if embedded { 360.0 } else { 420.0 };
        let icon_side = if embedded { 24.0 } else { 28.0 };
        let icon_radius = if embedded { 6.5 } else { 8.0 };
        let icon_left_pad = if embedded { 2.0 } else { 4.0 };
        let time_w = if embedded { 66.0 } else { 90.0 };
        let pct_w = if show_pct {
            if embedded { 34.0 } else { 46.0 }
        } else {
            0.0
        };
        let right_gap = if embedded { 4.0 } else { 8.0 };
        let time_size = if embedded { 10.5 } else { 12.5 };
        let pct_size = if embedded { 10.0 } else { 11.5 };
        let name_size = if embedded { 12.0 } else { 13.5 };
        let bar_h = if embedded { 4.0 } else { 6.0 };
        let name_y_off = if embedded { 2.0 } else { 4.0 };
        let name_h = if embedded { 14.0 } else { 18.0 };
        let bar_y_off = if embedded { 18.0 } else { 27.0 };
        let track_color = if embedded {
            theme.track.with_alpha(80)
        } else {
            theme.track
        };
        let hover_fill = if embedded {
            theme.glass_hover
        } else {
            theme.track
        };

        // Lista virtualizada: se recorta la zona visible y solo se pintan las filas que tocan.
        painter.push_clip(rows_rect);
        for (index, app, secs) in visible {
            let top = rows_rect.y - self.list.scroll + index as f32 * row_h;
            let row = Rect::new(rows_rect.x, top, row_w, row_h);
            if self.hover_row == Some(index) {
                painter.rounded_rect(
                    Rect::new(row.x, row.y + 1.0, row.w, row.h - 2.0),
                    if embedded { 8.0 } else { 10.0 },
                    hover_fill,
                )?;
            }
            let color = app_color(index, theme);
            let icon_rect = Rect::new(
                row.x + icon_left_pad,
                row.y + (row_h - icon_side) / 2.0,
                icon_side,
                icon_side,
            );
            let icon_drawn = self
                .icons
                .icon(&app)
                .is_some_and(|png| painter.image(icon_rect, icon_radius, png).is_ok());
            if !icon_drawn {
                // Ficha pastel con la inicial cuando no hay icono real.
                painter.rounded_rect(
                    icon_rect,
                    icon_radius,
                    color.with_alpha(if embedded { 54 } else { 46 }),
                )?;
                let initial = app
                    .chars()
                    .next()
                    .map(|ch| ch.to_uppercase().collect::<String>())
                    .unwrap_or_default();
                painter.text(
                    &initial,
                    icon_rect,
                    TextStyle::new(icon_side * 0.48, 700, color, Align::Center),
                )?;
            }

            let text_x = icon_rect.x + icon_side + if embedded { 8.0 } else { 10.0 };
            let pct_x = row.x + row.w - pct_w;
            let time_x = pct_x - if pct_w > 0.0 { right_gap } else { 0.0 } - time_w;
            let bar_right = time_x - if embedded { 6.0 } else { 10.0 };
            let text_w = (bar_right - text_x).max(0.0);
            if text_w > 8.0 {
                let name_text = ellipsize(painter, &display_app_name(&app), name_size, 600, text_w);
                painter.text(
                    &name_text,
                    Rect::new(text_x, row.y + name_y_off, text_w, name_h),
                    TextStyle::new(name_size, 600, theme.text, Align::Left),
                )?;
                let fraction = bar_fraction(secs, max_secs);
                let bar_rect = Rect::new(text_x, row.y + bar_y_off, text_w, bar_h);
                painter.rounded_rect(bar_rect, bar_h / 2.0, track_color)?;
                let fill_w = text_w * fraction;
                if fill_w > 0.5 {
                    let width = fill_w.max(bar_h.min(text_w)).min(text_w);
                    painter.rounded_rect(
                        Rect::new(text_x, bar_rect.y, width, bar_h),
                        bar_h / 2.0,
                        color,
                    )?;
                }
            }
            let time_text = ellipsize(painter, &format_duration(secs), time_size, 600, time_w);
            painter.text(
                &time_text,
                Rect::new(time_x, row.y, time_w, row_h),
                TextStyle::new(time_size, 600, theme.text, Align::Right),
            )?;
            if show_pct {
                let pct_text = ellipsize(
                    painter,
                    &format_percent(secs, apps_total),
                    pct_size,
                    500,
                    pct_w,
                );
                painter.text(
                    &pct_text,
                    Rect::new(pct_x, row.y, pct_w, row_h),
                    TextStyle::new(pct_size, 500, theme.muted, Align::Right),
                )?;
            }
        }
        painter.pop_clip();

        // Barra de scroll fina: solo aparece cuando hay más filas que espacio.
        if has_bar {
            let track_h = rows_rect.h;
            let content = self.view.apps.len() as f32 * row_h;
            let thumb_h = (track_h * track_h / content).clamp(THUMB_MIN.min(track_h), track_h);
            let y = rows_rect.y + (track_h - thumb_h) * (self.list.scroll / max_scroll);
            let thumb = Rect::new(
                rows_rect.x + rows_rect.w - THUMB_WIDTH,
                y,
                THUMB_WIDTH,
                thumb_h,
            );
            let thumb_color = if embedded {
                theme.muted.with_alpha(160)
            } else {
                theme.muted.with_alpha(150)
            };
            painter.rounded_rect(thumb, THUMB_WIDTH / 2.0, thumb_color)?;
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
                background: Vec::new(),
            }
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-screentime-panel-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn test_service(name: &str, enabled: bool) -> (Arc<ScreenTimeService>, std::path::PathBuf) {
        let dir = temp_dir(name);
        let service = Arc::new(ScreenTimeService::with_sampler(
            dir.join("screentime.json"),
            enabled,
            Box::new(IdleSampler),
            Duration::from_millis(50),
            Duration::from_millis(50),
        ));
        (service, dir)
    }

    /// Pinta el panel en un bitmap Direct2D y devuelve las regiones registradas.
    fn render_hits(
        panel: &mut ScreenTimePanel,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Option<Vec<Region>> {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let target = BitmapTarget::new(size.0 as u32, size.1 as u32).ok()?;
        let dwrite = dwrite_factory().ok()?;
        let hits = target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    if embedded {
                        panel.draw_embedded(painter, theme, size)
                    } else {
                        panel.draw(painter, theme, size)
                    }
                })
            })
            .ok()?;
        Some(hits.regions().to_vec())
    }

    fn apps_fixture(count: usize) -> Vec<(String, u64)> {
        (0..count)
            .map(|index| {
                let key = match index {
                    0 => "chrome".to_string(),
                    1 => "spotify".to_string(),
                    2 => "code".to_string(),
                    3 => "explorer".to_string(),
                    _ => format!("app{index:02}"),
                };
                (key, 4000u64.saturating_sub(index as u64 * 55).max(5))
            })
            .collect()
    }

    fn set_synthetic_view(panel: &mut ScreenTimePanel, apps: Vec<(String, u64)>, idle: u64) {
        let usage_total: u64 = apps
            .iter()
            .map(|(_, secs)| *secs)
            .fold(0, u64::saturating_add);
        panel.view = DayView {
            total_secs: usage_total.saturating_sub(usage_total / 4),
            idle_secs: idle,
            apps,
        };
        panel.last_refresh = Some(Instant::now());
    }

    #[test]
    fn vista_ordenada_con_todas_las_apps() {
        let today = day(2026, 12, 24);
        let yesterday = day(2026, 12, 23);
        let mut tracker = Tracker::new(yesterday, true);
        let at_yesterday = yesterday.and_hms_opt(18, 0, 0).expect("hora valida");
        tracker.record(
            at_yesterday,
            Some("chrome.exe"),
            &[],
            120,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at_yesterday,
            Some("Code.EXE"),
            &[],
            300,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at_yesterday,
            Some("chrome"),
            &[],
            30,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // Inactivo: no suma a ninguna app.
        tracker.record(
            at_yesterday,
            Some("chrome"),
            &[],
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
                &[],
                10 + index,
                0,
                DEFAULT_IDLE_THRESHOLD_SECS,
            );
        }
        tracker.record(
            at_today,
            Some("chrome"),
            &[],
            500,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // App de fondo: suma en el mismo intervalo que el primer plano.
        tracker.record(
            at_today,
            Some("code"),
            &["spotify.exe".to_string()],
            20,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );

        let today_view = DayView::from_summary(tracker.summary(today).as_ref());
        assert_eq!(
            today_view.apps.len(),
            15,
            "se conservan todas las apps del dia (12 appXX + chrome + code + spotify)"
        );
        assert_eq!(today_view.apps[0], ("chrome".to_string(), 500));
        assert_eq!(today_view.apps[1], ("app11".to_string(), 21));
        assert_eq!(today_view.apps[2], ("app10".to_string(), 20));
        assert_eq!(today_view.apps[3], ("code".to_string(), 20));
        assert_eq!(today_view.apps[4], ("spotify".to_string(), 20));
        assert_eq!(today_view.apps[5], ("app09".to_string(), 19));
        assert_eq!(today_view.apps[14], ("app00".to_string(), 10));
        assert_eq!(today_view.total_secs, 706, "reloj activo: 500 + 186 + 20");
        assert_eq!(
            today_view.usage_total_secs(),
            726,
            "suma por app: el intervalo de 20 s suma en code y en spotify"
        );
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
        assert_eq!(empty_view.usage_total_secs(), 0);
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

        // Chips con día de la semana abreviado y subtítulo con la fecha del día.
        assert_eq!(day_chip_label(today, 0), tr("screentime.today", "Hoy"));
        let yesterday_chip = day_chip_label(today, 1);
        assert!(yesterday_chip.ends_with(" 23"), "{yesterday_chip}");
        let subtitle_today = day_subtitle(today, 0);
        assert!(subtitle_today.starts_with(&tr("screentime.today", "Hoy")));
        assert!(subtitle_today.ends_with(" 24 dic"), "{subtitle_today}");
        assert!(day_subtitle(today, 1).ends_with(" 23 dic"));
        // Cambio de año: el subtítulo de un día de otro año incluye el año.
        let new_year = day(2026, 1, 2);
        assert!(day_subtitle(new_year, 2).ends_with(" 2025"));

        assert_eq!(display_app_name("chrome"), "Google Chrome");
        assert_eq!(display_app_name("spotify"), "Spotify");
        assert_eq!(display_app_name("code"), "Visual Studio Code");
        assert_eq!(display_app_name("appdesconocida"), "Appdesconocida");
        assert_eq!(display_app_name("Çedilla"), "Çedilla");
        assert_eq!(
            display_app_name("microsoft.zunemusic"),
            tr("screentime.app.media_player", "Reproductor multimedia")
        );
        assert_eq!(
            display_app_name("  "),
            tr("screentime.unknown_app", "Desconocida")
        );
    }

    #[test]
    fn fraccion_de_barra_y_porcentajes() {
        assert_eq!(bar_fraction(0, 0), 0.0);
        assert_eq!(bar_fraction(60, 0), 0.0);
        assert_eq!(bar_fraction(60, 120), 0.5);
        assert_eq!(bar_fraction(120, 120), 1.0);
        assert_eq!(bar_fraction(200, 120), 1.0);

        assert_eq!(app_percent(0, 100), 0);
        assert_eq!(app_percent(50, 0), 0);
        assert_eq!(app_percent(50, 100), 50);
        assert_eq!(app_percent(1, 3), 33);
        assert_eq!(app_percent(2, 3), 67);
        assert_eq!(app_percent(100, 100), 100);
        assert_eq!(app_percent(150, 100), 100);
        assert_eq!(format_percent(50, 100), "50%");
        assert_eq!(format_percent(1, 1000), "<1%");
        assert_eq!(format_percent(0, 100), "0%");
        assert_eq!(format_percent(10, 0), "0%");
    }

    #[test]
    fn formato_de_duraciones_es_y_en() {
        assert_eq!(format_duration_in(0, false), "0 min");
        assert_eq!(format_duration_in(0, true), "0m");
        assert_eq!(format_duration_in(30, false), "30 s");
        assert_eq!(format_duration_in(30, true), "30s");
        assert_eq!(format_duration_in(60, false), "1 min");
        assert_eq!(format_duration_in(60, true), "1m");
        assert_eq!(format_duration_in(2700, false), "45 min");
        assert_eq!(format_duration_in(2700, true), "45m");
        assert_eq!(format_duration_in(3600, false), "1 h");
        assert_eq!(format_duration_in(3600, true), "1h");
        assert_eq!(format_duration_in(3900, false), "1 h 5 min");
        assert_eq!(format_duration_in(3900, true), "1h 5m");
        assert_eq!(format_duration_in(8100, false), "2 h 15 min");
        assert_eq!(format_duration_in(8100, true), "2h 15m");
        assert_eq!(format_duration_in(12240, false), "3 h 24 min");
        assert_eq!(format_duration_in(12240, true), "3h 24m");
    }

    #[test]
    fn paleta_por_ranking_rota_por_aplicacion() {
        let dark = Theme::dark();
        let light = Theme::light();
        for index in 0..APP_COLORS_DARK.len() {
            assert_eq!(app_color(index, &dark), APP_COLORS_DARK[index]);
            assert_eq!(app_color(index, &light), APP_COLORS_LIGHT[index]);
            assert_ne!(APP_COLORS_DARK[index], APP_COLORS_LIGHT[index]);
        }
        assert_eq!(app_color(10, &dark), APP_COLORS_DARK[0]);
        assert_eq!(app_color(12, &light), APP_COLORS_LIGHT[2]);
        // El top 10 del día recibe diez colores distintos para las barras y la pila.
        let mut top: Vec<Rgba> = (0..APP_COLORS_DARK.len())
            .map(|index| app_color(index, &dark))
            .collect();
        top.sort_by_key(|color| (color.0, color.1, color.2));
        top.dedup();
        assert_eq!(top.len(), APP_COLORS_DARK.len());
    }

    #[test]
    fn dibujo_embebido_y_ventana_registran_chips() {
        let (service, dir) = test_service("dibujo", true);
        let mut panel = ScreenTimePanel::new(Arc::clone(&service));
        set_synthetic_view(&mut panel, apps_fixture(30), 1800);

        let dark = Theme::dark();
        let embedded = render_hits(&mut panel, &dark, (528.0, 244.0), true);
        if let Some(regions) = embedded {
            let days: Vec<u64> = regions
                .iter()
                .filter(|region| region.id == DAY)
                .map(|region| region.extra)
                .collect();
            assert_eq!(days, (0..u64::from(DAYS)).collect::<Vec<_>>());
            // El clic en el chip de ayer selecciona ese día.
            let chip = regions
                .iter()
                .find(|region| region.id == DAY && region.extra == 1)
                .expect("chip de ayer");
            let cx = chip.rect.x + chip.rect.w / 2.0;
            let cy = chip.rect.y + chip.rect.h / 2.0;
            assert_eq!(panel.click(cx, cy), None);
            assert_eq!(panel.selected_offset(), 1);

            let window = render_hits(&mut panel, &dark, (820.0, 620.0), false);
            let regions = window.expect("ventana dibujada");
            assert_eq!(
                regions.iter().filter(|region| region.id == DAY).count(),
                DAYS as usize
            );
            // Tema claro: también dibuja sin error.
            let light = Theme::light();
            panel.select_day(0);
            assert!(render_hits(&mut panel, &light, (528.0, 244.0), true).is_some());
        }

        drop(panel);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lista_con_scroll_rueda_y_barra() {
        let (service, dir) = test_service("scroll", true);
        let mut panel = ScreenTimePanel::new(Arc::clone(&service));
        set_synthetic_view(&mut panel, apps_fixture(40), 900);
        let dark = Theme::dark();

        let Some(regions) = render_hits(&mut panel, &dark, (528.0, 244.0), true) else {
            drop(panel);
            drop(service);
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        };
        let max = panel.scroll_max();
        assert!(max > 0.0, "con 40 apps debe haber desbordamiento");
        assert_eq!(panel.scroll_offset(), 0.0);
        assert_eq!(panel.scroll_fraction(), 0.0);

        // Rueda hacia abajo: baja tres filas y devuelve true.
        assert!(panel.wheel(-120));
        assert!(panel.scroll_offset() > 0.0);
        assert!(panel.scroll_offset() < max);
        let after_one = panel.scroll_offset();
        assert!(panel.scroll_fraction() > 0.0 && panel.scroll_fraction() < 1.0);
        assert!(panel.wheel(-120));
        assert!(panel.scroll_offset() > after_one);

        // Bajar más allá del final se limita al máximo; luego ya no cambia.
        assert!(panel.wheel(-100_000));
        assert_eq!(panel.scroll_offset(), max);
        assert_eq!(panel.scroll_fraction(), 1.0);
        assert!(!panel.wheel(-120));
        assert_eq!(panel.scroll_offset(), max);

        // Subir hasta arriba: se limita a 0 y luego no cambia.
        assert!(panel.wheel(100_000));
        assert_eq!(panel.scroll_offset(), 0.0);
        assert!(!panel.wheel(120));
        assert!(!panel.wheel(0));

        // Teclado: flecha abajo y Fin/Inicio también desplazan la lista.
        assert!(panel.key(0x28, false, false));
        assert!(panel.scroll_offset() > 0.0);
        assert!(panel.key(0x23, false, false));
        assert_eq!(panel.scroll_offset(), max);
        assert!(!panel.key(0x23, false, false));
        assert!(panel.key(0x24, false, false));
        assert_eq!(panel.scroll_offset(), 0.0);
        assert!(!panel.key(0x41, false, false));

        // Al cambiar de día el scroll vuelve al principio.
        assert!(panel.wheel(-120));
        let chip = regions
            .iter()
            .find(|region| region.id == DAY && region.extra == 2)
            .expect("chip de hace dos dias");
        let _ = panel.click(chip.rect.x + 2.0, chip.rect.y + 2.0);
        assert_eq!(panel.selected_offset(), 2);
        assert_eq!(panel.scroll_offset(), 0.0);

        // Con pocas apps no hay scroll, la rueda no consume el evento y la fracción es 0.
        set_synthetic_view(&mut panel, apps_fixture(2), 0);
        let _ = render_hits(&mut panel, &dark, (528.0, 244.0), true);
        assert_eq!(panel.scroll_max(), 0.0);
        assert_eq!(panel.scroll_fraction(), 0.0);
        assert!(!panel.wheel(-120));

        // En ventana el desbordamiento también funciona.
        set_synthetic_view(&mut panel, apps_fixture(30), 600);
        let _ = render_hits(&mut panel, &dark, (820.0, 620.0), false);
        assert!(panel.scroll_max() > 0.0);
        assert!(panel.wheel(-120));
        assert!(panel.scroll_offset() > 0.0);

        drop(panel);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hover_de_chips_y_filas() {
        let (service, dir) = test_service("hover", true);
        let mut panel = ScreenTimePanel::new(Arc::clone(&service));
        set_synthetic_view(&mut panel, apps_fixture(20), 0);
        let dark = Theme::dark();
        let Some(regions) = render_hits(&mut panel, &dark, (528.0, 244.0), true) else {
            drop(panel);
            drop(service);
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        };
        let chip = regions
            .iter()
            .find(|region| region.id == DAY && region.extra == 3)
            .expect("chip");
        panel.mouse_move(chip.rect.x + 4.0, chip.rect.y + 4.0);
        assert_eq!(panel.hover_day, Some(3));
        assert_eq!(panel.hover_row, None);
        // Fuera de chips y de la lista no hay hover.
        panel.mouse_move(2.0, 2.0);
        assert_eq!(panel.hover_day, None);
        assert_eq!(panel.hover_row, None);
        // En la primera fila visible el hover apunta al índice 0.
        let rows = panel.layout.rows;
        panel.mouse_move(rows.x + 40.0, rows.y + 4.0);
        assert_eq!(panel.hover_day, None);
        assert_eq!(panel.hover_row, Some(0));
        // Tras bajar una página, el hover bajo el mismo punto apunta a otra fila.
        assert!(panel.wheel(-120));
        assert_eq!(panel.hover_row, None);
        panel.mouse_move(rows.x + 40.0, rows.y + 4.0);
        assert!(panel.hover_row.is_some_and(|index| index > 0));

        drop(panel);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn estados_vacio_y_desactivado() {
        let (service, dir) = test_service("estados", true);
        let mut panel = ScreenTimePanel::new(Arc::clone(&service));
        set_synthetic_view(&mut panel, Vec::new(), 0);
        let dark = Theme::dark();
        let regions =
            render_hits(&mut panel, &dark, (528.0, 244.0), true).expect("estado vacio dibujado");
        // El estado vacío conserva los chips para poder cambiar de día.
        assert_eq!(
            regions.iter().filter(|region| region.id == DAY).count(),
            DAYS as usize
        );
        assert!(!panel.wheel(-120));

        // Día anterior sin actividad: también vacío y con chips.
        panel.select_day(1);
        assert!(panel.view().is_empty());
        assert!(render_hits(&mut panel, &dark, (528.0, 244.0), true).is_some());

        // Servicio desactivado: aviso sin chips ni acciones.
        let (off_service, off_dir) = test_service("desactivado", false);
        let mut off_panel = ScreenTimePanel::new(Arc::clone(&off_service));
        assert!(!off_panel.service().is_enabled());
        let regions = render_hits(&mut off_panel, &dark, (528.0, 244.0), true)
            .expect("estado desactivado dibujado");
        assert!(regions.is_empty());
        assert!(!off_panel.wheel(-120));
        assert!(!off_panel.key(0x28, false, false));
        assert_eq!(off_panel.click(20.0, 20.0), None);
        assert!(render_hits(&mut off_panel, &dark, (820.0, 620.0), false).is_some());

        drop(panel);
        drop(off_panel);
        drop(off_service);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&off_dir).unwrap();
    }

    #[test]
    fn panel_comparte_y_devuelve_el_servicio() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ScreenTimeService>();

        let (service, dir) = test_service("servicio", true);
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
        assert_eq!(panel.scroll_offset(), 0.0);
        assert_eq!(panel.scroll_max(), 0.0);
        assert_eq!(panel.scroll_fraction(), 0.0);
        let returned = panel.into_service();
        assert_eq!(Arc::strong_count(&service), 2);
        drop(returned);
        assert_eq!(Arc::strong_count(&service), 1);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

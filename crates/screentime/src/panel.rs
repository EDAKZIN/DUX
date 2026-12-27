//! Panel de Tiempo de pantalla: resumen diario, selector de días y lista desplazable
//! de aplicaciones con tiempo, barra proporcional y porcentaje.
//!
//! Semántica visible: el total grande es tiempo activo real. Cada app muestra su tiempo en
//! primer plano (cifra, barra y porcentaje) y, si lo tuvo, una línea con lo sumado en
//! segundo plano (audio o medios). El segundo plano no se suma al total grande.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate};
use dux_ui::list::{ListState, visible_range};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::{Result, Theme, glass_card};

use crate::icons::{AppIcons, icons_cache_path};
use crate::service::ScreenTimeService;
use crate::tracker::{AppUsage, DayUsage};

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
    /// Todas las aplicaciones del día con su tiempo en primer plano y en segundo plano,
    /// ordenadas de mayor a menor uso en primer plano (luego segundo plano y nombre).
    pub apps: Vec<AppUsage>,
}

impl DayView {
    /// Construye la vista desde el resumen de un día (`None` = día sin datos).
    pub fn from_summary(summary: Option<&DayUsage>) -> Self {
        match summary {
            Some(summary) => Self {
                total_secs: summary.total_secs(),
                idle_secs: summary.idle_secs,
                apps: summary.apps_breakdown(),
            },
            None => Self::default(),
        }
    }

    /// Verdadero si el día no tiene uso activo, inactividad ni aplicaciones.
    pub fn is_empty(&self) -> bool {
        self.total_secs == 0 && self.idle_secs == 0 && self.apps.is_empty()
    }

    /// Segundos de la aplicación con más uso en primer plano (0 si no hay aplicaciones).
    pub fn max_secs(&self) -> u64 {
        self.apps
            .iter()
            .map(|app| app.front_secs)
            .max()
            .unwrap_or(0)
    }

    /// Suma de los segundos en primer plano de todas las apps (denominador del porcentaje
    /// y de la barra apilada del resumen).
    pub fn front_total_secs(&self) -> u64 {
        self.apps
            .iter()
            .map(|app| app.front_secs)
            .fold(0u64, u64::saturating_add)
    }

    /// Suma de los segundos en segundo plano de todas las apps.
    pub fn background_total_secs(&self) -> u64 {
        self.apps
            .iter()
            .map(|app| app.background_secs)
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
        "calculator" | "calc" | "calculatorapp" => {
            return Some(tr("screentime.app.calculator", "Calculadora"));
        }
        "systemsettings" | "settings" => {
            return Some(tr("screentime.app.settings", "Configuración"));
        }
        "photos" | "microsoft.photos" | "photosapp" | "microsoft.windows.photos" => {
            return Some(tr("screentime.app.photos", "Fotos"));
        }
        "winstore.app" | "winstore" | "microsoft.windowsstore" => {
            return Some("Microsoft Store".to_string());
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

/// Texto de la línea de segundo plano de una app: «+15 min en segundo plano».
/// Vacío si `seconds` es 0.
pub fn background_extra(seconds: u64) -> String {
    if seconds == 0 {
        return String::new();
    }
    tr("screentime.background_extra", "+{time} en segundo plano")
        .replace("{time}", &format_duration(seconds))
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
        icons_cache_path(self.service.data_path())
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
        self.icons
            .scan(&file, self.view.apps.iter().map(|item| item.app.as_str()));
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
        let apps_total = self.view.front_total_secs();
        if apps_total > 0 && bar_rect.w > 2.0 {
            let mut segments: Vec<(Rgba, u64)> = self
                .view
                .apps
                .iter()
                .take(STACKED_TOP)
                .enumerate()
                .map(|(index, item)| (app_color(index, theme), item.front_secs))
                .collect();
            let rest: u64 = self
                .view
                .apps
                .iter()
                .skip(STACKED_TOP)
                .map(|item| item.front_secs)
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
            "Cifra y barra: primer plano. Debajo: segundo plano.",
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
        let visible: Vec<(usize, AppUsage)> = (first..last)
            .filter_map(|index| self.view.apps.get(index).cloned().map(|item| (index, item)))
            .collect();

        let icons_file = self.icons_file();
        self.icons.load(&icons_file);

        let apps_total = self.view.front_total_secs();
        let max_secs = self.view.max_secs();
        let show_pct = rows_rect.w >= if embedded { 360.0 } else { 420.0 };
        let icon_side = if embedded { 24.0 } else { 28.0 };
        let icon_radius = if embedded { 6.5 } else { 8.0 };
        let icon_left_pad = if embedded { 2.0 } else { 4.0 };
        // La columna de tiempo aloja la cifra principal (primer plano); debajo de ella,
        // alineada al borde derecho de la fila, va la línea de segundo plano si la hay.
        let time_w = if embedded { 104.0 } else { 150.0 };
        let pct_w = if show_pct {
            if embedded { 34.0 } else { 46.0 }
        } else {
            0.0
        };
        let right_gap = if embedded { 4.0 } else { 8.0 };
        let time_size = if embedded { 10.5 } else { 12.5 };
        let time_y_off = if embedded { 1.0 } else { 4.0 };
        let time_h = if embedded { 14.0 } else { 18.0 };
        let bg_y_off = if embedded { 14.0 } else { 21.0 };
        let bg_h = if embedded { 11.0 } else { 12.0 };
        let bg_size = if embedded { 8.5 } else { 10.0 };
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
        for (index, item) in visible {
            let app = &item.app;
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
                .icon(app)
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
                let name_text = ellipsize(painter, &display_app_name(app), name_size, 600, text_w);
                painter.text(
                    &name_text,
                    Rect::new(text_x, row.y + name_y_off, text_w, name_h),
                    TextStyle::new(name_size, 600, theme.text, Align::Left),
                )?;
                // La barra representa el tiempo en primer plano; el segundo plano va aparte.
                let fraction = bar_fraction(item.front_secs, max_secs);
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
            let front_color = if item.front_secs > 0 {
                theme.text
            } else {
                theme.muted
            };
            let time_text = ellipsize(
                painter,
                &format_duration(item.front_secs),
                time_size,
                600,
                time_w,
            );
            painter.text(
                &time_text,
                Rect::new(time_x, row.y + time_y_off, time_w, time_h),
                TextStyle::new(time_size, 600, front_color, Align::Right),
            )?;
            if show_pct {
                let pct_text = ellipsize(
                    painter,
                    &format_percent(item.front_secs, apps_total),
                    pct_size,
                    500,
                    pct_w,
                );
                painter.text(
                    &pct_text,
                    Rect::new(pct_x, row.y + time_y_off, pct_w, time_h),
                    TextStyle::new(pct_size, 500, theme.muted, Align::Right),
                )?;
            }
            if item.background_secs > 0 {
                // Debajo de la cifra y el porcentaje, alineado al borde derecho de la fila.
                let bg_w = (row.x + row.w - time_x).max(0.0);
                let bg_text = ellipsize(
                    painter,
                    &background_extra(item.background_secs),
                    bg_size,
                    400,
                    bg_w,
                );
                painter.text(
                    &bg_text,
                    Rect::new(time_x, row.y + bg_y_off, bg_w, bg_h),
                    TextStyle::new(bg_size, 400, theme.muted, Align::Right),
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
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

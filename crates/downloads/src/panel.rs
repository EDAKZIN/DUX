//! Panel de Descargas: análisis de URL, selector de formatos, cola activa e historial.
//!
//! El panel nunca bloquea el hilo de interfaz: al pulsar "Analizar" guarda la URL pendiente y la
//! aplicación debe leerla con [`DownloadsPanel::pending_probe`], ejecutar
//! `Engine::probe_cancellable` en un hilo de trabajo y devolver el resultado con
//! [`DownloadsPanel::set_probe_result`]. Para toda URL entregada por `pending_probe` la aplicación
//! debe llamar antes o después a `set_probe_result` (aunque descarte el trabajo), porque el panel
//! no inicia otro análisis hasta recibir ese resultado.

use std::sync::mpsc::Receiver;
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::download::DownloadFormat;
use dux_core::format::{human_bytes, human_speed};
use dux_ui::input::{Key, TextField};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::Engine;
use crate::model::{DownloadEntry, DownloadEvent, DownloadId, DownloadState};

/// Ids de región del panel. Las acciones por descarga llevan `extra = id.0`.
pub const URL: &str = "downloads.url";
pub const ANALYZE: &str = "downloads.analyze";
/// `extra` es el índice en la lista de formatos.
pub const FORMAT: &str = "downloads.format";
pub const DOWNLOAD: &str = "downloads.download";
pub const CLEAR_HISTORY: &str = "downloads.clear_history";
/// Fila de una descarga; `extra = id.0`.
pub const ROW: &str = "downloads.row";
pub const PAUSE: &str = "downloads.pause";
pub const RESUME: &str = "downloads.resume";
pub const CANCEL: &str = "downloads.cancel";
pub const RETRY: &str = "downloads.retry";
pub const REMOVE: &str = "downloads.remove";
pub const OPEN: &str = "downloads.open";

/// Acciones que el panel delega en la aplicación.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    /// Abrir la ruta del archivo completado (`file_path`) en el explorador.
    Open(String),
}

const URL_Y: f32 = 84.0;
const URL_H: f32 = 36.0;
const MSG_Y: f32 = 124.0;
const MSG_H: f32 = 20.0;
const CONTENT_Y: f32 = 150.0;
const FORMAT_HEADER_H: f32 = 36.0;
const FORMAT_ROW_H: f32 = 30.0;
const FORMAT_MAX_ROWS: usize = 4;
const ROW_H: f32 = 86.0;
const DIVIDER_H: f32 = 16.0;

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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn map_edit_key(vk: u32) -> Option<Key> {
    match vk {
        0x08 => Some(Key::Backspace),
        0x2E => Some(Key::Delete),
        0x25 => Some(Key::Left),
        0x27 => Some(Key::Right),
        0x24 => Some(Key::Home),
        0x23 => Some(Key::End),
        _ => None,
    }
}

fn engine_has_active(engine: &Engine) -> bool {
    engine
        .list()
        .iter()
        .any(|entry| matches!(entry.state, DownloadState::Queued | DownloadState::Running))
}

/// Etiqueta traducida del estado de una descarga (`downloads.state.*`).
pub fn state_label(state: DownloadState) -> String {
    let key = format!("downloads.state.{}", state.as_str());
    let fallback = match state {
        DownloadState::Queued => "En cola",
        DownloadState::Running => "Descargando",
        DownloadState::Paused => "En pausa",
        DownloadState::Completed => "Completada",
        DownloadState::Failed => "Fallida",
        DownloadState::Cancelled => "Cancelada",
    };
    tr(&key, fallback)
}

/// Acción disponible en la fila de una descarga.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    Pause,
    Resume,
    Cancel,
    Retry,
    Remove,
    Open,
}

impl RowAction {
    /// Región del botón que ejecuta la acción.
    pub fn region_id(self) -> &'static str {
        match self {
            RowAction::Pause => PAUSE,
            RowAction::Resume => RESUME,
            RowAction::Cancel => CANCEL,
            RowAction::Retry => RETRY,
            RowAction::Remove => REMOVE,
            RowAction::Open => OPEN,
        }
    }

    /// Etiqueta visible del botón.
    pub fn label(self) -> String {
        match self {
            RowAction::Pause => tr("downloads.action.pause", "Pausar"),
            RowAction::Resume => tr("downloads.action.resume", "Reanudar"),
            RowAction::Cancel => tr("downloads.action.cancel", "Cancelar"),
            RowAction::Retry => tr("downloads.action.retry", "Reintentar"),
            RowAction::Remove => tr("downloads.action.remove", "Eliminar"),
            RowAction::Open => tr("downloads.action.open", "Abrir carpeta"),
        }
    }

    /// Las acciones principales usan el color de acento.
    pub fn primary(self) -> bool {
        matches!(self, RowAction::Retry | RowAction::Open)
    }

    /// Acciones destructivas (texto en color de peligro).
    fn destructive(self) -> bool {
        matches!(self, RowAction::Cancel | RowAction::Remove)
    }
}

/// Botones que se muestran en la fila según el estado de la entrada.
pub fn actions_for(entry: &DownloadEntry) -> Vec<RowAction> {
    match entry.state {
        DownloadState::Queued => vec![RowAction::Cancel],
        DownloadState::Running => vec![RowAction::Pause, RowAction::Cancel],
        DownloadState::Paused => vec![RowAction::Resume, RowAction::Cancel],
        DownloadState::Failed | DownloadState::Cancelled => {
            vec![RowAction::Retry, RowAction::Remove]
        }
        DownloadState::Completed => {
            let mut actions = Vec::new();
            if entry.file_path.is_some() {
                actions.push(RowAction::Open);
            }
            actions.push(RowAction::Remove);
            actions
        }
    }
}

/// Etiqueta visible de un formato (su etiqueta o, si viene vacía, su identificador).
pub fn format_label(format: &DownloadFormat) -> String {
    let label = format.label.trim();
    if label.is_empty() {
        format.id.clone()
    } else {
        label.to_string()
    }
}

/// Información secundaria de un formato: extensión, bitrate y tamaño si se conocen.
pub fn format_meta(format: &DownloadFormat) -> String {
    let mut parts: Vec<String> = Vec::new();
    let extension = format.extension.trim();
    if !extension.is_empty() {
        parts.push(extension.to_uppercase());
    }
    if let Some(bitrate) = format.bitrate_kbps {
        parts.push(format!("{bitrate} kbps"));
    }
    if let Some(size) = format.size_bytes {
        parts.push(human_bytes(size));
    }
    parts.join(" · ")
}

/// Línea informativa de una entrada: formato, bytes/porcentaje/velocidad, nombre del archivo o error.
pub fn entry_meta(entry: &DownloadEntry) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !entry.format_label.trim().is_empty() {
        parts.push(entry.format_label.trim().to_string());
    }
    let bytes_part = || -> Option<String> {
        if entry.state == DownloadState::Completed
            && let Some(path) = &entry.file_path
            && let Some(name) = path.file_name()
        {
            let name = name.to_string_lossy();
            if !name.is_empty() {
                return Some(name.into_owned());
            }
        }
        if entry.downloaded_bytes > 0 || entry.total_bytes.is_some() {
            Some(match entry.total_bytes {
                Some(total) if total > 0 => format!(
                    "{} / {}",
                    human_bytes(entry.downloaded_bytes),
                    human_bytes(total)
                ),
                _ => human_bytes(entry.downloaded_bytes),
            })
        } else {
            None
        }
    };
    let percent_part = || -> Option<String> {
        let fraction = entry.fraction?;
        fraction
            .is_finite()
            .then(|| format!("{:.0} %", fraction.clamp(0.0, 1.0) * 100.0))
    };
    match entry.state {
        DownloadState::Queued => {}
        DownloadState::Running => {
            if let Some(bytes) = bytes_part() {
                parts.push(bytes);
            }
            if let Some(percent) = percent_part() {
                parts.push(percent);
            }
            if let Some(speed) = entry.speed_bps
                && speed.is_finite()
                && speed > 0.0
            {
                parts.push(human_speed(speed));
            }
        }
        DownloadState::Paused => {
            if let Some(bytes) = bytes_part() {
                parts.push(bytes);
            }
            if let Some(percent) = percent_part() {
                parts.push(percent);
            }
        }
        DownloadState::Completed => {
            if let Some(bytes) = bytes_part() {
                parts.push(bytes);
            }
        }
        DownloadState::Failed => {
            let error = entry
                .error
                .as_deref()
                .map(str::trim)
                .filter(|error| !error.is_empty());
            match error {
                Some(error) => parts.push(error.to_string()),
                None => parts.push(state_label(DownloadState::Failed)),
            }
        }
        DownloadState::Cancelled => {
            if let Some(bytes) = bytes_part() {
                parts.push(bytes);
            } else {
                parts.push(state_label(DownloadState::Cancelled));
            }
        }
    }
    if parts.is_empty() {
        state_label(entry.state)
    } else {
        parts.join(" · ")
    }
}

fn draw_entry(
    painter: &mut Painter<'_>,
    theme: &Theme,
    hits: &mut Hits,
    rect: Rect,
    entry: &DownloadEntry,
) -> Result<()> {
    let pad = 14.0;
    let id = entry.id.0;

    // Título y chip de estado.
    let chip_text = state_label(entry.state);
    let chip_w = (painter.measure_text(&chip_text, 11.0, 600) + 18.0).max(54.0);
    let chip_rect = Rect::new(rect.x + rect.w - pad - chip_w, rect.y + 11.0, chip_w, 20.0);
    let title_w = (rect.w - pad * 2.0 - chip_w - 10.0).max(20.0);
    let title = if entry.title.trim().is_empty() {
        tr("downloads.untitled", "Descarga")
    } else {
        entry.title.clone()
    };
    let title = ellipsize(painter, &title, 13.5, 600, title_w);
    painter.text(
        &title,
        Rect::new(rect.x + pad, rect.y + 7.0, title_w, 28.0),
        TextStyle::new(13.5, 600, theme.text, Align::Left),
    )?;
    let (chip_fill, chip_color) = match entry.state {
        DownloadState::Running | DownloadState::Completed => (theme.accent_soft, theme.accent),
        DownloadState::Failed => (theme.danger.with_alpha(32), theme.danger),
        _ => (theme.track, theme.muted),
    };
    painter.rounded_rect(chip_rect, 10.0, chip_fill)?;
    painter.text(
        &chip_text,
        chip_rect,
        TextStyle::new(11.0, 600, chip_color, Align::Center),
    )?;

    // Barra de progreso: fracción si se conoce, animada mientras descarga sin fracción.
    let bar = Rect::new(
        rect.x + pad,
        rect.y + 38.0,
        (rect.w - pad * 2.0).max(0.0),
        6.0,
    );
    let phase = (now_ms() % 1600) as f32 / 1600.0;
    match entry.state {
        DownloadState::Running => widgets::progress(painter, theme, bar, entry.fraction, phase)?,
        DownloadState::Paused => widgets::progress(
            painter,
            theme,
            bar,
            Some(entry.fraction.unwrap_or(0.0)),
            0.0,
        )?,
        DownloadState::Completed => widgets::progress(painter, theme, bar, Some(1.0), 0.0)?,
        _ => painter.rounded_rect(bar, 3.0, theme.track)?,
    }

    // Fila inferior: texto informativo a la izquierda y botones a la derecha.
    let actions = actions_for(entry);
    let action_y = rect.y + 52.0;
    let mut buttons: Vec<(RowAction, Rect)> = Vec::new();
    let mut x = rect.x + rect.w - pad;
    for action in actions.iter().rev() {
        let label = action.label();
        let width = (painter.measure_text(&label, 11.5, 600) + 24.0).max(62.0);
        let button = Rect::new(x - width, action_y, width, 26.0);
        x -= width + 8.0;
        buttons.push((*action, button));
    }
    buttons.reverse();
    let buttons_left = buttons
        .first()
        .map_or(rect.x + rect.w - pad, |(_, button)| button.x);
    let meta_w = (buttons_left - 10.0 - (rect.x + pad)).max(0.0);
    let meta = entry_meta(entry);
    if meta_w > 10.0 && !meta.is_empty() {
        let meta_text = ellipsize(painter, &meta, 12.0, 400, meta_w);
        let meta_color = if entry.state == DownloadState::Failed {
            theme.danger
        } else {
            theme.muted
        };
        painter.text(
            &meta_text,
            Rect::new(rect.x + pad, action_y, meta_w, 26.0),
            TextStyle::new(12.0, 400, meta_color, Align::Left),
        )?;
    }
    for (action, button) in &buttons {
        let (fill, color) = if action.primary() {
            (theme.accent, theme.on_accent)
        } else if action.destructive() {
            (theme.track, theme.danger)
        } else {
            (theme.track, theme.text)
        };
        painter.rounded_rect(*button, 13.0, fill)?;
        let label = action.label();
        painter.text(
            &label,
            *button,
            TextStyle::new(11.5, 600, color, Align::Center),
        )?;
        hits.add_painted(painter, action.region_id(), *button, id);
    }
    Ok(())
}

/// Destino de la rueda: la lista de formatos o la de descargas (la última sobre la que se hizo clic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WheelTarget {
    Formats,
    Downloads,
}

/// Panel de Descargas. Recibe el motor (`Engine`) y el receptor de eventos que devuelve
/// `Engine::new`; el panel drena los eventos al dibujar y lee la cola con `Engine::list()`.
/// Al soltar el panel se suelta el motor y su `Drop` detiene la cola (`shutdown`); la aplicación
/// también puede llamar a [`DownloadsPanel::shutdown`] o quedarse el motor con `into_engine`.
pub struct DownloadsPanel {
    engine: Engine,
    events: Receiver<DownloadEvent>,
    url: TextField,
    probing: bool,
    probe_ignore: bool,
    pending_probe: Option<String>,
    probe_url: Option<String>,
    formats: Vec<DownloadFormat>,
    selected_format: Option<usize>,
    formats_scroll: f32,
    formats_view_h: f32,
    formats_content_h: f32,
    formats_rows: usize,
    error: Option<String>,
    list_scroll: f32,
    list_view_h: f32,
    list_content_h: f32,
    wheel_focus: WheelTarget,
    has_active: bool,
    hits: Hits,
}

impl DownloadsPanel {
    /// Crea el panel con el motor y su receptor de eventos.
    pub fn new(engine: Engine, events: Receiver<DownloadEvent>) -> Self {
        let has_active = engine_has_active(&engine);
        Self {
            engine,
            events,
            url: TextField::new(true),
            probing: false,
            probe_ignore: false,
            pending_probe: None,
            probe_url: None,
            formats: Vec::new(),
            selected_format: None,
            formats_scroll: 0.0,
            formats_view_h: 0.0,
            formats_content_h: 0.0,
            formats_rows: FORMAT_MAX_ROWS,
            error: None,
            list_scroll: 0.0,
            list_view_h: 0.0,
            list_content_h: 0.0,
            wheel_focus: WheelTarget::Downloads,
            has_active,
            hits: Hits::default(),
        }
    }

    /// Referencia al motor (para pausar, cancelar o cambiar la concurrencia desde la aplicación).
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Recupera el motor soltando el panel (la aplicación puede cerrar la cola a mano).
    pub fn into_engine(self) -> Engine {
        self.engine
    }

    /// Detiene la cola y los hilos en curso dejando lo interrumpido en pausa (`Engine::shutdown`).
    pub fn shutdown(&self) {
        self.engine.shutdown();
    }

    /// Devuelve la URL pendiente de analizar y la consume (solo se entrega una vez).
    pub fn pending_probe(&mut self) -> Option<String> {
        self.pending_probe.take()
    }

    /// Verdadero mientras hay un análisis en curso o pendiente de resultado.
    pub fn is_probing(&self) -> bool {
        self.probing
    }

    /// Formatos devueltos por el último análisis correcto.
    pub fn formats(&self) -> &[DownloadFormat] {
        &self.formats
    }

    /// Índice del formato seleccionado en [`DownloadsPanel::formats`].
    pub fn selected_format(&self) -> Option<usize> {
        self.selected_format
    }

    /// Último error mostrado en la línea de estado (análisis, URL vacía, etc.).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Entrega el resultado del análisis en segundo plano. Un resultado tardío o de una URL
    /// editada mientras tanto se descarta.
    pub fn set_probe_result(&mut self, result: std::result::Result<Vec<DownloadFormat>, String>) {
        if !self.probing {
            return;
        }
        self.probing = false;
        self.pending_probe = None;
        if self.probe_ignore {
            self.probe_ignore = false;
            self.probe_url = None;
            return;
        }
        match result {
            Ok(formats) if !formats.is_empty() => {
                self.formats = formats;
                self.selected_format = Some(0);
                self.formats_scroll = 0.0;
                self.error = None;
                self.wheel_focus = WheelTarget::Formats;
            }
            Ok(_) => {
                self.formats.clear();
                self.selected_format = None;
                self.probe_url = None;
                self.error = Some(tr(
                    "downloads.error.no_formats",
                    "No se encontraron formatos para este enlace",
                ));
            }
            Err(message) => {
                self.formats.clear();
                self.selected_format = None;
                self.probe_url = None;
                self.error = Some(format!(
                    "{}: {message}",
                    tr("downloads.probe_failed", "No se pudo analizar el enlace")
                ));
            }
        }
    }

    fn reset_formats(&mut self) {
        self.formats.clear();
        self.selected_format = None;
        self.formats_scroll = 0.0;
        self.probe_url = None;
    }

    /// Cancela un análisis aún no entregado o marca para descartar el que está en vuelo.
    fn cancel_probe_request(&mut self) {
        if self.pending_probe.take().is_some() {
            self.probing = false;
            self.probe_ignore = false;
            self.probe_url = None;
        } else if self.probing {
            self.probe_ignore = true;
        }
    }

    fn on_url_changed(&mut self) {
        self.reset_formats();
        self.error = None;
        self.wheel_focus = WheelTarget::Downloads;
        self.cancel_probe_request();
    }

    fn start_probe(&mut self) -> bool {
        if self.probing {
            return false;
        }
        let url = self.url.edit.text().trim().to_string();
        if url.is_empty() {
            self.error = Some(tr(
                "downloads.error.empty_url",
                "Escribe una URL para analizar",
            ));
            return true;
        }
        self.probing = true;
        self.probe_ignore = false;
        self.error = None;
        self.reset_formats();
        self.probe_url = Some(url.clone());
        self.pending_probe = Some(url);
        self.wheel_focus = WheelTarget::Formats;
        true
    }

    /// Encola el formato seleccionado con la URL analizada. Devuelve si encoló algo.
    pub fn enqueue_selected(&mut self) -> bool {
        let Some(format) = self
            .selected_format
            .and_then(|index| self.formats.get(index))
            .cloned()
        else {
            return false;
        };
        let Some(url) = self.probe_url.clone() else {
            return false;
        };
        if format.id.is_empty() && format.extension.is_empty() {
            return false;
        }
        self.engine.enqueue(&url, format, None);
        self.reset_formats();
        self.error = None;
        self.wheel_focus = WheelTarget::Downloads;
        self.has_active = engine_has_active(&self.engine);
        true
    }

    fn move_format_selection(&mut self, delta: isize) -> bool {
        if self.formats.is_empty() {
            return false;
        }
        let len = self.formats.len();
        let current = self.selected_format.unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, len as isize - 1) as usize;
        if self.selected_format == Some(next) {
            return false;
        }
        self.selected_format = Some(next);
        // Mantiene visible la fila seleccionada dentro de la lista de formatos.
        let visible_h = self.formats_rows.max(1) as f32 * FORMAT_ROW_H;
        let top = next as f32 * FORMAT_ROW_H;
        let bottom = top + FORMAT_ROW_H;
        if top < self.formats_scroll {
            self.formats_scroll = top;
        } else if bottom > self.formats_scroll + visible_h {
            self.formats_scroll = bottom - visible_h;
        }
        self.wheel_focus = WheelTarget::Formats;
        true
    }

    fn escape(&mut self) -> bool {
        if !self.formats.is_empty() {
            self.reset_formats();
            self.wheel_focus = WheelTarget::Downloads;
            return true;
        }
        if self.error.take().is_some() {
            return true;
        }
        if self.probing || self.pending_probe.is_some() {
            self.cancel_probe_request();
            return true;
        }
        false
    }

    /// Pide repintado periódico mientras haya descargas en cola o en curso.
    pub fn wants_ticks(&self) -> bool {
        self.has_active
    }

    /// Actualiza el indicador de actividad (la lista se lee del motor en cada dibujo).
    pub fn tick(&mut self) {
        self.has_active = engine_has_active(&self.engine);
    }

    /// Aplica un clic en coordenadas del panel usando las regiones de la última vista dibujada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let Some(hit) = self.hits.hit(x, y) else {
            self.wheel_focus = WheelTarget::Downloads;
            return None;
        };
        match hit.id {
            URL => {}
            ANALYZE => {
                self.start_probe();
            }
            FORMAT => {
                self.wheel_focus = WheelTarget::Formats;
                let index = hit.extra as usize;
                if index < self.formats.len() {
                    self.selected_format = Some(index);
                }
            }
            DOWNLOAD => {
                self.wheel_focus = WheelTarget::Downloads;
                self.enqueue_selected();
            }
            CLEAR_HISTORY => {
                self.wheel_focus = WheelTarget::Downloads;
                self.engine.clear_history();
            }
            ROW | PAUSE | RESUME | CANCEL | RETRY | REMOVE => {
                self.wheel_focus = WheelTarget::Downloads;
                let id = DownloadId(hit.extra);
                match hit.id {
                    PAUSE => {
                        self.engine.pause(id);
                    }
                    RESUME => {
                        self.engine.resume(id);
                    }
                    CANCEL => {
                        self.engine.cancel(id);
                    }
                    RETRY => {
                        self.engine.retry(id);
                    }
                    REMOVE => {
                        self.engine.remove(id);
                    }
                    _ => {}
                }
            }
            OPEN => {
                self.wheel_focus = WheelTarget::Downloads;
                if let Some(entry) = self.engine.entry(DownloadId(hit.extra))
                    && let Some(path) = entry.file_path
                {
                    self.has_active = engine_has_active(&self.engine);
                    return Some(PanelAction::Open(path.to_string_lossy().into_owned()));
                }
            }
            _ => {}
        }
        self.has_active = engine_has_active(&self.engine);
        None
    }

    /// Teclado con el foco en la caja de URL. Devuelve si la tecla fue consumida por el panel.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if ctrl && !shift {
            match vk {
                0x41 => return self.url.edit.select_all(),
                0x5A => {
                    let changed = self.url.edit.undo();
                    if changed {
                        self.on_url_changed();
                    }
                    return changed;
                }
                0x59 => {
                    let changed = self.url.edit.redo();
                    if changed {
                        self.on_url_changed();
                    }
                    return changed;
                }
                // Copiar, cortar y pegar los coordina la aplicación con copy()/paste().
                0x43 | 0x58 | 0x56 => return false,
                _ => {}
            }
        }
        if !ctrl && !shift {
            match vk {
                0x0D => return self.start_probe(),
                0x1B => return self.escape(),
                0x26 => return self.move_format_selection(-1),
                0x28 => return self.move_format_selection(1),
                _ => {}
            }
        }
        let Some(key) = map_edit_key(vk) else {
            return false;
        };
        let changed = self.url.edit.key(key, ctrl, shift);
        if changed {
            self.on_url_changed();
        }
        true
    }

    /// Inserta un carácter en la caja de URL.
    pub fn char_input(&mut self, ch: char) -> bool {
        let changed = self.url.edit.insert_char(ch);
        if changed {
            self.on_url_changed();
        }
        changed
    }

    /// Rueda: desplaza la lista de formatos o la de descargas según el último clic.
    pub fn wheel(&mut self, delta: i32) -> bool {
        let formats_overflow = self.formats.len() > self.formats_rows.max(1);
        let use_formats = self.wheel_focus == WheelTarget::Formats && formats_overflow;
        let (scroll, view_h, content_h) = if use_formats {
            (
                &mut self.formats_scroll,
                self.formats_view_h,
                self.formats_content_h,
            )
        } else {
            (&mut self.list_scroll, self.list_view_h, self.list_content_h)
        };
        let max = (content_h - view_h).max(0.0);
        if max <= 0.0 {
            return false;
        }
        let before = *scroll;
        let step = delta as f32 / 120.0 * 72.0;
        let next = if step.is_finite() {
            *scroll - step
        } else {
            *scroll
        };
        *scroll = if next.is_finite() {
            next.clamp(0.0, max)
        } else {
            0.0
        };
        *scroll != before
    }

    /// Pega texto en la caja de URL.
    pub fn paste(&mut self, text: &str) -> bool {
        let changed = self.url.edit.paste(text);
        if changed {
            self.on_url_changed();
        }
        changed
    }

    /// Texto seleccionado en la caja de URL.
    pub fn copy(&self) -> Option<String> {
        self.url.edit.copy()
    }

    /// Dibuja la vista completa en `size` DIPs.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        // Los eventos solo avisan a la aplicación; la lista se lee del motor en cada dibujo.
        while self.events.try_recv().is_ok() {}

        let (width, height) = size;
        painter.clear(theme.window);
        self.hits.clear();

        draw_header(
            painter,
            theme,
            "\u{E896}",
            &tr("downloads.title", "Descargas"),
            &tr(
                "downloads.subtitle",
                "Analiza enlaces y gestiona tus descargas",
            ),
            width,
        )?;

        let margin = 24.0;
        let inner_w = (width - margin * 2.0).max(0.0);
        if inner_w < 240.0 || height < 300.0 {
            return Ok(());
        }

        // Fila superior: caja de URL y botón Analizar.
        let analyze_w = 118.0_f32.min(inner_w * 0.35);
        let url_w = (inner_w - analyze_w - 10.0).max(60.0);
        let url_rect = Rect::new(margin, URL_Y, url_w, URL_H);
        let placeholder = tr("downloads.url_hint", "Pega o escribe una URL (https://...)");
        self.url
            .draw(painter, theme, URL, url_rect, true, Some(&placeholder))?;
        self.hits.add(URL, url_rect, 0);

        let analyze_rect = Rect::new(margin + inner_w - analyze_w, URL_Y, analyze_w, URL_H);
        let probing_label = tr("downloads.probing", "Analizando…");
        let analyze_label = tr("downloads.analyze", "Analizar");
        let (fill, color, label) = if self.probing {
            (theme.track, theme.muted, probing_label.as_str())
        } else {
            (theme.accent, theme.on_accent, analyze_label.as_str())
        };
        painter.rounded_rect(analyze_rect, 18.0, fill)?;
        let label_owned = ellipsize(painter, label, 13.0, 600, analyze_w - 16.0);
        painter.text(
            &label_owned,
            analyze_rect,
            TextStyle::new(13.0, 600, color, Align::Center),
        )?;
        self.hits.add_painted(painter, ANALYZE, analyze_rect, 0);

        // Línea de estado: error, análisis en curso o formatos encontrados.
        let message_rect = Rect::new(margin + 4.0, MSG_Y, (inner_w - 8.0).max(0.0), MSG_H);
        if let Some(error) = &self.error {
            let text = ellipsize(painter, error, 12.5, 500, message_rect.w);
            painter.text(
                &text,
                message_rect,
                TextStyle::new(12.5, 500, theme.danger, Align::Left),
            )?;
        } else if self.probing {
            painter.text(
                &probing_label,
                message_rect,
                TextStyle::new(12.5, 500, theme.accent, Align::Left),
            )?;
        } else if !self.formats.is_empty() {
            let text = format!(
                "{}: {}",
                tr("downloads.formats_found", "Formatos encontrados"),
                self.formats.len()
            );
            painter.text(
                &text,
                message_rect,
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
        }

        // Tarjeta de formatos encontrados (si los hay).
        let mut content_y = CONTENT_Y;
        if !self.formats.is_empty() {
            let downloads_min = 46.0 + 10.0 + ROW_H + 10.0;
            let max_formats_h =
                (height - CONTENT_Y - 12.0 - downloads_min - 20.0).max(42.0 + FORMAT_ROW_H);
            let rows_fit =
                ((max_formats_h - FORMAT_HEADER_H - 6.0) / FORMAT_ROW_H).floor() as usize;
            let rows = rows_fit.clamp(1, FORMAT_MAX_ROWS).min(self.formats.len());
            self.formats_rows = rows;
            let list_h = rows as f32 * FORMAT_ROW_H + 4.0;
            let card_h = FORMAT_HEADER_H + list_h + 2.0;
            let card = Rect::new(margin, CONTENT_Y, inner_w, card_h);
            painter.rounded_rect(card, 16.0, theme.card)?;

            // Cabecera: título y botón Descargar.
            let download_w = 112.0_f32.min(card.w * 0.4);
            let download_rect = Rect::new(
                card.x + card.w - 14.0 - download_w,
                card.y + 5.0,
                download_w,
                28.0,
            );
            let can_download = self
                .selected_format
                .and_then(|index| self.formats.get(index))
                .is_some()
                && self.probe_url.is_some();
            let (btn_fill, btn_color) = if can_download {
                (theme.accent, theme.on_accent)
            } else {
                (theme.track, theme.muted)
            };
            painter.rounded_rect(download_rect, 14.0, btn_fill)?;
            let download_label = tr("downloads.download", "Descargar");
            painter.text(
                &download_label,
                download_rect,
                TextStyle::new(12.5, 600, btn_color, Align::Center),
            )?;
            self.hits.add_painted(painter, DOWNLOAD, download_rect, 0);
            let title_w = (download_rect.x - 12.0 - (card.x + 18.0)).max(0.0);
            let title = ellipsize(
                painter,
                &tr("downloads.formats_title", "Formatos"),
                13.5,
                600,
                title_w,
            );
            painter.text(
                &title,
                Rect::new(card.x + 18.0, card.y + 4.0, title_w, 30.0),
                TextStyle::new(13.5, 600, theme.text, Align::Left),
            )?;

            let list_rect = Rect::new(
                card.x + 10.0,
                card.y + FORMAT_HEADER_H,
                card.w - 20.0,
                list_h,
            );
            self.formats_view_h = list_rect.h;
            self.formats_content_h = self.formats.len() as f32 * FORMAT_ROW_H;
            let max_scroll = (self.formats_content_h - list_rect.h).max(0.0);
            self.formats_scroll = if self.formats_scroll.is_finite() {
                self.formats_scroll.clamp(0.0, max_scroll)
            } else {
                0.0
            };
            painter.push_clip(list_rect);
            for index in 0..self.formats.len() {
                let row_y = list_rect.y + index as f32 * FORMAT_ROW_H - self.formats_scroll;
                if row_y + FORMAT_ROW_H <= list_rect.y || row_y >= list_rect.y + list_rect.h {
                    continue;
                }
                let row = Rect::new(list_rect.x, row_y, list_rect.w, FORMAT_ROW_H);
                if self.selected_format == Some(index) {
                    painter.rounded_rect(
                        Rect::new(row.x + 2.0, row.y + 1.0, row.w - 4.0, row.h - 2.0),
                        8.0,
                        theme.accent_soft,
                    )?;
                }
                let meta = format_meta(&self.formats[index]);
                let meta_w = if meta.is_empty() {
                    0.0
                } else {
                    (painter.measure_text(&meta, 11.5, 500) + 4.0).min(180.0)
                };
                if !meta.is_empty() {
                    painter.text(
                        &meta,
                        Rect::new(row.x + row.w - 10.0 - meta_w, row.y, meta_w, row.h),
                        TextStyle::new(11.5, 500, theme.muted, Align::Right),
                    )?;
                }
                let label_w = (row.w - 24.0 - meta_w).max(0.0);
                let label = ellipsize(
                    painter,
                    &format_label(&self.formats[index]),
                    12.5,
                    500,
                    label_w,
                );
                painter.text(
                    &label,
                    Rect::new(row.x + 12.0, row.y, label_w, row.h),
                    TextStyle::new(12.5, 500, theme.text, Align::Left),
                )?;
                let top = row_y.max(list_rect.y);
                let bottom = (row_y + FORMAT_ROW_H).min(list_rect.y + list_rect.h);
                self.hits.add_painted(
                    painter,
                    FORMAT,
                    Rect::new(row.x, top, row.w, bottom - top),
                    index as u64,
                );
            }
            painter.pop_clip();
            if max_scroll > 0.0 {
                let track = list_rect.h;
                let content = self.formats_content_h;
                let thumb = (track * track / content).clamp(20.0_f32.min(track), track);
                let y = list_rect.y + (track - thumb) * (self.formats_scroll / max_scroll);
                painter.rounded_rect(
                    Rect::new(list_rect.x + list_rect.w - 4.0, y, 4.0, thumb),
                    2.0,
                    theme.muted.with_alpha(110),
                )?;
            }
            content_y = CONTENT_Y + card_h + 12.0;
        } else {
            self.formats_view_h = 0.0;
            self.formats_content_h = 0.0;
            self.formats_scroll = 0.0;
            self.formats_rows = FORMAT_MAX_ROWS;
        }

        // Tarjeta de descargas: activas primero, después el historial.
        let card_h = (height - content_y - 20.0).max(0.0);
        if card_h < 60.0 {
            return Ok(());
        }
        let card = Rect::new(margin, content_y, inner_w, card_h);
        painter.rounded_rect(card, 16.0, theme.card)?;

        let entries = self.engine.list();
        self.has_active = entries
            .iter()
            .any(|entry| matches!(entry.state, DownloadState::Queued | DownloadState::Running));
        let active_count = entries
            .iter()
            .filter(|entry| entry.state.is_active())
            .count();
        let terminal_count = entries.len() - active_count;

        let clear_label = tr("downloads.clear_history", "Limpiar historial");
        let clear_w = (painter.measure_text(&clear_label, 11.5, 600) + 26.0).max(90.0);
        let clear_rect = Rect::new(
            card.x + card.w - 14.0 - clear_w,
            card.y + 9.0,
            clear_w,
            28.0,
        );
        let (clear_fill, clear_color) = if terminal_count > 0 {
            (theme.track, theme.text)
        } else {
            (theme.track.with_alpha(70), theme.muted)
        };
        painter.rounded_rect(clear_rect, 14.0, clear_fill)?;
        painter.text(
            &clear_label,
            clear_rect,
            TextStyle::new(11.5, 600, clear_color, Align::Center),
        )?;
        if terminal_count > 0 {
            self.hits.add_painted(painter, CLEAR_HISTORY, clear_rect, 0);
        }
        let title_w = (clear_rect.x - 12.0 - (card.x + 18.0)).max(0.0);
        let list_title = ellipsize(
            painter,
            &tr("downloads.list_title", "Descargas e historial"),
            13.5,
            600,
            title_w,
        );
        painter.text(
            &list_title,
            Rect::new(card.x + 18.0, card.y + 8.0, title_w, 30.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;

        let list_rect = Rect::new(
            card.x + 8.0,
            card.y + 44.0,
            card.w - 16.0,
            (card.h - 52.0).max(0.0),
        );
        self.list_view_h = list_rect.h;

        let ordered: Vec<&DownloadEntry> = entries
            .iter()
            .filter(|entry| entry.state.is_active())
            .chain(entries.iter().filter(|entry| entry.state.is_terminal()))
            .collect();
        if ordered.is_empty() {
            self.list_content_h = 0.0;
            self.list_scroll = 0.0;
            painter.text(
                &tr("downloads.empty", "Sin descargas todavía"),
                list_rect,
                TextStyle::new(13.0, 400, theme.muted, Align::Center),
            )?;
            return Ok(());
        }

        let divider = active_count > 0 && terminal_count > 0;
        let content_h = ordered.len() as f32 * ROW_H + if divider { DIVIDER_H } else { 0.0 };
        self.list_content_h = content_h;
        let max_scroll = (content_h - list_rect.h).max(0.0);
        self.list_scroll = if self.list_scroll.is_finite() {
            self.list_scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let has_scroll = max_scroll > 0.0;
        let row_w = list_rect.w - if has_scroll { 8.0 } else { 0.0 };

        painter.push_clip(list_rect);
        let mut y = list_rect.y - self.list_scroll;
        let mut divider_drawn = false;
        for entry in ordered.iter().copied() {
            if divider && !divider_drawn && entry.state.is_terminal() {
                if y + DIVIDER_H > list_rect.y && y < list_rect.y + list_rect.h {
                    painter.hline(
                        list_rect.x + 14.0,
                        y + DIVIDER_H / 2.0,
                        list_rect.w - 28.0,
                        1.0,
                        theme.line,
                    )?;
                    let caption = tr("downloads.section.history", "Historial");
                    let cap_w = painter.measure_text(&caption, 11.0, 600) + 16.0;
                    let cap_rect = Rect::new(list_rect.x + 12.0, y + 1.0, cap_w, DIVIDER_H - 2.0);
                    painter.rounded_rect(cap_rect, 6.0, theme.card)?;
                    painter.text(
                        &caption,
                        Rect::new(
                            cap_rect.x + 8.0,
                            cap_rect.y,
                            (cap_w - 12.0).max(0.0),
                            cap_rect.h,
                        ),
                        TextStyle::new(11.0, 600, theme.muted, Align::Left),
                    )?;
                }
                y += DIVIDER_H;
                divider_drawn = true;
            }
            if y + ROW_H > list_rect.y && y < list_rect.y + list_rect.h {
                let row = Rect::new(list_rect.x, y, row_w, ROW_H);
                let top = y.max(list_rect.y);
                let bottom = (y + ROW_H).min(list_rect.y + list_rect.h);
                self.hits
                    .add(ROW, Rect::new(row.x, top, row.w, bottom - top), entry.id.0);
                draw_entry(painter, theme, &mut self.hits, row, entry)?;
            }
            y += ROW_H;
        }
        painter.pop_clip();
        if has_scroll {
            let track = list_rect.h;
            let thumb = (track * track / content_h).clamp(20.0_f32.min(track), track);
            let y = list_rect.y + (track - thumb) * (self.list_scroll / max_scroll);
            painter.rounded_rect(
                Rect::new(list_rect.x + list_rect.w - 4.0, y, 4.0, thumb),
                2.0,
                theme.muted.with_alpha(110),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_contracts::download::DownloadKind;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-downloads-panel-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_format() -> DownloadFormat {
        DownloadFormat::new("direct", "Archivo", "zip", DownloadKind::File)
    }

    fn sample_entry() -> DownloadEntry {
        DownloadEntry::new(
            DownloadId(7),
            "https://ejemplo.test/a.zip".into(),
            &sample_format(),
            PathBuf::from(r"C:\descargas"),
            "direct",
            "a.zip".into(),
        )
    }

    fn idle_panel(name: &str) -> (DownloadsPanel, PathBuf) {
        let dir = temp_dir(name);
        let (engine, events) = Engine::new(dir.join("downloads.json"), dir.join("salida"), 2);
        (DownloadsPanel::new(engine, events), dir)
    }

    #[test]
    fn etiquetas_de_estado_en_espanol() {
        assert_eq!(state_label(DownloadState::Queued), "En cola");
        assert_eq!(state_label(DownloadState::Running), "Descargando");
        assert_eq!(state_label(DownloadState::Paused), "En pausa");
        assert_eq!(state_label(DownloadState::Completed), "Completada");
        assert_eq!(state_label(DownloadState::Failed), "Fallida");
        assert_eq!(state_label(DownloadState::Cancelled), "Cancelada");
    }

    #[test]
    fn botones_segun_el_estado() {
        let mut entry = sample_entry();
        assert_eq!(actions_for(&entry), vec![RowAction::Cancel]);

        entry.state = DownloadState::Running;
        assert_eq!(
            actions_for(&entry),
            vec![RowAction::Pause, RowAction::Cancel]
        );
        entry.state = DownloadState::Paused;
        assert_eq!(
            actions_for(&entry),
            vec![RowAction::Resume, RowAction::Cancel]
        );
        entry.state = DownloadState::Failed;
        assert_eq!(
            actions_for(&entry),
            vec![RowAction::Retry, RowAction::Remove]
        );
        entry.state = DownloadState::Cancelled;
        assert_eq!(
            actions_for(&entry),
            vec![RowAction::Retry, RowAction::Remove]
        );
        entry.state = DownloadState::Completed;
        assert_eq!(actions_for(&entry), vec![RowAction::Remove]);
        entry.file_path = Some(PathBuf::from(r"C:\descargas\a.zip"));
        assert_eq!(
            actions_for(&entry),
            vec![RowAction::Open, RowAction::Remove]
        );

        // Etiquetas e ids de región.
        assert_eq!(RowAction::Pause.region_id(), PAUSE);
        assert_eq!(RowAction::Resume.region_id(), RESUME);
        assert_eq!(RowAction::Cancel.region_id(), CANCEL);
        assert_eq!(RowAction::Retry.region_id(), RETRY);
        assert_eq!(RowAction::Remove.region_id(), REMOVE);
        assert_eq!(RowAction::Open.region_id(), OPEN);
        assert_eq!(RowAction::Pause.label(), "Pausar");
        assert_eq!(RowAction::Resume.label(), "Reanudar");
        assert_eq!(RowAction::Cancel.label(), "Cancelar");
        assert_eq!(RowAction::Retry.label(), "Reintentar");
        assert_eq!(RowAction::Remove.label(), "Eliminar");
        assert_eq!(RowAction::Open.label(), "Abrir carpeta");
        assert!(RowAction::Retry.primary());
        assert!(RowAction::Open.primary());
        assert!(!RowAction::Pause.primary());
        assert!(RowAction::Remove.destructive());
        assert!(RowAction::Cancel.destructive());
        assert!(!RowAction::Resume.destructive());
    }

    #[test]
    fn meta_de_entrada_por_estado() {
        let mut entry = sample_entry();
        assert_eq!(entry_meta(&entry), "Archivo");

        entry.state = DownloadState::Running;
        entry.downloaded_bytes = 1_572_864;
        entry.total_bytes = Some(3_145_728);
        entry.fraction = Some(0.5);
        entry.speed_bps = Some(2_500_000.0);
        assert_eq!(
            entry_meta(&entry),
            "Archivo · 1.5 MB / 3 MB · 50 % · 2.4 MB/s"
        );

        entry.state = DownloadState::Paused;
        entry.speed_bps = None;
        assert_eq!(entry_meta(&entry), "Archivo · 1.5 MB / 3 MB · 50 %");

        entry.state = DownloadState::Completed;
        entry.file_path = Some(PathBuf::from(r"C:\descargas\video.mp4"));
        assert_eq!(entry_meta(&entry), "Archivo · video.mp4");
        entry.file_path = None;
        assert_eq!(entry_meta(&entry), "Archivo · 1.5 MB / 3 MB");

        entry.state = DownloadState::Failed;
        entry.error = Some("sin red".into());
        assert_eq!(entry_meta(&entry), "Archivo · sin red");
        entry.error = Some("   ".into());
        assert_eq!(entry_meta(&entry), "Archivo · Fallida");
        entry.error = None;
        assert_eq!(entry_meta(&entry), "Archivo · Fallida");

        entry.state = DownloadState::Cancelled;
        entry.downloaded_bytes = 512;
        entry.total_bytes = None;
        entry.fraction = None;
        assert_eq!(entry_meta(&entry), "Archivo · 512 B");
        entry.downloaded_bytes = 0;
        assert_eq!(entry_meta(&entry), "Archivo · Cancelada");

        // Sin etiqueta de formato se usa el estado como respaldo.
        let mut bare = sample_entry();
        bare.format_label.clear();
        bare.state = DownloadState::Queued;
        assert_eq!(entry_meta(&bare), "En cola");
    }

    #[test]
    fn etiquetas_y_meta_de_formato() {
        let base = sample_format();
        assert_eq!(format_label(&base), "Archivo");
        assert_eq!(format_meta(&base), "ZIP");
        assert_eq!(
            format_meta(&DownloadFormat::new("1", "", "", DownloadKind::File)),
            ""
        );

        let mut labeled = sample_format();
        labeled.label = "  ".into();
        assert_eq!(format_label(&labeled), "direct");

        let full = DownloadFormat::new("137+140", "1080p MP4", "mp4", DownloadKind::Video)
            .with_height(1080)
            .with_bitrate_kbps(4500)
            .with_size_bytes(120_000_000);
        assert_eq!(format_label(&full), "1080p MP4");
        assert_eq!(format_meta(&full), "MP4 · 4500 kbps · 114.4 MB");
    }

    #[test]
    fn analisis_pendiente_resultado_y_edicion() {
        let (mut panel, dir) = idle_panel("probe");
        assert!(!panel.wants_ticks());
        assert!(!panel.is_probing());
        assert_eq!(panel.pending_probe(), None);

        // URL vacía: error y sin petición pendiente.
        assert!(panel.key(0x0D, false, false));
        assert!(panel.error().is_some());
        assert!(!panel.is_probing());
        assert_eq!(panel.pending_probe(), None);
        assert!(panel.key(0x1B, false, false), "Escape limpia el error");
        assert!(panel.error().is_none());

        // Escribir la URL y analizar.
        assert!(panel.paste("  https://ejemplo.test/video  "));
        assert!(panel.key(0x0D, false, false));
        assert!(panel.is_probing());
        assert_eq!(
            panel.pending_probe().as_deref(),
            Some("https://ejemplo.test/video")
        );
        assert_eq!(panel.pending_probe(), None, "solo se entrega una vez");
        // Mientras se analiza no se lanza otro análisis.
        assert!(!panel.key(0x0D, false, false));

        // Resultado correcto: formatos y primer formato seleccionado.
        panel.set_probe_result(Ok(vec![sample_format()]));
        assert!(!panel.is_probing());
        assert_eq!(panel.formats().len(), 1);
        assert_eq!(panel.selected_format(), Some(0));
        assert!(panel.error().is_none());
        assert!(!panel.move_format_selection(1));
        assert!(!panel.move_format_selection(-1));

        // Un resultado sin petición en curso se ignora.
        panel.set_probe_result(Ok(vec![sample_format()]));
        assert_eq!(panel.formats().len(), 1);

        // Escape descarta los formatos.
        assert!(panel.key(0x1B, false, false));
        assert!(panel.formats().is_empty());
        assert_eq!(panel.selected_format(), None);

        // Resultado vacío y error del motor.
        assert!(panel.key(0x0D, false, false));
        let _ = panel.pending_probe();
        panel.set_probe_result(Ok(Vec::new()));
        assert!(!panel.is_probing());
        assert!(panel.formats().is_empty());
        assert!(
            panel
                .error()
                .is_some_and(|error| error.contains("No se encontraron formatos"))
        );

        assert!(panel.key(0x0D, false, false));
        let _ = panel.pending_probe();
        panel.set_probe_result(Err("solo se admiten URLs http o https".into()));
        assert!(
            panel
                .error()
                .is_some_and(|error| error.contains("solo se admiten URLs http o https"))
        );
        assert!(!panel.enqueue_selected(), "sin formatos no encola");
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn editar_la_url_descarta_analisis_pendiente_o_en_vuelo() {
        // Petición aún no entregada: editar la cancela por completo.
        let (mut panel, dir) = idle_panel("editar-pendiente");
        assert!(panel.paste("https://ejemplo.test/a.zip"));
        assert!(panel.key(0x0D, false, false));
        assert!(panel.is_probing());
        assert!(panel.char_input('x'));
        assert!(!panel.is_probing());
        assert_eq!(panel.pending_probe(), None);
        // Resultado de la URL vieja: se ignora porque ya no hay análisis en curso.
        panel.set_probe_result(Ok(vec![sample_format()]));
        assert!(panel.formats().is_empty());

        // Petición entregada a la aplicación: el resultado en vuelo se descarta.
        assert!(panel.key(0x41, true, false));
        assert!(panel.paste("https://ejemplo.test/b.zip"));
        assert_eq!(panel.copy(), None);
        assert!(panel.key(0x0D, false, false));
        assert_eq!(
            panel.pending_probe().as_deref(),
            Some("https://ejemplo.test/b.zip")
        );
        assert!(panel.char_input('2'));
        assert!(
            panel.is_probing(),
            "el análisis en vuelo sigue esperando resultado"
        );
        panel.set_probe_result(Ok(vec![sample_format()]));
        assert!(!panel.is_probing());
        assert!(
            panel.formats().is_empty(),
            "resultado descartado por URL editada"
        );
        assert!(panel.error().is_none());

        // Escape durante un análisis entregado marca el resultado para descartar.
        assert!(panel.key(0x08, false, false));
        assert!(panel.key(0x0D, false, false));
        let _ = panel.pending_probe();
        assert!(panel.key(0x1B, false, false));
        panel.set_probe_result(Ok(vec![sample_format()]));
        assert!(panel.formats().is_empty());
        assert!(!panel.is_probing());

        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn edicion_de_texto_y_limites() {
        let (mut panel, dir) = idle_panel("texto");
        assert!(panel.char_input('a'));
        assert!(panel.char_input('b'));
        assert!(!panel.char_input('\n'));
        assert_eq!(panel.copy(), None);
        assert!(panel.key(0x41, true, false));
        assert_eq!(panel.copy().as_deref(), Some("ab"));
        // Ctrl+C y Ctrl+V los coordina la aplicación.
        assert!(!panel.key(0x43, true, false));
        assert!(!panel.key(0x56, true, false));
        assert!(panel.paste("cd"));
        assert!(panel.key(0x08, false, false));
        assert!(panel.key(0x41, true, false));
        assert_eq!(panel.copy().as_deref(), Some("c"));
        assert!(panel.key(0x5A, true, false), "deshacer");
        assert!(panel.key(0x59, true, false), "rehacer");
        assert!(!panel.key(0x26, false, false));
        assert!(!panel.key(0x28, false, false));
        assert!(!panel.wheel(-120));
        assert_eq!(panel.click(10.0, 10.0), None);
        panel.tick();
        panel.shutdown();
        let _engine = panel.into_engine();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

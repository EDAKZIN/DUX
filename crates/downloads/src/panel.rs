//! Panel de Descargas: análisis de URL, selector de formatos, cola activa e historial.
//!
//! El panel nunca bloquea el hilo de interfaz: al analizar una URL (Enter, clic en "Analizar"
//! o al pegar un enlace válido) guarda la URL pendiente y la aplicación debe leerla con
//! [`DownloadsPanel::pending_probe`], ejecutar `Engine::probe_cancellable` en un hilo de trabajo
//! y devolver el resultado con [`DownloadsPanel::set_probe_result`]. Para toda URL entregada por
//! `pending_probe` la aplicación debe llamar antes o después a `set_probe_result` (aunque descarte
//! el trabajo), porque el panel no inicia otro análisis hasta recibir ese resultado.
//!
//! El hover de botones y filas se actualiza con [`DownloadsPanel::mouse_move`]; si la aplicación
//! no lo reenvía, el panel sigue siendo plenamente funcional (solo se pierde el resaltado).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::download::{DownloadFormat, DownloadKind};
use dux_core::format::{human_bytes, human_speed};
use dux_ui::input::{Key, TextField};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Rgba, Theme};

use crate::Engine;
use crate::model::{DownloadEntry, DownloadEvent, DownloadId, DownloadState};

/// Ids de región del panel. Las acciones por descarga llevan `extra = id.0`.
pub const URL: &str = "downloads.url";
/// Botón X para borrar rápido el campo de URL cuando tiene texto.
pub const CLEAR_URL: &str = "downloads.clear_url";
pub const ANALYZE: &str = "downloads.analyze";
/// Fila de carpeta de destino: muestra la ruta y pide cambiarla al pulsarla.
pub const FOLDER: &str = "downloads.folder";
/// `extra` es el índice en la lista de formatos.
pub const FORMAT: &str = "downloads.format";
pub const DOWNLOAD: &str = "downloads.download";
pub const CLEAR_HISTORY: &str = "downloads.clear_history";
/// Reintenta el análisis de la URL actual tras un error.
pub const RETRY_PROBE: &str = "downloads.retry_probe";
/// Fila de una descarga; `extra = id.0`.
pub const ROW: &str = "downloads.row";
pub const PAUSE: &str = "downloads.pause";
pub const RESUME: &str = "downloads.resume";
pub const CANCEL: &str = "downloads.cancel";
pub const RETRY: &str = "downloads.retry";
pub const REMOVE: &str = "downloads.remove";
pub const OPEN: &str = "downloads.open";
/// Abre la carpeta que contiene el archivo completado.
pub const REVEAL: &str = "downloads.reveal";

/// Acciones que el panel delega en la aplicación.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    /// Abrir una ruta: el archivo completado (`Open`) o su carpeta (`Reveal`).
    Open(String),
    /// Abrir el diálogo para elegir la carpeta de destino de las nuevas descargas.
    PickFolder,
}

// Glifos de Segoe Fluent Icons / MDL2.
const GLYPH_DOWNLOAD: &str = "\u{E896}";
const GLYPH_VIDEO: &str = "\u{E714}";
const GLYPH_AUDIO: &str = "\u{E8D6}";
const GLYPH_IMAGES: &str = "\u{E8B9}";
const GLYPH_FILE: &str = "\u{E7C3}";
const GLYPH_PLAYLIST: &str = "\u{E8FD}";
const GLYPH_FOLDER: &str = "\u{E8B7}";
const GLYPH_TRASH: &str = "\u{E74D}";
const GLYPH_ERROR: &str = "\u{E783}";
const GLYPH_CLEAR: &str = "\u{E711}";

// Medidas del modo embebido (área de 628x304 DIP dentro de la isla de 660x378).
const EMBED_PAD: f32 = 6.0;
const EMBED_URL_H: f32 = 34.0;
const EMBED_FOLDER_H: f32 = 22.0;
const EMBED_STATUS_H: f32 = 16.0;
const EMBED_ROW_H: f32 = 56.0;
const EMBED_GROUP_H: f32 = 20.0;
const EMBED_CARD_HEADER: f32 = 30.0;
const EMBED_CHIP_H: f32 = 24.0;
const EMBED_FORMAT_HEADER: f32 = 26.0;
const EMBED_FORMAT_CAT_H: f32 = 14.0;
const EMBED_FORMAT_CAT_GAP: f32 = 1.0;
const EMBED_FORMAT_SECTION_GAP: f32 = 4.0;
const EMBED_FORMAT_VIEW_H: f32 = 100.0;
// Medidas del modo ventana (760x480 DIP).
const WIN_HEADER_BOTTOM: f32 = 72.0;
const WIN_URL_H: f32 = 38.0;
const WIN_FOLDER_H: f32 = 24.0;
const WIN_STATUS_H: f32 = 18.0;
const WIN_ROW_H: f32 = 66.0;
const WIN_GROUP_H: f32 = 24.0;
const WIN_CARD_HEADER: f32 = 38.0;
const WIN_CHIP_H: f32 = 28.0;
const WIN_FORMAT_HEADER: f32 = 32.0;
const WIN_FORMAT_CAT_H: f32 = 16.0;
const WIN_FORMAT_CAT_GAP: f32 = 2.0;
const WIN_FORMAT_SECTION_GAP: f32 = 6.0;
const WIN_FORMAT_VIEW_H: f32 = 132.0;

const SECTION_GAP: f32 = 8.0;
const CHIP_GAP: f32 = 5.0;
const CORNER: f32 = 14.0;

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

/// Recorta un texto (por ejemplo una ruta) por el principio con puntos suspensivos para
/// conservar el final, que es lo informativo.
fn ellipsize_start(
    painter: &Painter<'_>,
    text: &str,
    size: f32,
    weight: u16,
    max_w: f32,
) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_w {
        return text.to_string();
    }
    let dots = "...";
    let dots_w = painter.measure_text(dots, size, weight);
    if dots_w > max_w {
        return String::new();
    }
    let budget = max_w - dots_w;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    // Menor índice cuyo sufijo quepa en `budget`.
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let byte = chars.get(mid).map_or(text.len(), |(index, _)| *index);
        if painter.measure_text(&text[byte..], size, weight) <= budget {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let byte = chars.get(lo).map_or(text.len(), |(index, _)| *index);
    format!("{dots}{}", &text[byte..])
}

fn blend_over(base: Rgba, top: Rgba) -> Rgba {
    let a = u32::from(top.3);
    let inv = 255 - a;
    let channel =
        |b: u8, t: u8| -> u8 { ((u32::from(t) * a + u32::from(b) * inv) / 255).min(255) as u8 };
    Rgba(
        channel(base.0, top.0),
        channel(base.1, top.1),
        channel(base.2, top.2),
        255,
    )
}

fn draw_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    glyph: &str,
    title: &str,
    subtitle: &str,
    width: f32,
) -> Result<()> {
    let icon_box = Rect::new(24.0, 16.0, 38.0, 38.0);
    painter.rounded_rect(icon_box, 11.0, theme.accent_soft)?;
    painter.icon(glyph, icon_box, 19.0, theme.accent, Align::Center)?;
    let text_w = (width - 74.0 - 24.0).max(0.0);
    painter.text(
        title,
        Rect::new(74.0, 14.0, text_w, 30.0),
        TextStyle::new(23.0, 700, theme.text, Align::Left),
    )?;
    painter.text(
        subtitle,
        Rect::new(74.0, 44.0, text_w, 18.0),
        TextStyle::new(12.0, 400, theme.muted, Align::Left),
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

/// Texto de un enlace http(s) completo y sin espacios (para el análisis automático al pegar).
fn is_http_url_text(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return false;
    }
    url::Url::parse(text).is_ok_and(|parsed| {
        matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some()
    })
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

/// Nombre legible del tipo de contenido descargado.
pub fn kind_label(kind: DownloadKind) -> String {
    match kind {
        DownloadKind::Video => tr("downloads.kind.video", "Vídeo"),
        DownloadKind::Audio => tr("downloads.kind.audio", "Audio"),
        DownloadKind::Images => tr("downloads.kind.images", "Imágenes"),
        DownloadKind::File => tr("downloads.kind.file", "Archivo"),
        DownloadKind::Playlist => tr("downloads.kind.playlist", "Lista"),
    }
}

fn kind_glyph(kind: DownloadKind) -> &'static str {
    match kind {
        DownloadKind::Video => GLYPH_VIDEO,
        DownloadKind::Audio => GLYPH_AUDIO,
        DownloadKind::Images => GLYPH_IMAGES,
        DownloadKind::File => GLYPH_FILE,
        DownloadKind::Playlist => GLYPH_PLAYLIST,
    }
}

fn is_numeric_id(text: &str) -> bool {
    let text = text.trim();
    text.len() >= 4 && text.chars().all(|ch| ch.is_ascii_digit())
}

/// Dominio legible de una URL (sin `www.`).
fn host_label(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.trim_start_matches("www.");
    (!host.is_empty()).then(|| host.to_string())
}

fn url_last_segment(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    parsed
        .path_segments()
        .and_then(|mut segments| segments.rfind(|segment| !segment.is_empty()))
        .map(str::to_string)
}

/// Título propio de la entrada si aporta algo legible (no un id numérico ni el dominio).
fn informative_title(entry: &DownloadEntry) -> Option<String> {
    let title = entry.title.trim();
    if title.is_empty()
        || is_numeric_id(title)
        || title.starts_with("http://")
        || title.starts_with("https://")
    {
        return None;
    }
    if host_label(&entry.url).is_some_and(|host| {
        host.eq_ignore_ascii_case(title)
            || title
                .strip_prefix("www.")
                .is_some_and(|stripped| stripped.eq_ignore_ascii_case(&host))
    }) {
        return None;
    }
    if url_last_segment(&entry.url).is_some_and(|segment| segment.eq_ignore_ascii_case(title))
        && matches!(
            title.to_ascii_lowercase().as_str(),
            "watch" | "video" | "videos" | "reel" | "reels" | "shorts" | "p" | "status"
        )
    {
        return None;
    }
    Some(title.to_string())
}

/// Título visible de una descarga: nombre del archivo si terminó, título real si existe o
/// una descripción legible del tipo y el dominio (nunca un id numérico como nombre).
pub fn entry_title(entry: &DownloadEntry) -> String {
    if entry.state == DownloadState::Completed
        && let Some(path) = &entry.file_path
        && let Some(stem) = path.file_stem()
    {
        let stem = stem.to_string_lossy();
        let stem = stem.trim();
        if !stem.is_empty() {
            return stem.to_string();
        }
    }
    if let Some(title) = informative_title(entry) {
        return title;
    }
    let kind = kind_label(entry.kind);
    match host_label(&entry.url) {
        Some(host) => format!("{kind} · {host}"),
        None => kind,
    }
}

/// Texto secundario con el origen cuando no hay título real: URL sin esquema ni `www.`.
pub fn entry_source(entry: &DownloadEntry) -> Option<String> {
    if informative_title(entry).is_some() {
        return None;
    }
    if entry.state == DownloadState::Completed
        && entry
            .file_path
            .as_ref()
            .and_then(|path| path.file_stem())
            .is_some()
    {
        return None;
    }
    let url = entry.url.trim();
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let without_www = without_scheme
        .strip_prefix("www.")
        .unwrap_or(without_scheme);
    let trimmed = without_www.trim_end_matches('/');
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Resumen humano de un error técnico de descarga (el detalle queda en el log).
pub fn human_error(error: Option<&str>) -> String {
    let raw = error.unwrap_or("").trim();
    let lower = raw.to_lowercase();
    if raw.is_empty() {
        return tr(
            "downloads.error.generic",
            "No se pudo completar la descarga",
        );
    }
    if lower.contains("no se encontró el archivo") || lower.contains("no se encontro el archivo") {
        tr("downloads.error.not_saved", "No se pudo guardar el archivo")
    } else if lower.contains("sin red")
        || lower.contains("conexión")
        || lower.contains("conexion")
        || lower.contains("connection")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("dns")
    {
        tr(
            "downloads.error.network",
            "Sin conexión. Comprueba tu red e inténtalo de nuevo",
        )
    } else if lower.contains("404")
        || lower.contains("not found")
        || lower.contains("no disponible")
        || lower.contains("unavailable")
    {
        tr(
            "downloads.error.unavailable",
            "El archivo ya no está disponible",
        )
    } else if lower.contains("403") || lower.contains("forbidden") || lower.contains("acceso") {
        tr(
            "downloads.error.forbidden",
            "No se puede acceder a este archivo",
        )
    } else if lower.contains("espacio") || lower.contains("disk") {
        tr(
            "downloads.error.no_space",
            "No hay espacio suficiente en el disco",
        )
    } else if lower.contains("cancelad") {
        tr("downloads.state.cancelled", "Cancelada")
    } else {
        tr(
            "downloads.error.generic",
            "No se pudo completar la descarga",
        )
    }
}

fn human_probe_error(message: &str) -> String {
    let lower = message.to_lowercase();
    let trimmed = message.trim();
    if lower.contains("solo se admiten urls") {
        tr(
            "downloads.error.invalid_url",
            "Escribe un enlace válido que empiece por http:// o https://",
        )
    } else if trimmed.is_empty()
        || lower.contains("yt-dlp")
        || lower.contains("gallery-dl")
        || lower.contains("sidecar")
        || lower.contains("json")
        || lower.contains("formatos")
    {
        tr(
            "downloads.error.probe_generic",
            "No se pudo analizar el enlace. Comprueba que sea correcto",
        )
    } else {
        trimmed.to_string()
    }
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
    Reveal,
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
            RowAction::Reveal => REVEAL,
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
            RowAction::Open => tr("downloads.action.open_file", "Abrir"),
            RowAction::Reveal => tr("downloads.action.reveal", "Mostrar en carpeta"),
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
                actions.push(RowAction::Reveal);
            }
            actions.push(RowAction::Remove);
            actions
        }
    }
}

/// Etiqueta visible de un formato (su etiqueta o, si viene vacía, su identificador).
/// Las listas y el MP3 sintético usan textos traducibles aunque el backend use claves estables.
pub fn format_label(format: &DownloadFormat) -> String {
    if format.kind == DownloadKind::Playlist {
        if let Some((count, rest)) = playlist_label_parts(&format.label) {
            let base = tr("downloads.format.playlist", "Lista ({n})").replace("{n}", count);
            return format!("{base}{rest}");
        }
        let label = format.label.trim();
        if label.is_empty() {
            return tr("downloads.kind.playlist", "Lista");
        }
        return label.to_string();
    }
    if format.id == crate::MP3_FORMAT_ID {
        return tr("downloads.format.mp3", "MP3");
    }
    let label = format.label.trim();
    if label.is_empty() {
        format.id.clone()
    } else {
        label.to_string()
    }
}

/// Separa `(count, resto)` de una etiqueta de lista tipo `"Lista (3)"` o `"Lista (3) · MP3"`.
fn playlist_label_parts(label: &str) -> Option<(&str, &str)> {
    let open = label.find('(')?;
    let close = label[open + 1..].find(')')? + open + 1;
    let count = &label[open + 1..close];
    (!count.is_empty() && count.chars().all(|c| c.is_ascii_digit()))
        .then_some((count, &label[close + 1..]))
}

/// Información secundaria de un formato: extensión, bitrate y tamaño si se conocen.
pub fn format_meta(format: &DownloadFormat) -> String {
    let mut parts: Vec<String> = Vec::new();
    let extension = format.extension.trim();
    let label = format_label(format);
    // Evita repetir la extensión cuando la etiqueta ya es el propio formato (p. ej. "MP3").
    if !extension.is_empty() && !extension.eq_ignore_ascii_case(&label) {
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

/// Categoría visible de un formato en el selector (derivada de `DownloadFormat.kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormatCategory {
    Video,
    Audio,
    Images,
    Files,
    Playlist,
}

impl FormatCategory {
    fn of(kind: DownloadKind) -> Self {
        match kind {
            DownloadKind::Video => Self::Video,
            DownloadKind::Audio => Self::Audio,
            DownloadKind::Images => Self::Images,
            DownloadKind::File => Self::Files,
            DownloadKind::Playlist => Self::Playlist,
        }
    }

    /// Orden de las secciones: Vídeo, Solo audio, Imágenes, Archivos y Lista.
    fn order(self) -> u8 {
        match self {
            Self::Video => 0,
            Self::Audio => 1,
            Self::Images => 2,
            Self::Files => 3,
            Self::Playlist => 4,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Video => tr("downloads.format.category.video", "Vídeo"),
            Self::Audio => tr("downloads.format.category.audio", "Solo audio"),
            Self::Images => tr("downloads.format.category.images", "Imágenes"),
            Self::Files => tr("downloads.format.category.files", "Archivos"),
            Self::Playlist => tr("downloads.format.category.playlist", "Lista"),
        }
    }
}

/// Agrupa los formatos por categoría (orden fijo) y por calidad descendente dentro de vídeo y
/// audio. El orden es estable para el resto, por lo que los índices seleccionables coinciden
/// con el orden visual.
fn sort_formats(formats: &mut [DownloadFormat]) {
    use std::cmp::Reverse;
    formats.sort_by_key(|format| {
        let category = FormatCategory::of(format.kind);
        let primary = match category {
            FormatCategory::Video => Reverse(format.height.unwrap_or(0)),
            FormatCategory::Audio => Reverse(format.bitrate_kbps.unwrap_or(0)),
            _ => Reverse(0),
        };
        let secondary = match category {
            FormatCategory::Video => Reverse(format.bitrate_kbps.unwrap_or(0)),
            _ => Reverse(0),
        };
        (category.order(), primary, secondary)
    });
}

/// Selección inicial: la mejor opción de vídeo; si no hay, la lista; si tampoco, la primera.
fn default_selection(formats: &[DownloadFormat]) -> Option<usize> {
    if formats.is_empty() {
        return None;
    }
    formats
        .iter()
        .position(|format| format.kind == DownloadKind::Video)
        .or_else(|| {
            formats
                .iter()
                .position(|format| format.kind == DownloadKind::Playlist)
        })
        .or(Some(0))
}

fn percent_text(fraction: Option<f32>) -> Option<String> {
    let fraction = fraction?;
    fraction
        .is_finite()
        .then(|| format!("{:.0} %", fraction.clamp(0.0, 1.0) * 100.0))
}

fn bytes_text(entry: &DownloadEntry) -> Option<String> {
    if entry.total_bytes.is_some_and(|total| total > 0) {
        let total = entry.total_bytes.unwrap_or(0);
        Some(format!(
            "{} {} {}",
            human_bytes(entry.downloaded_bytes),
            tr("downloads.bytes_of", "de"),
            human_bytes(total)
        ))
    } else if entry.downloaded_bytes > 0 {
        Some(human_bytes(entry.downloaded_bytes))
    } else {
        None
    }
}

/// Línea informativa de una entrada sin el estado: progreso, tamaño, velocidad o error humano.
pub fn entry_meta(entry: &DownloadEntry) -> String {
    let mut parts: Vec<String> = Vec::new();
    match entry.state {
        DownloadState::Queued => {
            if !entry.format_label.trim().is_empty() {
                parts.push(entry.format_label.trim().to_string());
            }
        }
        DownloadState::Running => {
            if let Some(percent) = percent_text(entry.fraction) {
                parts.push(percent);
            }
            if let Some(bytes) = bytes_text(entry) {
                parts.push(bytes);
            }
            if let Some(speed) = entry.speed_bps
                && speed.is_finite()
                && speed > 0.0
            {
                parts.push(human_speed(speed));
            }
        }
        DownloadState::Paused => {
            if let Some(percent) = percent_text(entry.fraction) {
                parts.push(percent);
            }
            if let Some(bytes) = bytes_text(entry) {
                parts.push(bytes);
            }
        }
        DownloadState::Completed => {
            if !entry.format_label.trim().is_empty() {
                parts.push(entry.format_label.trim().to_string());
            }
            let size = entry
                .file_path
                .as_ref()
                .and_then(|path| std::fs::metadata(path).ok())
                .map(|meta| meta.len())
                .filter(|len| *len > 0)
                .or(entry.total_bytes)
                .unwrap_or(entry.downloaded_bytes);
            if size > 0 {
                parts.push(human_bytes(size));
            }
        }
        DownloadState::Failed => parts.push(human_error(entry.error.as_deref())),
        DownloadState::Cancelled => {
            if let Some(bytes) = bytes_text(entry) {
                parts.push(bytes);
            }
        }
    }
    parts.join(" · ")
}

fn state_color(theme: &Theme, state: DownloadState) -> Rgba {
    match state {
        DownloadState::Running => theme.load,
        DownloadState::Paused => theme.warning(),
        DownloadState::Completed => theme.success(),
        DownloadState::Failed => theme.danger,
        DownloadState::Queued | DownloadState::Cancelled => theme.muted,
    }
}

/// Botón fantasma de texto: sin fondo salvo al pasar el cursor.
#[allow(clippy::too_many_arguments)]
fn ghost_text_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    size: f32,
    color: Rgba,
    hovered: bool,
    embedded: bool,
    destructive: bool,
) -> Result<()> {
    if hovered {
        let fill = if embedded {
            theme.glass_hover
        } else {
            theme.track
        };
        painter.rounded_rect(rect, rect.h / 2.0, fill)?;
    }
    let text_color = if destructive {
        theme.danger
    } else if hovered {
        theme.text
    } else {
        color
    };
    let fitted = ellipsize(painter, label, size, 600, (rect.w - 10.0).max(0.0));
    painter.text(
        &fitted,
        rect,
        TextStyle::new(size, 600, text_color, Align::Center),
    )
}

struct CategorizedLayout {
    /// Rectángulo de cada chip respecto al contenido de la lista (mismo índice que `formats`).
    rects: Vec<Option<Rect>>,
    /// Cabeceras de categoría: texto visible y posición vertical respecto al contenido.
    headers: Vec<(String, f32)>,
    height: f32,
}

#[allow(clippy::too_many_arguments)]
fn layout_format_chips(
    painter: &Painter<'_>,
    formats: &[DownloadFormat],
    max_w: f32,
    chip_h: f32,
    gap: f32,
    label_size: f32,
    meta_size: f32,
    header_h: f32,
    header_gap: f32,
    section_gap: f32,
) -> CategorizedLayout {
    let mut rects: Vec<Option<Rect>> = vec![None; formats.len()];
    let mut headers: Vec<(String, f32)> = Vec::new();
    let mut y = 0.0_f32;
    let mut index = 0usize;
    let mut first_section = true;
    while index < formats.len() {
        let category = FormatCategory::of(formats[index].kind);
        let start = index;
        while index < formats.len() && FormatCategory::of(formats[index].kind) == category {
            index += 1;
        }
        if !first_section {
            y += section_gap;
        }
        first_section = false;
        let caption = format!("{} · {}", category.label().to_uppercase(), index - start);
        headers.push((caption, y));
        y += header_h + header_gap;

        let mut x = 0.0_f32;
        for slot in start..index {
            let format = &formats[slot];
            let label = format_label(format);
            let meta = format_meta(format);
            let mut width = 20.0 + painter.measure_text(&label, label_size, 600);
            if !meta.is_empty() {
                width += 6.0 + painter.measure_text(&meta, meta_size, 500);
            }
            let width = width.min(max_w).max(1.0);
            if x > 0.0 && x + width > max_w + 0.01 {
                x = 0.0;
                y += chip_h + gap;
            }
            rects[slot] = Some(Rect::new(x, y, width, chip_h));
            x += width + gap;
        }
        y += chip_h;
    }
    CategorizedLayout {
        rects,
        headers,
        height: y,
    }
}

/// Dibuja el chip de un formato y devuelve si se pintó completo (para registrar la región).
#[allow(clippy::too_many_arguments)]
fn draw_format_chip(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    format: &DownloadFormat,
    selected: bool,
    hovered: bool,
    embedded: bool,
    label_size: f32,
    meta_size: f32,
) -> Result<()> {
    let radius = rect.h / 2.0;
    let (fill, stroke) = if selected {
        (theme.accent, theme.accent)
    } else {
        let base = if embedded {
            theme.glass_strong
        } else {
            theme.track
        };
        let fill = if hovered {
            if embedded {
                theme.glass_hover
            } else {
                blend_over(theme.track, Rgba(255, 255, 255, 28))
            }
        } else {
            base
        };
        (fill, theme.border)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !selected {
        painter.round_rect_stroke(rect, radius, 1.0, stroke)?;
    }
    let (label_color, meta_color) = if selected {
        (theme.on_accent, theme.on_accent.with_alpha(190))
    } else {
        (theme.text, theme.muted)
    };
    let inner = Rect::new(rect.x + 10.0, rect.y, (rect.w - 20.0).max(0.0), rect.h);
    if inner.w <= 0.0 {
        return Ok(());
    }
    painter.push_clip(inner);
    let label = format_label(format);
    let label_w = painter.measure_text(&label, label_size, 600);
    painter.text(
        &label,
        Rect::new(inner.x, inner.y, label_w.max(1.0) + 2.0, inner.h),
        TextStyle::new(label_size, 600, label_color, Align::Left),
    )?;
    let meta = format_meta(format);
    if !meta.is_empty() {
        painter.text(
            &meta,
            Rect::new(inner.x + label_w + 6.0, inner.y, inner.w, inner.h),
            TextStyle::new(meta_size, 500, meta_color, Align::Left),
        )?;
    }
    painter.pop_clip();
    Ok(())
}

struct ActionButton {
    action: RowAction,
    rect: Rect,
    icon: bool,
}

/// Dibuja una fila de descarga: icono por tipo, título legible, estado con color, progreso
/// y acciones contextuales (fantasma salvo "Abrir" de la última completada).
#[allow(clippy::too_many_arguments)]
fn draw_entry(
    painter: &mut Painter<'_>,
    theme: &Theme,
    hits: &mut Hits,
    rect: Rect,
    entry: &DownloadEntry,
    embedded: bool,
    latest_completed: Option<u64>,
    hover: Option<Region>,
    row_hovered: bool,
    viewport: Rect,
) -> Result<()> {
    let id = entry.id.0;
    if row_hovered {
        let fill = if embedded {
            theme.glass_hover.with_alpha(30)
        } else {
            theme.track
        };
        painter.rounded_rect(
            Rect::new(
                rect.x + 2.0,
                rect.y + 1.0,
                (rect.w - 4.0).max(0.0),
                (rect.h - 2.0).max(0.0),
            ),
            10.0,
            fill,
        )?;
    }
    let pad_l = if embedded { 10.0 } else { 12.0 };
    let badge = if embedded { 30.0 } else { 34.0 };
    let gap = if embedded { 10.0 } else { 12.0 };
    let text_x = rect.x + pad_l + badge + gap;
    let action_h = if embedded { 24.0 } else { 28.0 };
    let action_size = if embedded { 11.0 } else { 12.0 };
    let action_gap = if embedded { 4.0 } else { 6.0 };
    let actions = actions_for(entry);

    // Acciones alineadas a la derecha; se calculan antes para reservar el ancho del texto.
    let mut buttons: Vec<ActionButton> = Vec::new();
    let mut cursor_x = rect.x + rect.w - pad_l;
    for action in actions.iter().rev() {
        let icon = *action == RowAction::Reveal
            || (*action == RowAction::Remove && entry.state == DownloadState::Completed);
        let width = if icon {
            action_h
        } else {
            let label = action.label();
            (painter.measure_text(&label, action_size, 600) + if embedded { 18.0 } else { 22.0 })
                .max(44.0)
        };
        let button = Rect::new(
            cursor_x - width,
            rect.y + (rect.h - action_h) / 2.0,
            width,
            action_h,
        );
        cursor_x -= width + action_gap;
        buttons.push(ActionButton {
            action: *action,
            rect: button,
            icon,
        });
    }
    buttons.reverse();
    let actions_left = buttons
        .first()
        .map_or(rect.x + rect.w - pad_l, |button| button.rect.x);
    let text_w = (actions_left - if embedded { 8.0 } else { 10.0 } - text_x).max(20.0);

    // Icono por tipo con color semántico según el estado.
    let color = state_color(theme, entry.state);
    let badge_rect = Rect::new(
        rect.x + pad_l,
        rect.y + (rect.h - badge) / 2.0,
        badge,
        badge,
    );
    painter.rounded_rect(
        badge_rect,
        if embedded { 9.0 } else { 10.0 },
        color.with_alpha(if theme.is_light { 28 } else { 30 }),
    )?;
    painter.icon(
        kind_glyph(entry.kind),
        badge_rect,
        if embedded { 14.0 } else { 16.0 },
        color,
        Align::Center,
    )?;

    let title = entry_title(entry);
    let meta = entry_meta(entry);
    let source = entry_source(entry);
    let has_bar = matches!(entry.state, DownloadState::Running | DownloadState::Paused);
    let has_source = source.is_some();
    let title_size = if embedded { 12.5 } else { 13.5 };
    let meta_size = if embedded { 11.0 } else { 11.5 };
    let source_size = if embedded { 10.0 } else { 10.5 };
    let (title_y, meta_y, source_y, bar_y) = if has_bar || has_source {
        (
            rect.y + if embedded { 5.0 } else { 7.0 },
            rect.y + if embedded { 21.5 } else { 26.0 },
            rect.y + if embedded { 36.0 } else { 43.0 },
            rect.y + rect.h - if embedded { 6.0 } else { 8.0 },
        )
    } else {
        (
            rect.y + if embedded { 10.0 } else { 13.0 },
            rect.y + if embedded { 28.0 } else { 34.0 },
            0.0,
            0.0,
        )
    };

    let fitted_title = ellipsize(painter, &title, title_size, 600, text_w);
    painter.text(
        &fitted_title,
        Rect::new(text_x, title_y, text_w, 17.0),
        TextStyle::new(title_size, 600, theme.text, Align::Left),
    )?;

    // Línea de estado (color semántico) + detalle atenuado.
    let state_text = state_label(entry.state);
    let state_w = painter.measure_text(&state_text, meta_size, 600);
    let meta_rect = Rect::new(text_x, meta_y, text_w, 16.0);
    painter.push_clip(meta_rect);
    painter.text(
        &state_text,
        Rect::new(text_x, meta_y, state_w + 2.0, 16.0),
        TextStyle::new(meta_size, 600, color, Align::Left),
    )?;
    if !meta.is_empty() {
        let rest_rect = Rect::new(text_x + state_w, meta_y, (text_w - state_w).max(0.0), 16.0);
        let rest = ellipsize(painter, &format!(" · {meta}"), meta_size, 400, rest_rect.w);
        painter.text(
            &rest,
            rest_rect,
            TextStyle::new(meta_size, 400, theme.muted, Align::Left),
        )?;
    }
    painter.pop_clip();

    if let Some(source) = source {
        let fitted_source = ellipsize(painter, &source, source_size, 400, text_w);
        painter.text(
            &fitted_source,
            Rect::new(text_x, source_y, text_w, 14.0),
            TextStyle::new(source_size, 400, theme.muted_faint, Align::Left),
        )?;
    }

    if has_bar {
        let bar = Rect::new(text_x, bar_y, text_w, if embedded { 3.5 } else { 4.5 });
        let phase = (now_ms() % 1400) as f32 / 1400.0;
        match entry.state {
            DownloadState::Running => widgets::progress_colored(
                painter,
                bar,
                entry.fraction,
                phase,
                theme.track,
                theme.load,
            )?,
            _ => widgets::progress_colored(
                painter,
                bar,
                Some(entry.fraction.unwrap_or(0.0).clamp(0.0, 1.0)),
                0.0,
                theme.track,
                theme.muted,
            )?,
        }
    }

    for button in &buttons {
        let action = button.action;
        let hovered =
            hover.is_some_and(|region| region.id == action.region_id() && region.extra == id);
        let highlighted = action == RowAction::Open && latest_completed == Some(id);
        if highlighted {
            painter.rounded_rect(button.rect, action_h / 2.0, theme.accent)?;
            if hovered {
                painter.round_rect_stroke(button.rect, action_h / 2.0, 1.0, theme.text)?;
            }
            let label = action.label();
            let fitted = ellipsize(
                painter,
                &label,
                action_size,
                600,
                (button.rect.w - 12.0).max(0.0),
            );
            painter.text(
                &fitted,
                button.rect,
                TextStyle::new(action_size, 600, theme.on_accent, Align::Center),
            )?;
        } else {
            if hovered {
                let fill = if embedded {
                    theme.glass_hover
                } else {
                    theme.track
                };
                painter.rounded_rect(button.rect, action_h / 2.0, fill)?;
            }
            let color = if action.destructive() {
                theme.danger
            } else {
                theme.text
            };
            if button.icon {
                let glyph = match action {
                    RowAction::Reveal => GLYPH_FOLDER,
                    _ => GLYPH_TRASH,
                };
                painter.icon(
                    glyph,
                    button.rect,
                    if embedded { 13.0 } else { 15.0 },
                    color,
                    Align::Center,
                )?;
            } else {
                let label = action.label();
                let fitted = ellipsize(
                    painter,
                    &label,
                    action_size,
                    600,
                    (button.rect.w - if embedded { 10.0 } else { 14.0 }).max(0.0),
                );
                painter.text(
                    &fitted,
                    button.rect,
                    TextStyle::new(action_size, 600, color, Align::Center),
                )?;
            }
        }
        let top = button.rect.y.max(viewport.y);
        let bottom = (button.rect.y + button.rect.h).min(viewport.y + viewport.h);
        if bottom > top {
            hits.add_painted(
                painter,
                action.region_id(),
                Rect::new(button.rect.x, top, button.rect.w, bottom - top),
                id,
            );
        }
    }
    Ok(())
}

fn draw_group_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    caption: &str,
    count: usize,
    embedded: bool,
) -> Result<()> {
    let size = if embedded { 10.0 } else { 10.5 };
    let text = format!("{} · {}", caption.to_uppercase(), count);
    painter.text(
        &text,
        rect,
        TextStyle::new(size, 600, theme.muted_faint, Align::Left),
    )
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
    probe_retry_after_discard: bool,
    pending_probe: Option<String>,
    probe_url: Option<String>,
    formats: Vec<DownloadFormat>,
    selected_format: Option<usize>,
    formats_scroll: f32,
    formats_view_h: f32,
    formats_content_h: f32,
    /// Posición vertical (inicio, fin) de cada chip de formato respecto a la lista.
    format_chip_tops: Vec<(f32, f32)>,
    error: Option<String>,
    list_scroll: f32,
    list_view_h: f32,
    list_content_h: f32,
    wheel_focus: WheelTarget,
    has_active: bool,
    hover: Option<Region>,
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
            probe_retry_after_discard: false,
            pending_probe: None,
            probe_url: None,
            formats: Vec::new(),
            selected_format: None,
            formats_scroll: 0.0,
            formats_view_h: 0.0,
            formats_content_h: 0.0,
            format_chip_tops: Vec::new(),
            error: None,
            list_scroll: 0.0,
            list_view_h: 0.0,
            list_content_h: 0.0,
            wheel_focus: WheelTarget::Downloads,
            has_active,
            hover: None,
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

    /// Verdadero si el análisis en curso debe mostrarse (no está cancelado esperando descarte).
    fn analyzing(&self) -> bool {
        self.probing && !self.probe_ignore
    }

    /// Carpeta de destino actual de las nuevas descargas.
    pub fn download_dir(&self) -> PathBuf {
        self.engine.download_dir()
    }

    /// Cambia la carpeta de destino de las nuevas descargas (las ya encoladas conservan la suya).
    pub fn set_download_dir(&mut self, dir: PathBuf) {
        self.engine.set_download_dir(dir);
    }

    /// Borra rápido el campo de URL: texto, formatos, error y estado de análisis. Si hay una
    /// sonda en vuelo, su resultado tardío se descarta; el campo queda listo para pegar.
    pub fn clear_url(&mut self) -> bool {
        let had_content = !self.url.edit.text().is_empty()
            || !self.formats.is_empty()
            || self.error.is_some()
            || self.probing
            || self.pending_probe.is_some()
            || self.probe_url.is_some();
        let _ = self.url.edit.clear();
        self.url.scroll = 0.0;
        self.url.blink_on = true;
        self.reset_formats();
        self.error = None;
        self.probe_retry_after_discard = false;
        self.wheel_focus = WheelTarget::Downloads;
        self.cancel_probe_request();
        self.hover = None;
        had_content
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

    /// Región bajo el cursor en la última vista dibujada (para pruebas y depuración).
    pub fn hovered_region(&self) -> Option<Region> {
        self.hover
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
            if std::mem::take(&mut self.probe_retry_after_discard) {
                self.start_probe();
            }
            return;
        }
        self.probe_retry_after_discard = false;
        match result {
            Ok(mut formats) if !formats.is_empty() => {
                sort_formats(&mut formats);
                self.selected_format = default_selection(&formats);
                self.formats = formats;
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
                dux_core::logging::warn(&format!("análisis de descarga falló: {message}"));
                self.formats.clear();
                self.selected_format = None;
                self.probe_url = None;
                self.error = Some(human_probe_error(&message));
            }
        }
    }

    fn reset_formats(&mut self) {
        self.formats.clear();
        self.selected_format = None;
        self.formats_scroll = 0.0;
        self.format_chip_tops.clear();
        self.probe_url = None;
    }

    /// Cancela un análisis aún no entregado o marca para descartar el que está en vuelo.
    fn cancel_probe_request(&mut self) {
        if self.pending_probe.take().is_some() {
            self.probing = false;
            self.probe_ignore = false;
            self.probe_retry_after_discard = false;
            self.probe_url = None;
        } else if self.probing {
            self.probe_ignore = true;
        }
    }

    fn on_url_changed(&mut self) {
        self.reset_formats();
        self.error = None;
        self.probe_retry_after_discard = false;
        self.wheel_focus = WheelTarget::Downloads;
        self.cancel_probe_request();
    }

    fn start_probe(&mut self) -> bool {
        if self.probing {
            // Si la sonda en vuelo está cancelada, este análisis se lanza al descartar su resultado.
            if self.probe_ignore {
                self.probe_retry_after_discard = true;
            }
            return false;
        }
        let url = self.url.edit.text().trim().to_string();
        if url.is_empty() {
            self.error = Some(tr(
                "downloads.error.empty_url",
                "Escribe un enlace para analizar",
            ));
            return true;
        }
        self.probing = true;
        self.probe_ignore = false;
        self.probe_retry_after_discard = false;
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
        if let Some(&(top, bottom)) = self.format_chip_tops.get(next) {
            let visible_h = self.formats_view_h.max(0.0);
            if top < self.formats_scroll {
                self.formats_scroll = top;
            } else if visible_h > 0.0 && bottom > self.formats_scroll + visible_h {
                self.formats_scroll = bottom - visible_h;
            }
            let max_scroll = (self.formats_content_h - visible_h).max(0.0);
            self.formats_scroll = if self.formats_scroll.is_finite() {
                self.formats_scroll.clamp(0.0, max_scroll)
            } else {
                0.0
            };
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

    /// Pide repintado periódico mientras haya descargas activas o un análisis en curso.
    pub fn wants_ticks(&self) -> bool {
        self.has_active || self.probing || self.pending_probe.is_some()
    }

    /// Actualiza el indicador de actividad (la lista se lee del motor en cada dibujo).
    pub fn tick(&mut self) {
        self.has_active = engine_has_active(&self.engine);
    }

    /// Actualiza la región bajo el cursor para pintar el resaltado. Devuelve si cambió.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hit = self.hits.hit(x, y);
        if hit == self.hover {
            return false;
        }
        self.hover = hit;
        true
    }

    fn perform_row_action(&mut self, id: DownloadId, action: RowAction) -> Option<PanelAction> {
        match action {
            RowAction::Pause => {
                self.engine.pause(id);
            }
            RowAction::Resume => {
                self.engine.resume(id);
            }
            RowAction::Cancel => {
                self.engine.cancel(id);
            }
            RowAction::Retry => {
                self.engine.retry(id);
            }
            RowAction::Remove => {
                self.engine.remove(id);
            }
            RowAction::Open => {
                let entry = self.engine.entry(id)?;
                let path = entry.file_path?;
                return Some(PanelAction::Open(path.to_string_lossy().into_owned()));
            }
            RowAction::Reveal => {
                let entry = self.engine.entry(id)?;
                let path = entry.file_path?;
                let folder = path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| entry.output_dir.clone());
                return Some(PanelAction::Open(folder.to_string_lossy().into_owned()));
            }
        }
        None
    }

    /// Ejecuta una acción de fila sobre una descarga. Devuelve la acción que debe atender la
    /// aplicación (`Open` del archivo o de su carpeta) si procede.
    pub fn row_action(&mut self, id: DownloadId, action: RowAction) -> Option<PanelAction> {
        let result = self.perform_row_action(id, action);
        self.has_active = engine_has_active(&self.engine);
        self.wheel_focus = WheelTarget::Downloads;
        result
    }

    /// Aplica un clic en coordenadas del panel usando las regiones de la última vista dibujada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let Some(hit) = self.hits.hit(x, y) else {
            self.wheel_focus = WheelTarget::Downloads;
            return None;
        };
        match hit.id {
            URL => {}
            CLEAR_URL => {
                self.clear_url();
            }
            ANALYZE | RETRY_PROBE => {
                self.start_probe();
            }
            FOLDER => {
                return Some(PanelAction::PickFolder);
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
            ROW | PAUSE | RESUME | CANCEL | RETRY | REMOVE | OPEN | REVEAL => {
                self.wheel_focus = WheelTarget::Downloads;
                let id = DownloadId(hit.extra);
                let action = match hit.id {
                    PAUSE => Some(RowAction::Pause),
                    RESUME => Some(RowAction::Resume),
                    CANCEL => Some(RowAction::Cancel),
                    RETRY => Some(RowAction::Retry),
                    REMOVE => Some(RowAction::Remove),
                    OPEN => Some(RowAction::Open),
                    REVEAL => Some(RowAction::Reveal),
                    _ => None,
                };
                if let Some(action) = action
                    && let Some(result) = self.perform_row_action(id, action)
                {
                    self.has_active = engine_has_active(&self.engine);
                    return Some(result);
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
                0x0D => {
                    if !self.formats.is_empty() && !self.probing {
                        return self.enqueue_selected();
                    }
                    return self.start_probe();
                }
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
        let formats_overflow = self.formats_content_h > self.formats_view_h + 0.5;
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

    /// Pega texto en la caja de URL. Un enlace http(s) completo sustituye el contenido
    /// anterior y se analiza automáticamente.
    pub fn paste(&mut self, text: &str) -> bool {
        let url_like = is_http_url_text(text);
        if url_like {
            let _ = self.url.edit.select_all();
        }
        let changed = self.url.edit.paste(text);
        if changed {
            self.on_url_changed();
        }
        if url_like && is_http_url_text(self.url.edit.text()) {
            if self.probing {
                // Hay un análisis en vuelo que se descartará; se relanza al recibirlo.
                self.probe_ignore = true;
                self.probe_retry_after_discard = true;
            } else {
                self.start_probe();
            }
            return true;
        }
        changed
    }

    /// Texto seleccionado en la caja de URL.
    pub fn copy(&self) -> Option<String> {
        self.url.edit.copy()
    }

    /// Verdadero si la caja de URL está enfocada (siempre en este panel).
    pub fn is_typing(&self) -> bool {
        true
    }

    /// Enciende o apaga el cursor de la caja de URL (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.url.blink_on = on;
    }

    /// Dibuja la vista completa en `size` DIPs (ventana opcional de 760x480).
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_view(painter, theme, size, false)
    }

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera, control desde (0, 0),
    /// tarjetas de vidrio y filas/acciones compactas. Registra las mismas regiones.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        self.draw_view(painter, theme, size, true)
    }

    #[allow(clippy::too_many_lines)]
    fn draw_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Result<()> {
        // Los eventos solo avisan a la aplicación; la lista se lee del motor en cada dibujo.
        while self.events.try_recv().is_ok() {}

        let (width, height) = size;
        let hover = self.hover;
        self.hits.clear();

        if !embedded {
            draw_header(
                painter,
                theme,
                GLYPH_DOWNLOAD,
                &tr("downloads.title", "Descargas"),
                &tr(
                    "downloads.subtitle",
                    "Analiza enlaces y gestiona tus descargas",
                ),
                width,
            )?;
        }

        let margin = if embedded { EMBED_PAD } else { 24.0 };
        let inner_w = (width - margin * 2.0).max(0.0);
        if inner_w < 220.0 || height < if embedded { 160.0 } else { 300.0 } {
            return Ok(());
        }

        let entries = self.engine.list();
        self.has_active = entries
            .iter()
            .any(|entry| matches!(entry.state, DownloadState::Queued | DownloadState::Running));
        let latest_completed: Option<u64> = entries
            .iter()
            .find(|entry| entry.state == DownloadState::Completed && entry.file_path.is_some())
            .map(|entry| entry.id.0);
        let active: Vec<&DownloadEntry> = entries
            .iter()
            .filter(|entry| entry.state.is_active())
            .collect();
        let terminal: Vec<&DownloadEntry> = entries
            .iter()
            .filter(|entry| entry.state.is_terminal())
            .collect();

        let url_y = if embedded { 0.0 } else { WIN_HEADER_BOTTOM };
        let url_h = if embedded { EMBED_URL_H } else { WIN_URL_H };
        let status_y = url_y + url_h + if embedded { 4.0 } else { 8.0 };
        let status_h = if embedded {
            EMBED_STATUS_H
        } else {
            WIN_STATUS_H
        };
        let content_top = status_y + status_h + if embedded { 4.0 } else { 8.0 };
        let bottom = height - if embedded { 2.0 } else { 20.0 };
        if bottom - content_top < 40.0 {
            return Ok(());
        }

        // Fila superior: campo de URL (con X discreta para borrar cuando hay texto) y "Analizar".
        let analyze_w = if embedded { 88.0 } else { 104.0 };
        let row_gap = if embedded { 6.0 } else { 8.0 };
        let has_url_text = !self.url.edit.text().is_empty();
        let clear_w = if embedded { 26.0 } else { 30.0 };
        let clear_h = if embedded { 24.0 } else { 28.0 };
        let clear_gap = if embedded { 4.0 } else { 6.0 };
        let clear_slot = if has_url_text {
            clear_w + clear_gap
        } else {
            0.0
        };
        let url_w = (inner_w - analyze_w - row_gap - clear_slot).max(80.0);
        let url_rect = Rect::new(margin, url_y, url_w, url_h);
        let placeholder = tr("downloads.url_placeholder", "Pega o escribe un enlace");
        let mut field_theme = *theme;
        if embedded {
            field_theme.card = blend_over(theme.card, theme.glass_strong);
        }
        self.url.draw(
            painter,
            &field_theme,
            URL,
            url_rect,
            true,
            Some(&placeholder),
        )?;
        self.hits.add(URL, url_rect, 0);

        if has_url_text {
            let clear_rect = Rect::new(
                margin + url_w + clear_gap,
                url_y + (url_h - clear_h) / 2.0,
                clear_w,
                clear_h,
            );
            let clear_hovered =
                hover.is_some_and(|region| region.id == CLEAR_URL && region.extra == 0);
            if clear_hovered {
                let fill = if embedded {
                    theme.glass_hover
                } else {
                    theme.track
                };
                painter.rounded_rect(clear_rect, clear_h / 2.0, fill)?;
            }
            painter.icon(
                GLYPH_CLEAR,
                clear_rect,
                if embedded { 10.0 } else { 11.0 },
                if clear_hovered {
                    theme.text
                } else {
                    theme.muted
                },
                Align::Center,
            )?;
            self.hits.add_painted(painter, CLEAR_URL, clear_rect, 0);
        }

        let analyze_h = if embedded { 32.0 } else { 36.0 };
        let analyze_rect = Rect::new(
            margin + inner_w - analyze_w,
            url_y + (url_h - analyze_h) / 2.0,
            analyze_w,
            analyze_h,
        );
        let analyze_hovered = hover.is_some_and(|region| region.id == ANALYZE && region.extra == 0);
        let analyzing = self.analyzing();
        let analyze_label = if analyzing {
            tr("downloads.probing_short", "Analizando…")
        } else {
            tr("downloads.analyze", "Analizar")
        };
        let (analyze_fill, analyze_color) = if analyzing {
            (theme.track, theme.muted)
        } else if analyze_hovered {
            (theme.glass_hover, theme.text)
        } else {
            (theme.glass_strong, theme.text)
        };
        painter.rounded_rect(analyze_rect, analyze_h / 2.0, analyze_fill)?;
        painter.round_rect_stroke(analyze_rect, analyze_h / 2.0, 1.0, theme.border)?;
        let analyze_size = if embedded { 11.5 } else { 12.5 };
        let fitted_analyze = ellipsize(
            painter,
            &analyze_label,
            analyze_size,
            600,
            (analyze_w - 14.0).max(0.0),
        );
        painter.text(
            &fitted_analyze,
            analyze_rect,
            TextStyle::new(analyze_size, 600, analyze_color, Align::Center),
        )?;
        self.hits.add_painted(painter, ANALYZE, analyze_rect, 0);

        // Línea de estado: error con Reintentar, análisis en curso o formatos encontrados.
        let status_rect = Rect::new(margin + 2.0, status_y, (inner_w - 4.0).max(0.0), status_h);
        let status_size = if embedded { 11.5 } else { 12.0 };
        if let Some(error) = &self.error {
            let retry_label = tr("downloads.action.retry", "Reintentar");
            let can_retry = !self.url.edit.text().trim().is_empty() && !self.probing;
            let retry_size = if embedded { 11.0 } else { 11.5 };
            let retry_w = if can_retry {
                (painter.measure_text(&retry_label, retry_size, 600) + 18.0).max(58.0)
            } else {
                0.0
            };
            let retry_rect = Rect::new(
                status_rect.x + status_rect.w - retry_w,
                status_y - 2.0,
                retry_w,
                status_h + 4.0,
            );
            let text_w =
                (status_rect.w - 18.0 - if can_retry { retry_w + 6.0 } else { 0.0 }).max(0.0);
            painter.icon(
                GLYPH_ERROR,
                Rect::new(status_rect.x, status_y, 14.0, status_h),
                12.0,
                theme.danger,
                Align::Left,
            )?;
            let fitted = ellipsize(painter, error, status_size, 500, text_w);
            painter.text(
                &fitted,
                Rect::new(status_rect.x + 18.0, status_y, text_w, status_h),
                TextStyle::new(status_size, 500, theme.danger, Align::Left),
            )?;
            if can_retry {
                let hovered =
                    hover.is_some_and(|region| region.id == RETRY_PROBE && region.extra == 0);
                ghost_text_button(
                    painter,
                    theme,
                    retry_rect,
                    &retry_label,
                    retry_size,
                    theme.muted,
                    hovered,
                    embedded,
                    false,
                )?;
                self.hits.add_painted(painter, RETRY_PROBE, retry_rect, 0);
            }
        } else if analyzing {
            let angle = (now_ms() % 900) as f32 / 900.0 * 360.0;
            let center = (status_rect.x + 7.0, status_y + status_h / 2.0);
            painter.arc(center, 5.0, angle, 270.0, 1.7, theme.load)?;
            let label = tr("downloads.searching", "Buscando formatos…");
            painter.text(
                &label,
                Rect::new(
                    status_rect.x + 20.0,
                    status_y,
                    (status_rect.w - 20.0).max(0.0),
                    status_h,
                ),
                TextStyle::new(status_size, 500, theme.muted, Align::Left),
            )?;
        } else if !self.formats.is_empty() {
            let text = format!(
                "{}: {}",
                tr("downloads.formats_available", "Formatos disponibles"),
                self.formats.len()
            );
            painter.text(
                &text,
                status_rect,
                TextStyle::new(status_size - 0.5, 400, theme.muted, Align::Left),
            )?;
        }

        // Tarjeta de formatos (solo mientras haya un análisis con resultados).
        let mut content_y = content_top;
        if !self.formats.is_empty() {
            let chip_h = if embedded { EMBED_CHIP_H } else { WIN_CHIP_H };
            let inner_pad = if embedded { 10.0 } else { 14.0 };
            let chips_w = (inner_w - inner_pad * 2.0).max(0.0);
            let label_size = if embedded { 11.0 } else { 12.0 };
            let meta_size = if embedded { 10.0 } else { 11.0 };
            let cat_h = if embedded {
                EMBED_FORMAT_CAT_H
            } else {
                WIN_FORMAT_CAT_H
            };
            let cat_gap = if embedded {
                EMBED_FORMAT_CAT_GAP
            } else {
                WIN_FORMAT_CAT_GAP
            };
            let section_gap = if embedded {
                EMBED_FORMAT_SECTION_GAP
            } else {
                WIN_FORMAT_SECTION_GAP
            };
            let max_view_h = if embedded {
                EMBED_FORMAT_VIEW_H
            } else {
                WIN_FORMAT_VIEW_H
            };
            let layout = layout_format_chips(
                painter,
                &self.formats,
                chips_w,
                chip_h,
                CHIP_GAP,
                label_size,
                meta_size,
                cat_h,
                cat_gap,
                section_gap,
            );
            let view_h = layout.height.min(max_view_h).max(1.0);
            self.formats_view_h = view_h;
            self.formats_content_h = layout.height;
            self.format_chip_tops = layout
                .rects
                .iter()
                .map(|rect| rect.map_or((0.0, 0.0), |rect| (rect.y, rect.y + rect.h)))
                .collect();
            let max_scroll = (layout.height - view_h).max(0.0);
            self.formats_scroll = if self.formats_scroll.is_finite() {
                self.formats_scroll.clamp(0.0, max_scroll)
            } else {
                0.0
            };
            let pad_top = if embedded { 5.0 } else { 8.0 };
            let header_h = if embedded {
                EMBED_FORMAT_HEADER
            } else {
                WIN_FORMAT_HEADER
            };
            let bottom_pad = if embedded { 6.0 } else { 10.0 };
            let card_h = pad_top + header_h + view_h + bottom_pad;
            let card = Rect::new(margin, content_top, inner_w, card_h);
            if embedded {
                glass_card(painter, theme, card, CORNER)?;
            } else {
                painter.rounded_rect(card, 16.0, theme.card)?;
            }

            let dl_w = if embedded { 78.0 } else { 96.0 };
            let dl_h = if embedded { 24.0 } else { 28.0 };
            let dl_rect = Rect::new(
                card.x + card.w - inner_pad - dl_w,
                card.y + pad_top + (header_h - dl_h) / 2.0,
                dl_w,
                dl_h,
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
            painter.rounded_rect(dl_rect, dl_h / 2.0, btn_fill)?;
            let download_label = tr("downloads.download", "Descargar");
            let fitted_download = ellipsize(
                painter,
                &download_label,
                if embedded { 11.5 } else { 12.5 },
                600,
                (dl_w - 14.0).max(0.0),
            );
            painter.text(
                &fitted_download,
                dl_rect,
                TextStyle::new(
                    if embedded { 11.5 } else { 12.5 },
                    600,
                    btn_color,
                    Align::Center,
                ),
            )?;
            self.hits.add_painted(painter, DOWNLOAD, dl_rect, 0);

            let title_x = card.x + inner_pad + 2.0;
            let title_w = (dl_rect.x - 8.0 - title_x).max(0.0);
            let title_size = if embedded { 12.0 } else { 13.0 };
            let title = ellipsize(
                painter,
                &tr("downloads.formats_title", "Formatos"),
                title_size,
                600,
                title_w,
            );
            painter.text(
                &title,
                Rect::new(title_x, card.y + pad_top, title_w, header_h),
                TextStyle::new(title_size, 600, theme.text, Align::Left),
            )?;

            let list_rect = Rect::new(
                card.x + inner_pad,
                card.y + pad_top + header_h,
                chips_w,
                view_h,
            );
            painter.push_clip(list_rect);
            let cat_size = if embedded { 9.0 } else { 9.5 };
            for (caption, header_top) in &layout.headers {
                let y = list_rect.y + *header_top - self.formats_scroll;
                if y + cat_h <= list_rect.y || y >= list_rect.y + list_rect.h {
                    continue;
                }
                painter.text(
                    caption,
                    Rect::new(list_rect.x, y, list_rect.w, cat_h),
                    TextStyle::new(cat_size, 700, theme.muted_faint, Align::Left),
                )?;
            }
            for (index, format) in self.formats.iter().enumerate() {
                let Some(rel) = layout.rects.get(index).copied().flatten() else {
                    continue;
                };
                let chip = Rect::new(
                    list_rect.x + rel.x,
                    list_rect.y + rel.y - self.formats_scroll,
                    rel.w,
                    rel.h,
                );
                if chip.y + chip.h <= list_rect.y || chip.y >= list_rect.y + list_rect.h {
                    continue;
                }
                let selected = self.selected_format == Some(index);
                let hovered =
                    hover.is_some_and(|region| region.id == FORMAT && region.extra == index as u64);
                draw_format_chip(
                    painter, theme, chip, format, selected, hovered, embedded, label_size,
                    meta_size,
                )?;
                let top = chip.y.max(list_rect.y);
                let bottom = (chip.y + chip.h).min(list_rect.y + list_rect.h);
                self.hits.add_painted(
                    painter,
                    FORMAT,
                    Rect::new(chip.x, top, chip.w, (bottom - top).max(0.0)),
                    index as u64,
                );
            }
            painter.pop_clip();
            if max_scroll > 0.0 {
                let track = list_rect.h;
                let content = layout.height;
                let thumb = (track * track / content).clamp(18.0_f32.min(track), track);
                let y = list_rect.y + (track - thumb) * (self.formats_scroll / max_scroll);
                painter.rounded_rect(
                    Rect::new(list_rect.x + list_rect.w - 4.0, y, 4.0, thumb),
                    2.0,
                    theme.muted.with_alpha(110),
                )?;
            }
            content_y = content_top + card_h + SECTION_GAP;
        } else {
            self.formats_view_h = 0.0;
            self.formats_content_h = 0.0;
            self.formats_scroll = 0.0;
            self.format_chip_tops.clear();
        }

        // Tarjeta de descargas: grupo "En curso" y después "Historial".
        let card_h = (bottom - content_y).max(0.0);
        if card_h < 44.0 {
            return Ok(());
        }
        let card = Rect::new(margin, content_y, inner_w, card_h);
        if embedded {
            glass_card(painter, theme, card, CORNER)?;
        } else {
            painter.rounded_rect(card, 16.0, theme.card)?;
        }
        let header_h = if embedded {
            EMBED_CARD_HEADER
        } else {
            WIN_CARD_HEADER
        };
        let card_pad = if embedded { 12.0 } else { 16.0 };
        let list_title = tr("downloads.list_heading", "Descargas");
        let list_title_size = if embedded { 12.0 } else { 13.0 };
        let list_title_w = painter.measure_text(&list_title, list_title_size, 600);
        painter.text(
            &list_title,
            Rect::new(
                card.x + card_pad,
                card.y + 2.0,
                list_title_w + 2.0,
                header_h - 4.0,
            ),
            TextStyle::new(list_title_size, 600, theme.text, Align::Left),
        )?;

        // Botón de limpiar historial (si lo hay), pegado a la derecha de la cabecera.
        let clear_left = if !terminal.is_empty() {
            let clear_label = tr("downloads.clear_history", "Limpiar historial");
            let clear_size = if embedded { 11.0 } else { 11.5 };
            let clear_w = (painter.measure_text(&clear_label, clear_size, 600) + 20.0).max(74.0);
            let clear_h = if embedded { 24.0 } else { 28.0 };
            let clear_rect = Rect::new(
                card.x + card.w - card_pad - clear_w,
                card.y + (header_h - clear_h) / 2.0,
                clear_w,
                clear_h,
            );
            let hovered =
                hover.is_some_and(|region| region.id == CLEAR_HISTORY && region.extra == 0);
            ghost_text_button(
                painter,
                theme,
                clear_rect,
                &clear_label,
                clear_size,
                theme.muted,
                hovered,
                embedded,
                false,
            )?;
            self.hits.add_painted(painter, CLEAR_HISTORY, clear_rect, 0);
            clear_rect.x
        } else {
            card.x + card.w - card_pad
        };

        // Carpeta de destino de las nuevas descargas: icono, "Guardar en: <ruta>" y "Cambiar".
        // Toda la zona es clicable y abre el diálogo de carpetas; la ruta se recorta por el
        // principio para conservar el nombre de la carpeta final.
        let folder_x = card.x + card_pad + list_title_w + if embedded { 10.0 } else { 12.0 };
        let folder_right = clear_left - 6.0;
        let folder_h = if embedded {
            EMBED_FOLDER_H
        } else {
            WIN_FOLDER_H
        };
        let folder_rect = Rect::new(
            folder_x,
            card.y + (header_h - folder_h) / 2.0,
            (folder_right - folder_x).max(0.0),
            folder_h,
        );
        if folder_rect.w >= 110.0 {
            let folder_hovered =
                hover.is_some_and(|region| region.id == FOLDER && region.extra == 0);
            if folder_hovered {
                painter.rounded_rect(
                    folder_rect,
                    folder_h / 2.0,
                    if embedded {
                        theme.glass_hover
                    } else {
                        theme.track
                    },
                )?;
            }
            let folder_size = if embedded { 10.5 } else { 11.5 };
            let folder_icon = folder_h - if embedded { 8.0 } else { 9.0 };
            painter.icon(
                GLYPH_FOLDER,
                Rect::new(folder_rect.x + 5.0, folder_rect.y, folder_icon, folder_h),
                folder_icon * 0.82,
                if folder_hovered {
                    theme.text
                } else {
                    theme.muted
                },
                Align::Center,
            )?;
            let change_label = tr("downloads.folder.change", "Cambiar");
            let change_w = (painter.measure_text(&change_label, folder_size, 600) + 16.0).max(50.0);
            let change_rect = Rect::new(
                folder_rect.x + folder_rect.w - change_w - 4.0,
                folder_rect.y,
                change_w,
                folder_h,
            );
            let label = format!("{}:", tr("downloads.folder.label", "Guardar en"));
            let text_x = folder_rect.x + 5.0 + folder_icon + 5.0;
            let label_w = painter.measure_text(&label, folder_size, 500) + 4.0;
            let path_x = text_x + label_w;
            let path_w = (change_rect.x - 4.0 - path_x).max(0.0);
            painter.text(
                &label,
                Rect::new(text_x, folder_rect.y, label_w, folder_h),
                TextStyle::new(folder_size, 500, theme.muted_faint, Align::Left),
            )?;
            if path_w > 0.0 {
                let dir_text = self.engine.download_dir().display().to_string();
                let path = ellipsize_start(painter, &dir_text, folder_size, 500, path_w);
                painter.text(
                    &path,
                    Rect::new(path_x, folder_rect.y, path_w, folder_h),
                    TextStyle::new(folder_size, 500, theme.muted, Align::Left),
                )?;
            }
            painter.text(
                &change_label,
                change_rect,
                TextStyle::new(
                    folder_size,
                    600,
                    if folder_hovered {
                        theme.text
                    } else {
                        theme.muted
                    },
                    Align::Center,
                ),
            )?;
            self.hits.add_painted(painter, FOLDER, folder_rect, 0);
        }

        let list_rect = Rect::new(
            card.x + 6.0,
            card.y + header_h,
            (card.w - 12.0).max(0.0),
            (card.h - header_h - 6.0).max(0.0),
        );
        self.list_view_h = list_rect.h;

        if entries.is_empty() {
            self.list_content_h = 0.0;
            self.list_scroll = 0.0;
            let total_h = 26.0 + 8.0 + 18.0 + 4.0 + 15.0;
            let top = list_rect.y + ((list_rect.h - total_h) * 0.5).max(0.0);
            let center_x = list_rect.x + list_rect.w / 2.0;
            painter.icon(
                GLYPH_DOWNLOAD,
                Rect::new(center_x - 20.0, top, 40.0, 26.0),
                24.0,
                theme.muted_faint,
                Align::Center,
            )?;
            let (empty_title, empty_hint) = if self.formats.is_empty() {
                (
                    tr("downloads.empty_title", "Pega un enlace para descargarlo"),
                    tr("downloads.empty_hint", "Ej.: https://ejemplo.com/video.mp4"),
                )
            } else {
                (
                    tr("downloads.empty_pending_title", "Aún no hay descargas"),
                    tr(
                        "downloads.empty_pending_hint",
                        "Elige una calidad y pulsa Descargar",
                    ),
                )
            };
            let fitted = ellipsize(
                painter,
                &empty_title,
                13.0,
                600,
                (list_rect.w - 24.0).max(0.0),
            );
            painter.text(
                &fitted,
                Rect::new(
                    list_rect.x + 12.0,
                    top + 34.0,
                    (list_rect.w - 24.0).max(0.0),
                    18.0,
                ),
                TextStyle::new(13.0, 600, theme.text, Align::Center),
            )?;
            let fitted_hint = ellipsize(
                painter,
                &empty_hint,
                11.5,
                400,
                (list_rect.w - 24.0).max(0.0),
            );
            painter.text(
                &fitted_hint,
                Rect::new(
                    list_rect.x + 12.0,
                    top + 56.0,
                    (list_rect.w - 24.0).max(0.0),
                    15.0,
                ),
                TextStyle::new(11.5, 400, theme.muted, Align::Center),
            )?;
            return Ok(());
        }

        let row_h = if embedded { EMBED_ROW_H } else { WIN_ROW_H };
        let group_h = if embedded { EMBED_GROUP_H } else { WIN_GROUP_H };
        let mut content_h = 0.0;
        if !active.is_empty() {
            content_h += group_h + active.len() as f32 * row_h;
        }
        if !terminal.is_empty() {
            content_h += group_h + terminal.len() as f32 * row_h;
        }
        self.list_content_h = content_h;
        let max_scroll = (content_h - list_rect.h).max(0.0);
        self.list_scroll = if self.list_scroll.is_finite() {
            self.list_scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let has_scroll = max_scroll > 0.0;
        let row_w = (list_rect.w - if has_scroll { 8.0 } else { 0.0 }).max(0.0);
        let hover_row = hover.and_then(|region| {
            matches!(
                region.id,
                ROW | PAUSE | RESUME | CANCEL | RETRY | REMOVE | OPEN | REVEAL
            )
            .then_some(region.extra)
        });

        painter.push_clip(list_rect);
        let mut y = list_rect.y - self.list_scroll;
        let draw_rows = |painter: &mut Painter<'_>,
                         hits: &mut Hits,
                         y: &mut f32,
                         entries: &[&DownloadEntry]|
         -> Result<()> {
            for entry in entries {
                if *y + row_h > list_rect.y && *y < list_rect.y + list_rect.h {
                    let row = Rect::new(list_rect.x, *y, row_w, row_h);
                    let top = (*y).max(list_rect.y);
                    let bottom = (*y + row_h).min(list_rect.y + list_rect.h);
                    hits.add(
                        ROW,
                        Rect::new(row.x, top, row.w, (bottom - top).max(0.0)),
                        entry.id.0,
                    );
                    draw_entry(
                        painter,
                        theme,
                        hits,
                        row,
                        entry,
                        embedded,
                        latest_completed,
                        hover,
                        hover_row == Some(entry.id.0),
                        list_rect,
                    )?;
                }
                *y += row_h;
            }
            Ok(())
        };

        if !active.is_empty() {
            if y + group_h > list_rect.y && y < list_rect.y + list_rect.h {
                draw_group_header(
                    painter,
                    theme,
                    Rect::new(list_rect.x + 10.0, y, (row_w - 20.0).max(0.0), group_h),
                    &tr("downloads.group.active", "En curso"),
                    active.len(),
                    embedded,
                )?;
            }
            y += group_h;
            draw_rows(painter, &mut self.hits, &mut y, &active)?;
        }
        if !terminal.is_empty() {
            if y + group_h > list_rect.y && y < list_rect.y + list_rect.h {
                draw_group_header(
                    painter,
                    theme,
                    Rect::new(list_rect.x + 10.0, y, (row_w - 20.0).max(0.0), group_h),
                    &tr("downloads.section.history", "Historial"),
                    terminal.len(),
                    embedded,
                )?;
            }
            y += group_h;
            draw_rows(painter, &mut self.hits, &mut y, &terminal)?;
        }
        painter.pop_clip();
        if has_scroll {
            let track = list_rect.h;
            let thumb = (track * track / content_h).clamp(20.0_f32.min(track), track);
            let thumb_y = list_rect.y + (track - thumb) * (self.list_scroll / max_scroll);
            painter.rounded_rect(
                Rect::new(list_rect.x + list_rect.w - 4.0, thumb_y, 4.0, thumb),
                2.0,
                theme.muted.with_alpha(110),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

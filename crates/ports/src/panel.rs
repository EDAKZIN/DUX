//! Panel de Puertos: puertos TCP en escucha y endpoints UDP con su proceso, búsqueda,
//! iconos, scroll y terminación en dos clics.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dux_ui::input::{Key, TextField};
use dux_ui::list::{self, ListState};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::sampler::{
    KillError, PortEntry, Protocol, UNKNOWN_PROCESS, is_protected_pid, list_ports,
    terminate_process,
};

/// Intervalo entre refrescos automáticos.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(2000);
/// Tiempo que el botón permanece en «¿Terminar?» esperando el segundo clic.
pub const CONFIRM_WINDOW: Duration = Duration::from_secs(3);
/// Tiempo que el aviso de éxito o error permanece en el pie.
pub const NOTICE_WINDOW: Duration = Duration::from_secs(5);
/// Máximo de filas que se listan; la lista virtualizada tiene scroll para el resto.
pub const MAX_ROWS: usize = 200;

/// Ids de región del panel.
pub const SEARCH: &str = "ports.search";
pub const CLEAR: &str = "ports.clear";
pub const REFRESH: &str = "ports.refresh";
pub const ROW: &str = "ports.row";
pub const KILL: &str = "ports.kill";

/// Alto de fila en modo ventana; en embebido se usa [`ROW_H_EMBEDDED`].
const ROW_H: f32 = 44.0;
const ROW_H_EMBEDDED: f32 = 40.0;
/// Lado del icono de proceso en DIP.
const ICON_DIP: f32 = 16.0;
/// Lado del PNG que se pide a Windows (nítido también con escalado DPI).
const ICON_PIXELS: u32 = 32;
/// Entradas máximas de la caché de iconos antes de vaciarla.
const ICON_CACHE_LIMIT: usize = 400;
/// Glifo de cabecera en modo ventana (globo/red).
const HEADER_GLYPH: &str = "\u{E774}";
/// Glifo de la lupa del buscador.
const SEARCH_GLYPH: &str = "\u{E721}";
/// Glifo de la × del buscador.
const CLEAR_GLYPH: &str = "\u{E711}";
/// Radio de la caja del buscador (coincide con `dux_ui::input::TextField`).
const SEARCH_RADIUS: f32 = 10.0;
/// Lado del botón × dentro del buscador.
const CLEAR_DIP: f32 = 22.0;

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

/// Confirmación pendiente de terminar un PID; caduca a los [`CONFIRM_WINDOW`].
#[derive(Clone, Copy, Debug)]
struct PendingKill {
    pid: u32,
    at: Instant,
}

impl PendingKill {
    fn is_active(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < CONFIRM_WINDOW
    }
}

/// Aviso temporal del pie.
#[derive(Clone, Debug)]
enum NoticeKind {
    Killed { pid: u32 },
    Failed { pid: u32, error: KillError },
    External(String),
}

#[derive(Clone, Debug)]
struct Notice {
    kind: NoticeKind,
    at: Instant,
}

impl Notice {
    fn is_active(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < NOTICE_WINDOW
    }

    fn is_error(&self) -> bool {
        !matches!(self.kind, NoticeKind::Killed { .. })
    }

    fn text(&self) -> String {
        match &self.kind {
            NoticeKind::Killed { pid } => {
                format!("{} (PID {pid})", tr("ports.killed", "Proceso terminado"))
            }
            NoticeKind::Failed { pid, error } => error.message(*pid),
            NoticeKind::External(text) => text.clone(),
        }
    }
}

/// Columnas de la cabecera y de las filas de la tarjeta.
#[derive(Clone, Copy)]
struct Columns {
    proto_x: f32,
    proto_w: f32,
    addr_x: f32,
    addr_w: f32,
    pid_x: f32,
    pid_w: f32,
    icon_x: f32,
    name_x: f32,
    name_w: f32,
    kill_x: f32,
    kill_w: f32,
}

impl Columns {
    /// Calcula las columnas dentro de la tarjeta; el ancho de la dirección se adapta al
    /// espacio libre y el nombre del proceso se queda con el resto.
    fn new(card: Rect, compact: bool) -> Self {
        let (kill_w, right_pad, pid_w, addr_min, addr_max, name_min) = if compact {
            (86.0, 14.0, 56.0, 64.0, 148.0, 100.0)
        } else {
            (96.0, 16.0, 64.0, 90.0, 176.0, 120.0)
        };
        let proto_x = card.x + 12.0;
        let proto_w = 42.0;
        // Ancho fijo salvo dirección y nombre.
        let fixed = 12.0
            + proto_w
            + 10.0
            + 10.0
            + pid_w
            + 10.0
            + ICON_DIP
            + 8.0
            + 10.0
            + kill_w
            + right_pad;
        let addr_w = (card.w - fixed - name_min).clamp(addr_min, addr_max);
        let addr_x = proto_x + proto_w + 10.0;
        let pid_x = addr_x + addr_w + 10.0;
        let icon_x = pid_x + pid_w + 10.0;
        let name_x = icon_x + ICON_DIP + 8.0;
        let kill_x = card.x + card.w - right_pad - kill_w;
        let name_w = (card.w - fixed - addr_w).max(20.0);
        Self {
            proto_x,
            proto_w,
            addr_x,
            addr_w,
            pid_x,
            pid_w,
            icon_x,
            name_x,
            name_w,
            kill_x,
            kill_w,
        }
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

/// Minúsculas y sin tildes para comparar búsquedas con acentos.
pub fn normalize_query(text: &str) -> String {
    text.chars()
        .flat_map(|ch| ch.to_lowercase())
        .map(fold_char)
        .collect()
}

fn fold_char(ch: char) -> char {
    match ch {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

/// Texto normalizado donde se busca: puerto, PID, proceso, dirección, protocolo y familia.
fn search_haystack(entry: &PortEntry) -> String {
    let mut raw = format!(
        "{} {} {} {} {} {} {}",
        entry.port,
        entry.pid,
        entry.process,
        entry.address,
        entry.endpoint(),
        entry.protocol.label(),
        entry.family.label(),
    );
    // Claves de búsqueda para procesos sin nombre resoluble, en español e inglés.
    if entry.process == UNKNOWN_PROCESS || entry.process.is_empty() {
        raw.push_str(" proceso desconocido unknown process");
    }
    normalize_query(&raw)
}

/// Divide la consulta normalizada en palabras; todas deben aparecer.
fn query_tokens(query: &str) -> Vec<String> {
    normalize_query(query)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn tokens_match(haystack: &str, tokens: &[String]) -> bool {
    tokens.iter().all(|token| haystack.contains(token.as_str()))
}

/// Indica si una entrada coincide con la búsqueda (sin distinguir mayúsculas ni tildes).
pub fn search_matches(entry: &PortEntry, query: &str) -> bool {
    let tokens = query_tokens(query);
    tokens.is_empty() || tokens_match(&search_haystack(entry), &tokens)
}

/// Filtra las entradas que coinciden con `query`, conservando el orden original.
pub fn filter_entries<'a>(entries: &'a [PortEntry], query: &str) -> Vec<&'a PortEntry> {
    let tokens = query_tokens(query);
    if tokens.is_empty() {
        return entries.iter().collect();
    }
    entries
        .iter()
        .filter(|entry| tokens_match(&search_haystack(entry), &tokens))
        .collect()
}

/// Número de procesos distintos (PID únicos) en una lista de puertos.
pub fn count_processes(entries: &[&PortEntry]) -> usize {
    let mut pids: Vec<u32> = entries.iter().map(|entry| entry.pid).collect();
    pids.sort_unstable();
    pids.dedup();
    pids.len()
}

/// Recuento `(puertos, procesos distintos)` de una lista de entradas.
pub fn summarize(entries: &[&PortEntry]) -> (usize, usize) {
    (entries.len(), count_processes(entries))
}

/// Nombre visible del proceso; los procesos sin nombre legible se muestran traducidos.
fn process_label(entry: &PortEntry) -> String {
    if entry.process.is_empty() || entry.process == UNKNOWN_PROCESS {
        tr("ports.unknown_process", "Proceso desconocido")
    } else {
        entry.process.clone()
    }
}

/// Recorta `text` con «…» al ancho `max_w`, midiendo con la fuente indicada.
fn ellipsize_font(
    painter: &Painter<'_>,
    text: &str,
    size: f32,
    weight: u16,
    mono: bool,
    max_w: f32,
) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    let measure = |value: &str| {
        if mono {
            painter.measure_text_mono(value, size, weight)
        } else {
            painter.measure_text(value, size, weight)
        }
    };
    if measure(text) <= max_w {
        return text.to_string();
    }
    let budget = (max_w - measure("…")).max(0.0);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let byte = chars.get(mid).map_or(text.len(), |(index, _)| *index);
        if measure(&text[..byte]) <= budget {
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

fn ellipsize(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_w: f32) -> String {
    ellipsize_font(painter, text, size, weight, false, max_w)
}

/// Inicial en mayúscula para la ficha de respaldo del icono.
fn initial_of(name: &str) -> String {
    name.chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

/// PNG del icono por ruta de ejecutable; los fallos se guardan como `None`. Si la caché
/// supera [`ICON_CACHE_LIMIT`] se vacía antes de añadir una ruta nueva.
fn cached_icon<'a>(
    cache: &'a mut HashMap<PathBuf, Option<Vec<u8>>>,
    path: &Path,
) -> Option<&'a [u8]> {
    if cache.len() >= ICON_CACHE_LIMIT && !cache.contains_key(path) {
        cache.clear();
    }
    cache
        .entry(path.to_path_buf())
        .or_insert_with(|| dux_platform::icons::file_icon_png(path, ICON_PIXELS))
        .as_deref()
}

fn map_edit_key(vk: u32) -> Option<Key> {
    match vk {
        0x08 => Some(Key::Backspace),
        0x2E => Some(Key::Delete),
        0x25 => Some(Key::Left),
        0x27 => Some(Key::Right),
        _ => None,
    }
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

/// Caja de búsqueda con lupa, placeholder, selección, cursor y botón × (si hay texto).
/// Devuelve el rect del botón × cuando se dibuja.
#[allow(clippy::too_many_arguments)]
fn draw_search_box(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    search: &mut TextField,
    focused: bool,
    placeholder: &str,
    compact: bool,
    hover_clear: bool,
) -> Result<Option<Rect>> {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return Ok(None);
    }
    let (border, stroke) = if focused {
        (theme.accent, 1.5)
    } else {
        (theme.line, 1.0)
    };
    painter.rounded_rect(rect, SEARCH_RADIUS, border)?;
    let inner = Rect::new(
        rect.x + stroke,
        rect.y + stroke,
        (rect.w - stroke * 2.0).max(0.0),
        (rect.h - stroke * 2.0).max(0.0),
    );
    painter.rounded_rect(inner, (SEARCH_RADIUS - stroke).max(0.0), theme.card)?;

    let has_text = !search.edit.is_empty();
    let icon_rect = Rect::new(rect.x + 9.0, rect.y, 18.0, rect.h);
    painter.icon(
        SEARCH_GLYPH,
        icon_rect,
        if compact { 12.5 } else { 13.5 },
        if has_text || focused {
            theme.text
        } else {
            theme.muted
        },
        Align::Center,
    )?;

    let pad_left = 28.0;
    let pad_right = if has_text { 30.0 } else { 10.0 };
    let content = Rect::new(
        rect.x + pad_left,
        rect.y + 2.0,
        (rect.w - pad_left - pad_right).max(0.0),
        (rect.h - 4.0).max(0.0),
    );
    let text_size = if compact { 12.5 } else { 13.5 };
    if content.w > 0.0 && content.h > 0.0 {
        let text = search.edit.text();
        let cursor = search.edit.cursor().min(text.len());
        let full_w = painter.measure_text(text, text_size, 400);
        let prefix_w =
            |byte: usize| painter.measure_text(&text[..byte.min(text.len())], text_size, 400);
        let cursor_x = prefix_w(cursor);
        let max_scroll = (full_w + 4.0 - content.w).max(0.0);
        if focused {
            let mut scroll = search.scroll;
            if cursor_x + 2.0 > scroll + content.w {
                scroll = cursor_x + 2.0 - content.w;
            }
            if cursor_x < scroll {
                scroll = cursor_x;
            }
            search.scroll = scroll.clamp(0.0, max_scroll);
        } else {
            search.scroll = 0.0;
        }
        // Los bordes de la selección se miden antes de pedir el préstamo mutable del pintor.
        let selection = if focused {
            search
                .edit
                .selection()
                .map(|(start, end)| (prefix_w(start), prefix_w(end)))
        } else {
            None
        };
        let scroll = search.scroll;
        painter.push_clip(content);
        if text.is_empty() {
            if !placeholder.is_empty() {
                // Se deja hueco al cursor (que va en el borde izquierdo) para no tapar la primera letra.
                painter.text(
                    placeholder,
                    Rect::new(
                        content.x + 2.5,
                        content.y,
                        (content.w - 2.5).max(0.0),
                        content.h,
                    ),
                    TextStyle::new(text_size, 400, theme.muted, Align::Left),
                )?;
            }
        } else {
            if let Some((start_x, end_x)) = selection {
                let x0 = start_x - scroll;
                let x1 = end_x - scroll;
                if x1 > x0 {
                    painter.rounded_rect(
                        Rect::new(
                            content.x + x0,
                            content.y + 4.0,
                            x1 - x0,
                            (content.h - 8.0).max(0.0),
                        ),
                        3.0,
                        theme.accent.with_alpha(80),
                    )?;
                }
            }
            painter.text(
                text,
                Rect::new(
                    content.x - scroll,
                    content.y,
                    full_w.max(content.w) + 8.0,
                    content.h,
                ),
                TextStyle::new(text_size, 400, theme.text, Align::Left),
            )?;
        }
        if focused && search.blink_on {
            let caret_x = content.x + cursor_x - scroll;
            if caret_x >= content.x - 0.5 && caret_x <= content.x + content.w + 0.5 {
                let caret_h = 16.0_f32.min((content.h - 4.0).max(4.0));
                painter.rounded_rect(
                    Rect::new(
                        caret_x,
                        content.y + (content.h - caret_h) / 2.0,
                        1.5,
                        caret_h,
                    ),
                    0.75,
                    theme.text,
                )?;
            }
        }
        painter.pop_clip();
    }

    if has_text {
        let clear = Rect::new(
            rect.x + rect.w - 6.0 - CLEAR_DIP,
            rect.y + (rect.h - CLEAR_DIP) / 2.0,
            CLEAR_DIP,
            CLEAR_DIP,
        );
        if hover_clear {
            painter.rounded_rect(clear, CLEAR_DIP / 2.0, theme.glass_hover)?;
        }
        painter.icon(
            CLEAR_GLYPH,
            clear,
            9.5,
            if hover_clear { theme.text } else { theme.muted },
            Align::Center,
        )?;
        Ok(Some(clear))
    } else {
        Ok(None)
    }
}

/// Dibuja la dirección y el puerto en monoespaciada. Si no cabe entera, acorta la
/// dirección y deja el puerto siempre visible a la derecha.
fn draw_endpoint(
    painter: &mut Painter<'_>,
    rect: Rect,
    entry: &PortEntry,
    size: f32,
    theme: &Theme,
) -> Result<()> {
    let full = entry.endpoint();
    if painter.measure_text_mono(&full, size, 400) <= rect.w {
        return painter.text(
            &full,
            rect,
            TextStyle::mono(size, 400, theme.text, Align::Left),
        );
    }
    let suffix = format!(":{}", entry.port);
    let suffix_w = painter.measure_text_mono(&suffix, size, 600);
    let addr_w = (rect.w - suffix_w - 2.0).max(0.0);
    let address = ellipsize_font(painter, &entry.address, size, 400, true, addr_w);
    if !address.is_empty() {
        painter.text(
            &address,
            Rect::new(rect.x, rect.y, addr_w, rect.h),
            TextStyle::mono(size, 400, theme.muted, Align::Left),
        )?;
    }
    painter.text(
        &suffix,
        Rect::new(rect.x + rect.w - suffix_w, rect.y, suffix_w + 2.0, rect.h),
        TextStyle::mono(size, 600, theme.text, Align::Left),
    )
}

type SampleFn = fn() -> Vec<PortEntry>;
type KillFn = fn(u32) -> std::result::Result<(), KillError>;

/// Panel de Puertos. La lista se toma al crear el panel y se refresca cada
/// [`REFRESH_INTERVAL`] desde [`PortsPanel::tick`].
pub struct PortsPanel {
    entries: Vec<PortEntry>,
    last_sample: Instant,
    search: TextField,
    selected: Option<u32>,
    confirm: Option<PendingKill>,
    notice: Option<Notice>,
    list: ListState,
    list_view_h: f32,
    row_h: f32,
    /// Región bajo el puntero para resaltar filas y botones.
    hover: Option<(&'static str, u64)>,
    hits: Hits,
    /// Icono PNG por ruta de ejecutable, o `None` si no se pudo obtener.
    icons: HashMap<PathBuf, Option<Vec<u8>>>,
    /// Fuente de la lista; las pruebas la sustituyen por datos fijos.
    sample: SampleFn,
    /// Terminación de procesos; las pruebas la sustituyen para no matar nada real.
    kill: KillFn,
}

impl Default for PortsPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl PortsPanel {
    /// Panel vacío sin muestrear; base de [`PortsPanel::new`] y de las pruebas.
    fn bare() -> Self {
        Self {
            entries: Vec::new(),
            last_sample: Instant::now(),
            search: TextField::new(true),
            selected: None,
            confirm: None,
            notice: None,
            list: ListState::new(),
            list_view_h: 0.0,
            row_h: ROW_H,
            hover: None,
            hits: Hits::default(),
            icons: HashMap::new(),
            sample: list_ports,
            kill: terminate_process,
        }
    }

    /// Crea el panel con una muestra inicial de puertos y endpoints.
    pub fn new() -> Self {
        let mut panel = Self::bare();
        panel.refresh();
        panel
    }

    /// Toma una muestra nueva y limpia selección/confirmación de PIDs desaparecidos.
    pub fn refresh(&mut self) {
        self.entries = (self.sample)();
        self.last_sample = Instant::now();
        let entries = &self.entries;
        if let Some(pending) = self.confirm
            && !entries.iter().any(|entry| entry.pid == pending.pid)
        {
            self.confirm = None;
        }
        if let Some(pid) = self.selected
            && !entries.iter().any(|entry| entry.pid == pid)
        {
            self.selected = None;
        }
    }

    /// Entradas de la última muestra (sin filtrar).
    pub fn entries(&self) -> &[PortEntry] {
        &self.entries
    }

    /// Entradas filtradas por la búsqueda y acotadas a [`MAX_ROWS`].
    pub fn visible_entries(&self) -> Vec<&PortEntry> {
        let mut visible = filter_entries(&self.entries, self.search.edit.text());
        visible.truncate(MAX_ROWS);
        visible
    }

    /// Pide repintado periódico mientras el panel está abierto.
    pub fn wants_ticks(&self) -> bool {
        true
    }

    /// Verdadero si el buscador tiene el foco (siempre en este panel).
    pub fn is_typing(&self) -> bool {
        true
    }

    /// Estado visible del cursor del buscador.
    pub fn set_blink(&mut self, on: bool) {
        self.search.blink_on = on;
    }

    /// Resalta la fila o botón bajo el puntero; devuelve si cambió el hover.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let next = self
            .hits
            .hit(x, y)
            .filter(|hit| matches!(hit.id, ROW | KILL | REFRESH | CLEAR))
            .map(|hit| (hit.id, hit.extra));
        if next == self.hover {
            return false;
        }
        self.hover = next;
        true
    }

    /// Muestra un error externo en el pie durante [`NOTICE_WINDOW`].
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.notice = Some(Notice {
            kind: NoticeKind::External(message.into()),
            at: Instant::now(),
        });
    }

    fn expire(&mut self, now: Instant) {
        if self.confirm.is_some_and(|pending| !pending.is_active(now)) {
            self.confirm = None;
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| !notice.is_active(now))
        {
            self.notice = None;
        }
    }

    /// Caduca avisos y confirmaciones, y refresca la lista cada [`REFRESH_INTERVAL`].
    pub fn tick(&mut self) {
        self.expire(Instant::now());
        if self.last_sample.elapsed() >= REFRESH_INTERVAL {
            self.refresh();
        }
    }

    fn on_search_changed(&mut self) {
        self.confirm = None;
        self.notice = None;
        self.list.scroll = 0.0;
    }

    fn max_scroll(&self) -> f32 {
        let count = filter_entries(&self.entries, self.search.edit.text())
            .len()
            .min(MAX_ROWS);
        ListState::max_scroll(self.row_h, count, self.list_view_h)
    }

    /// Desplaza la lista `delta` DIP (positivo baja); devuelve si cambió.
    fn scroll_by(&mut self, delta: f32) -> bool {
        if self.list_view_h <= 0.0 || !delta.is_finite() {
            return false;
        }
        let max = self.max_scroll();
        let before = self.list.scroll;
        let next = (before + delta).clamp(0.0, max);
        self.list.scroll = if next.is_finite() { next } else { 0.0 };
        self.list.scroll != before
    }

    fn hit_id_click(&mut self, id: &str, extra: u64, now: Instant) {
        match id {
            SEARCH => self.confirm = None,
            CLEAR => {
                if self.search.edit.clear() {
                    self.on_search_changed();
                }
            }
            REFRESH => {
                self.confirm = None;
                self.notice = None;
                self.refresh();
            }
            ROW => {
                self.selected = Some(extra as u32);
                self.confirm = None;
            }
            KILL => {
                let pid = extra as u32;
                self.selected = Some(pid);
                if is_protected_pid(pid) {
                    self.confirm = None;
                    return;
                }
                self.on_kill_click(pid, now);
            }
            _ => {}
        }
    }

    /// Primer clic: marca el PID pendiente. Segundo clic dentro de [`CONFIRM_WINDOW`]:
    /// termina el proceso, refresca la lista y deja un aviso.
    fn on_kill_click(&mut self, pid: u32, now: Instant) {
        let confirmed = self
            .confirm
            .is_some_and(|pending| pending.pid == pid && pending.is_active(now));
        if confirmed {
            self.confirm = None;
            match (self.kill)(pid) {
                Ok(()) => {
                    self.notice = Some(Notice {
                        kind: NoticeKind::Killed { pid },
                        at: now,
                    });
                    self.refresh();
                }
                Err(error) => {
                    let gone = matches!(error, KillError::Gone);
                    self.notice = Some(Notice {
                        kind: NoticeKind::Failed { pid, error },
                        at: now,
                    });
                    if gone {
                        self.refresh();
                    }
                }
            }
        } else {
            self.confirm = Some(PendingKill { pid, at: now });
            self.notice = None;
        }
    }

    /// Aplica un clic en coordenadas del panel usando las regiones de la última vista.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let now = Instant::now();
        self.expire(now);
        match self.hits.hit(x, y) {
            Some(hit) => self.hit_id_click(hit.id, hit.extra, now),
            None => self.confirm = None,
        }
        None
    }

    /// Teclado con el foco en el buscador. Devuelve si la tecla fue consumida.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if ctrl && !shift {
            match vk {
                0x41 => {
                    self.confirm = None;
                    return self.search.edit.select_all();
                }
                0x5A => {
                    let changed = self.search.edit.undo();
                    if changed {
                        self.on_search_changed();
                    }
                    return changed;
                }
                0x59 => {
                    let changed = self.search.edit.redo();
                    if changed {
                        self.on_search_changed();
                    }
                    return changed;
                }
                // Copiar, cortar y pegar los coordina la aplicación con copy()/paste().
                0x43 | 0x58 | 0x56 => return false,
                _ => {}
            }
        }
        if !ctrl && !shift {
            let page = (self.list_view_h - self.row_h).max(self.row_h);
            match vk {
                // Flechas y RePág/AvPág desplazan la lista; Inicio/Fin van a los extremos.
                0x26 => return self.scroll_by(-self.row_h),
                0x28 => return self.scroll_by(self.row_h),
                0x21 => return self.scroll_by(-page),
                0x22 => return self.scroll_by(page),
                0x24 => {
                    if self.list_view_h <= 0.0 {
                        return false;
                    }
                    let before = self.list.scroll;
                    self.list.scroll = 0.0;
                    return self.list.scroll != before;
                }
                0x23 => {
                    if self.list_view_h <= 0.0 {
                        return false;
                    }
                    let max = self.max_scroll();
                    let before = self.list.scroll;
                    self.list.scroll = max;
                    return self.list.scroll != before;
                }
                0x1B => {
                    let changed = self.confirm.is_some() || self.notice.is_some();
                    self.confirm = None;
                    self.notice = None;
                    return changed;
                }
                _ => {}
            }
        }
        let Some(key) = map_edit_key(vk) else {
            return false;
        };
        let changed = self.search.edit.key(key, ctrl, shift);
        if changed {
            self.on_search_changed();
        }
        true
    }

    /// Inserta un carácter en el buscador.
    pub fn char_input(&mut self, ch: char) -> bool {
        let changed = self.search.edit.insert_char(ch);
        if changed {
            self.on_search_changed();
        }
        changed
    }

    /// Desplaza la lista (convención Win32: `delta` positivo sube).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.list_view_h <= 0.0 {
            return false;
        }
        let count = filter_entries(&self.entries, self.search.edit.text())
            .len()
            .min(MAX_ROWS);
        let before = self.list.scroll;
        let row_h = self.row_h;
        self.list.wheel(delta, row_h, count, self.list_view_h);
        self.list.scroll != before
    }

    /// Pega texto en el buscador.
    pub fn paste(&mut self, text: &str) -> bool {
        let changed = self.search.edit.paste(text);
        if changed {
            self.on_search_changed();
        }
        changed
    }

    /// Texto seleccionado en el buscador.
    pub fn copy(&self) -> Option<String> {
        self.search.edit.copy()
    }

    /// Dibuja la vista completa en una ventana con cabecera grande.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_view(painter, theme, size, false)
    }

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera grande, con barra
    /// compacta de búsqueda y Actualizar, tarjeta con columnas, filas con scroll y pie.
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
        let now = Instant::now();
        self.expire(now);

        if !embedded {
            draw_header(
                painter,
                theme,
                HEADER_GLYPH,
                &tr("ports.title", "Puertos"),
                &tr(
                    "ports.subtitle",
                    "Puertos en escucha y procesos que los usan",
                ),
                width,
            )?;
        }

        let margin = if embedded { 14.0 } else { 24.0 };
        let inner_w = (width - margin * 2.0).max(0.0);
        let min_w = if embedded { 240.0 } else { 320.0 };
        let min_h = if embedded { 140.0 } else { 300.0 };
        if inner_w < min_w || height < min_h {
            return Ok(());
        }

        let bar_y = if embedded { 2.0 } else { 84.0 };
        let bar_h = if embedded { 32.0 } else { 36.0 };
        let row_h = if embedded { ROW_H_EMBEDDED } else { ROW_H };
        self.row_h = row_h;

        // Barra superior: buscador con lupa y × a la izquierda; Actualizar a la derecha.
        let gap = if embedded { 8.0 } else { 10.0 };
        let refresh_w = (if embedded { 90.0_f32 } else { 104.0 }).min(inner_w * 0.26);
        let search_w = (inner_w - refresh_w - gap).max(80.0);
        let search_rect = Rect::new(margin, bar_y, search_w, bar_h);
        let placeholder = tr(
            "ports.search_placeholder",
            "Buscar por puerto, proceso o PID…",
        );
        let clear_rect = draw_search_box(
            painter,
            theme,
            search_rect,
            &mut self.search,
            true,
            &placeholder,
            embedded,
            self.hover == Some((CLEAR, 0)),
        )?;
        self.hits.add_painted(painter, SEARCH, search_rect, 0);
        if let Some(clear) = clear_rect {
            self.hits.add_painted(painter, CLEAR, clear, 0);
        }

        let refresh_rect = Rect::new(margin + inner_w - refresh_w, bar_y, refresh_w, bar_h);
        let (fill, color) = if self.hover == Some((REFRESH, 0)) {
            (theme.glass_hover, theme.text)
        } else {
            (theme.glass_strong, theme.text)
        };
        painter.rounded_rect(refresh_rect, bar_h / 2.0, fill)?;
        painter.round_rect_stroke(refresh_rect, bar_h / 2.0, 1.0, theme.border)?;
        painter.text(
            &tr("ports.refresh", "Actualizar"),
            refresh_rect,
            TextStyle::new(
                if embedded { 12.0 } else { 12.5 },
                600,
                color,
                Align::Center,
            ),
        )?;
        self.hits.add_painted(painter, REFRESH, refresh_rect, 0);

        let card_top = bar_y + bar_h + if embedded { 8.0 } else { 10.0 };
        let footer_h = if embedded { 26.0 } else { 34.0 };
        let card_h = height - card_top - footer_h;
        let entries = &self.entries;
        let filtered = filter_entries(entries, self.search.edit.text());
        let rows: Vec<&PortEntry> = filtered.iter().copied().take(MAX_ROWS).collect();

        if card_h > 56.0 {
            let card = Rect::new(margin, card_top, inner_w, card_h);
            if embedded {
                widgets::glass_card(painter, theme, card, 14.0, None)?;
            } else {
                painter.rounded_rect(card, 16.0, theme.card)?;
            }

            let cols = Columns::new(card, embedded);
            let header_y = card.y + if embedded { 1.0 } else { 3.0 };
            let header_h = if embedded { 24.0 } else { 28.0 };
            let header_size = if embedded { 10.5 } else { 11.5 };
            painter.text(
                &tr("ports.col.protocol", "Proto"),
                Rect::new(cols.proto_x, header_y, cols.proto_w, header_h),
                TextStyle::new(header_size, 600, theme.muted, Align::Left),
            )?;
            painter.text(
                &tr("ports.col.address", "Dirección"),
                Rect::new(cols.addr_x, header_y, cols.addr_w, header_h),
                TextStyle::new(header_size, 600, theme.muted, Align::Left),
            )?;
            painter.text(
                &tr("ports.col.pid", "PID"),
                Rect::new(cols.pid_x, header_y, cols.pid_w, header_h),
                TextStyle::new(header_size, 600, theme.muted, Align::Right),
            )?;
            painter.text(
                &tr("ports.col.process", "Proceso"),
                Rect::new(
                    cols.icon_x,
                    header_y,
                    (cols.kill_x - 8.0 - cols.icon_x).max(20.0),
                    header_h,
                ),
                TextStyle::new(header_size, 600, theme.muted, Align::Left),
            )?;
            let rule_y = card.y + if embedded { 25.0 } else { 33.0 };
            painter.hline(card.x + 12.0, rule_y, card.w - 24.0, 1.0, theme.line)?;

            let list_top = rule_y + 2.0;
            let list_rect = Rect::new(
                card.x + 6.0,
                list_top,
                card.w - 12.0,
                (card.y + card.h - 4.0 - list_top).max(0.0),
            );
            self.list_view_h = list_rect.h;

            if filtered.is_empty() {
                let message = if entries.is_empty() {
                    tr("ports.empty", "No hay puertos en escucha")
                } else {
                    tr("ports.no_results", "Ningún puerto coincide con la búsqueda")
                };
                painter.text(
                    &message,
                    list_rect,
                    TextStyle::new(
                        if embedded { 12.5 } else { 13.0 },
                        400,
                        theme.muted,
                        Align::Center,
                    ),
                )?;
            } else if list_rect.h > 0.0 {
                let confirm_pid = self
                    .confirm
                    .filter(|pending| pending.is_active(now))
                    .map(|pending| pending.pid);
                let selected_pid = self.selected;
                let hover = self.hover;
                let kill_label = tr("ports.kill", "Terminar");
                let confirm_label = tr("ports.kill_confirm", "¿Terminar?");
                let tcp_label = tr("ports.protocol.tcp", "TCP");
                let udp_label = tr("ports.protocol.udp", "UDP");
                let name_size = if embedded { 12.5 } else { 13.0 };
                let value_size = if embedded { 11.5 } else { 12.5 };
                let addr_size = if embedded { 11.0 } else { 12.0 };
                let kill_h = if embedded { 26.0 } else { 28.0 };
                let kill_size = if embedded { 11.0 } else { 11.5 };
                let hits = &mut self.hits;
                let icons = &mut self.icons;
                let list_state = &mut self.list;
                let row_count = rows.len();
                list::draw_list(
                    painter,
                    theme,
                    list_state,
                    ROW,
                    list_rect,
                    row_count,
                    row_h,
                    |painter, row, index, _selected| {
                        let entry = rows[index];
                        let pid = u64::from(entry.pid);
                        let clipped_top = row.y.max(list_rect.y);
                        let clipped_bottom = (row.y + row_h).min(list_rect.y + list_rect.h);
                        if clipped_bottom > clipped_top {
                            hits.add(
                                ROW,
                                Rect::new(row.x, clipped_top, row.w, clipped_bottom - clipped_top),
                                pid,
                            );
                        }
                        let hovered_row = hover == Some((ROW, pid));
                        let confirming = confirm_pid == Some(entry.pid);
                        let selected = selected_pid == Some(entry.pid);

                        if index + 1 < row_count {
                            painter.hline(
                                row.x + 8.0,
                                row.y + row_h,
                                (row.w - 16.0).max(0.0),
                                1.0,
                                theme.line,
                            )?;
                        }
                        let inset = Rect::new(
                            row.x + 4.0,
                            row.y + 2.0,
                            (row.w - 8.0).max(0.0),
                            (row_h - 4.0).max(0.0),
                        );
                        if confirming {
                            painter.rounded_rect(inset, 10.0, theme.danger.with_alpha(28))?;
                        } else if selected {
                            painter.rounded_rect(inset, 10.0, theme.accent_soft)?;
                        } else if hovered_row {
                            painter.rounded_rect(inset, 10.0, theme.glass_strong)?;
                        }

                        // Ficha de protocolo: TCP con tinte de carga, UDP neutra.
                        let proto_rect = Rect::new(
                            cols.proto_x,
                            row.y + (row_h - 20.0) / 2.0,
                            cols.proto_w,
                            20.0,
                        );
                        let (proto_fill, proto_color, proto_label) =
                            if entry.protocol == Protocol::Tcp {
                                (
                                    theme.load.with_alpha(if embedded { 42 } else { 34 }),
                                    theme.text,
                                    &tcp_label,
                                )
                            } else {
                                (theme.glass_strong, theme.muted, &udp_label)
                            };
                        painter.rounded_rect(proto_rect, 6.5, proto_fill)?;
                        painter.text(
                            proto_label,
                            proto_rect,
                            TextStyle::new(
                                if embedded { 9.5 } else { 10.5 },
                                700,
                                proto_color,
                                Align::Center,
                            ),
                        )?;

                        draw_endpoint(
                            painter,
                            Rect::new(cols.addr_x, row.y, cols.addr_w, row_h),
                            entry,
                            addr_size,
                            theme,
                        )?;
                        painter.text(
                            &entry.pid.to_string(),
                            Rect::new(cols.pid_x, row.y, cols.pid_w, row_h),
                            TextStyle::mono(value_size, 400, theme.muted, Align::Right),
                        )?;

                        // Icono de 16 DIP: PNG del ejecutable o ficha con la inicial.
                        let icon_rect = Rect::new(
                            cols.icon_x,
                            row.y + (row_h - ICON_DIP) / 2.0,
                            ICON_DIP,
                            ICON_DIP,
                        );
                        let icon = entry
                            .path
                            .as_deref()
                            .and_then(|path| cached_icon(icons, path));
                        let icon_painted =
                            icon.is_some_and(|bytes| painter.image(icon_rect, 3.5, bytes).is_ok());
                        let label = process_label(entry);
                        if !icon_painted {
                            painter.rounded_rect(icon_rect, 4.0, theme.accent_soft)?;
                            painter.text(
                                &initial_of(&label),
                                icon_rect,
                                TextStyle::new(9.5, 700, theme.accent, Align::Center),
                            )?;
                        }
                        let name_color =
                            if entry.process.is_empty() || entry.process == UNKNOWN_PROCESS {
                                theme.muted
                            } else {
                                theme.text
                            };
                        let name = ellipsize(painter, &label, name_size, 500, cols.name_w);
                        painter.text(
                            &name,
                            Rect::new(cols.name_x, row.y, cols.name_w, row_h),
                            TextStyle::new(name_size, 500, name_color, Align::Left),
                        )?;

                        let button = Rect::new(
                            cols.kill_x,
                            row.y + (row_h - kill_h) / 2.0,
                            cols.kill_w,
                            kill_h,
                        );
                        if is_protected_pid(entry.pid) {
                            // DUX, PID 0 y PID 4 no se pueden terminar: botón atenuado sin región.
                            painter.rounded_rect(button, kill_h / 2.0, theme.glass)?;
                            painter.round_rect_stroke(button, kill_h / 2.0, 1.0, theme.line)?;
                            painter.text(
                                &kill_label,
                                button,
                                TextStyle::new(kill_size, 600, theme.muted_faint, Align::Center),
                            )?;
                        } else {
                            let hovered_kill = hover == Some((KILL, pid));
                            let (button_fill, button_color, button_stroke) = if confirming {
                                (theme.danger, theme.on_accent, theme.danger)
                            } else if hovered_kill {
                                (theme.glass_hover, theme.text, theme.border)
                            } else if embedded {
                                (theme.glass_strong, theme.text, theme.border)
                            } else {
                                (theme.track, theme.text, theme.track)
                            };
                            painter.rounded_rect(button, kill_h / 2.0, button_fill)?;
                            painter.round_rect_stroke(button, kill_h / 2.0, 1.0, button_stroke)?;
                            painter.text(
                                if confirming {
                                    &confirm_label
                                } else {
                                    &kill_label
                                },
                                button,
                                TextStyle::new(
                                    kill_size,
                                    if confirming { 700 } else { 600 },
                                    button_color,
                                    Align::Center,
                                ),
                            )?;
                            // Solo la parte visible del botón es clicable (filas a medio recortar).
                            let vis_top = button.y.max(list_rect.y);
                            let vis_bottom = (button.y + button.h).min(list_rect.y + list_rect.h);
                            if vis_bottom > vis_top {
                                let hit_rect =
                                    Rect::new(button.x, vis_top, button.w, vis_bottom - vis_top);
                                hits.add_painted(painter, KILL, hit_rect, pid);
                            }
                        }
                        Ok(())
                    },
                )?;
            }
        }

        // Pie: punto de acento y recuento a la izquierda; aviso temporal a la derecha.
        let footer_y = height - footer_h;
        let (ports_count, proc_count) = summarize(&filtered);
        let count_text = tr("ports.count", "{ports} puertos · {processes} procesos")
            .replace("{ports}", &ports_count.to_string())
            .replace("{processes}", &proc_count.to_string());
        let footer_size = if embedded { 11.5 } else { 12.0 };
        let notice = self.notice.as_ref().filter(|notice| notice.is_active(now));
        let mut notice_w = 0.0_f32;
        if let Some(notice) = notice {
            let max_w = (inner_w * 0.6).max(0.0);
            let text = ellipsize(painter, &notice.text(), footer_size, 600, max_w);
            notice_w = painter
                .measure_text(&text, footer_size, 600)
                .min(max_w)
                .max(0.0);
            let color = if notice.is_error() {
                theme.danger
            } else {
                theme.success()
            };
            painter.text(
                &text,
                Rect::new(
                    margin + inner_w - notice_w - 2.0,
                    footer_y,
                    notice_w + 2.0,
                    footer_h,
                ),
                TextStyle::new(footer_size, 600, color, Align::Right),
            )?;
        }
        let dot = Rect::new(margin + 3.0, footer_y + (footer_h - 6.0) / 2.0, 6.0, 6.0);
        painter.rounded_rect(dot, 3.0, theme.accent)?;
        let gap_before_notice = if notice_w > 0.0 { 12.0 } else { 0.0 };
        let count_max = (inner_w - 16.0 - notice_w - gap_before_notice).max(0.0);
        if count_max > 24.0 {
            let label = ellipsize(painter, &count_text, footer_size, 500, count_max);
            painter.text(
                &label,
                Rect::new(margin + 16.0, footer_y, count_max, footer_h),
                TextStyle::new(footer_size, 500, theme.muted, Align::Left),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

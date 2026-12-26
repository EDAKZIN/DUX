//! Panel de Puertos: puertos TCP en escucha y endpoints UDP agrupados por proceso,
//! con filtros Todos/TCP/UDP, búsqueda, grupos plegables y cierre de proceso en dos pasos.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dux_ui::input::{Key, TextField};
use dux_ui::kit::{self, EmptyState};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::sampler::{
    KillError, PortEntry, Protocol, UNKNOWN_PROCESS, is_protected_pid, list_ports,
    terminate_process,
};

/// Intervalo entre refrescos automáticos.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(2000);
/// Tiempo que la acción queda en «¿Cerrar proceso?» esperando el segundo clic.
pub const CONFIRM_WINDOW: Duration = Duration::from_secs(3);
/// Tiempo que el aviso tarda en caducar solo.
pub const NOTICE_WINDOW: Duration = Duration::from_secs(5);
/// Máximo de filas visibles (grupos + puertos) antes de recortar la lista.
pub const MAX_ROWS: usize = 200;

/// Ids de región del panel.
pub const SEARCH: &str = "ports.search";
pub const CLEAR: &str = "ports.clear";
pub const REFRESH: &str = "ports.refresh";
/// Fila de grupo (proceso); `extra` = PID.
pub const GROUP: &str = "ports.group";
/// Fila hija de puerto; `extra` = índice de la fila en el último layout.
pub const ROW: &str = "ports.row";
/// Acción «Cerrar proceso» / «¿Cerrar proceso?»; `extra` = PID.
pub const KILL: &str = "ports.kill";
/// Acción «Cancelar» de la confirmación; `extra` = PID.
pub const KILL_CANCEL: &str = "ports.kill_cancel";
/// Chip de filtro de protocolo; `extra` = 0 Todos, 1 TCP, 2 UDP.
pub const FILTER: &str = "ports.filter";
/// Botón × del aviso temporal.
pub const NOTICE_CLOSE: &str = "ports.notice_close";

/// Alto de la fila de grupo y de la fila hija de puerto, en DIP.
pub const GROUP_H: f32 = 40.0;
pub const CHILD_H: f32 = 30.0;

const NOTICE_H: f32 = 26.0;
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
/// Glifo de la × del buscador y del aviso.
const CLEAR_GLYPH: &str = "\u{E711}";
/// Glifo de actualizar.
const REFRESH_GLYPH: &str = "\u{E72C}";
/// Glifos de plegado.
const CHEVRON_DOWN_GLYPH: &str = "\u{E70D}";
const CHEVRON_RIGHT_GLYPH: &str = "\u{E76C}";
/// Glifo de candado para procesos protegidos.
const LOCK_GLYPH: &str = "\u{E72E}";
/// Glifo de apagado para cerrar el proceso.
const POWER_GLYPH: &str = "\u{E7E8}";
/// Glifos de aviso correcto y de error.
const CHECK_GLYPH: &str = "\u{E73E}";
const ERROR_GLYPH: &str = "\u{E783}";
/// Radio de la caja del buscador.
const SEARCH_RADIUS: f32 = 10.0;
/// Lado del botón × dentro del buscador.
const CLEAR_DIP: f32 = 22.0;
/// Ancho reservado a la barra de scroll y grosor visible de la barra.
const SCROLLBAR_SPACE: f32 = 8.0;
const SCROLLBAR_W: f32 = 6.0;
const SCROLLBAR_MIN: f32 = 24.0;
/// Filas que avanza una muesca de rueda.
const WHEEL_ROWS: f32 = 3.0;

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

/// Filtro de protocolo de la barra segmentada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PortFilter {
    #[default]
    All,
    Tcp,
    Udp,
}

impl PortFilter {
    /// Número de opciones del filtro (Todos, TCP, UDP).
    pub const COUNT: usize = 3;

    /// Índice de la opción en la barra (`extra` de la región [`FILTER`]).
    pub const fn index(self) -> u64 {
        match self {
            PortFilter::All => 0,
            PortFilter::Tcp => 1,
            PortFilter::Udp => 2,
        }
    }

    /// Reconstruye el filtro desde el `extra` de la región [`FILTER`].
    pub fn from_index(index: u64) -> Option<Self> {
        match index {
            0 => Some(PortFilter::All),
            1 => Some(PortFilter::Tcp),
            2 => Some(PortFilter::Udp),
            _ => None,
        }
    }

    /// Indica si el protocolo pasa el filtro.
    pub fn matches(self, protocol: Protocol) -> bool {
        match self {
            PortFilter::All => true,
            PortFilter::Tcp => protocol == Protocol::Tcp,
            PortFilter::Udp => protocol == Protocol::Udp,
        }
    }
}

/// Proceso dueño de uno o más puertos visibles tras aplicar búsqueda y filtro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortGroup<'a> {
    pub pid: u32,
    pub process: String,
    pub path: Option<PathBuf>,
    /// Entradas del proceso ordenadas por número de puerto.
    pub entries: Vec<&'a PortEntry>,
}

impl PortGroup<'_> {
    /// Nombre visible del proceso, traducido si no se pudo resolver.
    pub fn label(&self) -> String {
        process_label(&self.process)
    }
}

/// Confirmación pendiente de cerrar un PID; caduca a los [`CONFIRM_WINDOW`].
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

/// Aviso temporal sobre el pie.
#[derive(Clone, Debug)]
enum NoticeKind {
    Killed,
    Failed { error: KillError },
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
        !matches!(self.kind, NoticeKind::Killed)
    }

    /// Texto humano del aviso; el detalle técnico del fallo va al log.
    fn text(&self) -> String {
        match &self.kind {
            NoticeKind::Killed => tr("ports.killed", "Proceso cerrado."),
            NoticeKind::Failed { error } => tr(error.key(), error.fallback()),
            NoticeKind::External(text) => text.clone(),
        }
    }
}

/// Tipo de fila del layout virtualizado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutKind {
    Group {
        group: usize,
    },
    Child {
        group: usize,
        entry: usize,
        last: bool,
    },
}

/// Fila del layout de la lista agrupada, con su `y` relativa al inicio del contenido.
#[derive(Clone, Copy, Debug)]
struct LayoutRow {
    kind: LayoutKind,
    pid: u32,
    y: f32,
    h: f32,
}

/// Solo en pruebas: permite simular textos ya integrados en los locales.
#[cfg(test)]
mod test_text {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static OVERRIDES: RefCell<HashMap<&'static str, String>> = RefCell::new(HashMap::new());
    }

    pub fn set(key: &'static str, value: &str) {
        OVERRIDES.with(|map| {
            map.borrow_mut().insert(key, value.to_string());
        });
    }

    pub fn clear() {
        OVERRIDES.with(|map| map.borrow_mut().clear());
    }

    pub fn get(key: &str) -> Option<String> {
        OVERRIDES.with(|map| map.borrow().get(key).cloned())
    }
}

fn tr(key: &str, fallback: &str) -> String {
    #[cfg(test)]
    if let Some(value) = test_text::get(key) {
        return value;
    }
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
fn process_label(process: &str) -> String {
    if process.is_empty() || process == UNKNOWN_PROCESS {
        tr("ports.unknown_process", "Proceso desconocido")
    } else {
        process.to_string()
    }
}

/// Clave de orden de un grupo: nombre en minúsculas sin tildes; los desconocidos al final.
fn group_name_key(process: &str) -> String {
    if process.is_empty() || process == UNKNOWN_PROCESS {
        "\u{10FFFF}".to_string()
    } else {
        normalize_query(process)
    }
}

fn sort_group_entries(group: &mut PortGroup<'_>) {
    group.entries.sort_by(|a, b| {
        a.port
            .cmp(&b.port)
            .then_with(|| a.protocol.cmp(&b.protocol))
            .then_with(|| a.family.cmp(&b.family))
            .then_with(|| a.address.cmp(&b.address))
    });
}

/// Agrupa por PID las entradas que pasan el filtro de protocolo y la búsqueda.
///
/// Orden documentado: grupos por nombre de proceso ascendente (sin distinguir
/// mayúsculas ni tildes; desconocidos al final), con los procesos protegidos (DUX, PID
/// 0 y 4) siempre al final; empates por PID. Dentro de cada grupo, puertos por número
/// ascendente (empates: protocolo, familia y dirección).
pub fn group_entries<'a>(
    entries: &'a [PortEntry],
    query: &str,
    filter: PortFilter,
) -> Vec<PortGroup<'a>> {
    let tokens = query_tokens(query);
    let mut by_pid: HashMap<u32, PortGroup<'a>> = HashMap::new();
    for entry in entries {
        if !filter.matches(entry.protocol) || !tokens_match(&search_haystack(entry), &tokens) {
            continue;
        }
        let group = by_pid.entry(entry.pid).or_insert_with(|| PortGroup {
            pid: entry.pid,
            process: entry.process.clone(),
            path: entry.path.clone(),
            entries: Vec::new(),
        });
        // Si una entrada no resolvió nombre o ruta, aprovecha la de otra del mismo PID.
        if (group.process.is_empty() || group.process == UNKNOWN_PROCESS)
            && !(entry.process.is_empty() || entry.process == UNKNOWN_PROCESS)
        {
            group.process = entry.process.clone();
        }
        if group.path.is_none() && entry.path.is_some() {
            group.path = entry.path.clone();
        }
        group.entries.push(entry);
    }
    let mut groups: Vec<PortGroup<'a>> = by_pid.into_values().collect();
    for group in &mut groups {
        sort_group_entries(group);
    }
    groups.sort_by(|a, b| {
        is_protected_pid(a.pid)
            .cmp(&is_protected_pid(b.pid))
            .then_with(|| group_name_key(&a.process).cmp(&group_name_key(&b.process)))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    groups
}

fn plural_ports(count: usize) -> String {
    if count == 1 {
        tr("ports.port_one", "1 puerto")
    } else {
        tr("ports.port_many", "{count} puertos").replace("{count}", &count.to_string())
    }
}

fn plural_processes(count: usize) -> String {
    if count == 1 {
        tr("ports.process_one", "1 proceso")
    } else {
        tr("ports.process_many", "{count} procesos").replace("{count}", &count.to_string())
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

/// Parte visible de `rect` dentro de `clip`, o `None` si queda fuera.
fn clip_rect(rect: Rect, clip: Rect) -> Option<Rect> {
    let x0 = rect.x.max(clip.x);
    let y0 = rect.y.max(clip.y);
    let x1 = (rect.x + rect.w).min(clip.x + clip.w);
    let y1 = (rect.y + rect.h).min(clip.y + clip.h);
    if x1 > x0 && y1 > y0 {
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    } else {
        None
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

/// Caja de búsqueda sin borde de foco permanente: borde tenue y algo más marcado al teclear.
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
    let has_text = !search.edit.is_empty();
    let border = if focused && has_text {
        theme.accent.with_alpha(110)
    } else {
        theme.border
    };
    painter.rounded_rect(rect, SEARCH_RADIUS, border)?;
    let stroke = 1.0;
    let inner = Rect::new(
        rect.x + stroke,
        rect.y + stroke,
        (rect.w - stroke * 2.0).max(0.0),
        (rect.h - stroke * 2.0).max(0.0),
    );
    painter.rounded_rect(inner, (SEARCH_RADIUS - stroke).max(0.0), theme.card)?;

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

/// Construye el layout de filas visibles (grupos + hijas desplegadas) y su alto total.
fn build_layout(
    groups: &[PortGroup<'_>],
    collapsed: &HashSet<u32>,
    group_h: f32,
    child_h: f32,
) -> (Vec<LayoutRow>, f32) {
    let mut rows = Vec::new();
    let mut y = 0.0_f32;
    'outer: for (group_index, group) in groups.iter().enumerate() {
        if rows.len() >= MAX_ROWS {
            break;
        }
        rows.push(LayoutRow {
            kind: LayoutKind::Group { group: group_index },
            pid: group.pid,
            y,
            h: group_h,
        });
        y += group_h;
        if collapsed.contains(&group.pid) {
            continue;
        }
        let last_index = group.entries.len().saturating_sub(1);
        for (entry_index, _) in group.entries.iter().enumerate() {
            if rows.len() >= MAX_ROWS {
                break 'outer;
            }
            rows.push(LayoutRow {
                kind: LayoutKind::Child {
                    group: group_index,
                    entry: entry_index,
                    last: entry_index == last_index,
                },
                pid: group.pid,
                y,
                h: child_h,
            });
            y += child_h;
        }
    }
    (rows, y)
}

type SampleFn = fn() -> Vec<PortEntry>;
type KillFn = fn(u32) -> std::result::Result<(), KillError>;

/// Panel de Puertos. La lista se toma al crear el panel y se refresca cada
/// [`REFRESH_INTERVAL`] desde [`PortsPanel::tick`].
pub struct PortsPanel {
    entries: Vec<PortEntry>,
    last_sample: Instant,
    search: TextField,
    filter: PortFilter,
    /// PID seleccionado (grupo resaltado).
    selected: Option<u32>,
    /// Grupos plegados, por PID; se conserva entre refrescos mientras el PID exista.
    collapsed: HashSet<u32>,
    confirm: Option<PendingKill>,
    notice: Option<Notice>,
    /// Desplazamiento vertical y estado auxiliar de la lista.
    list: dux_ui::list::ListState,
    list_view_h: f32,
    content_h: f32,
    /// Layout de la última vista para resolver clics en filas hijas.
    layout: Vec<LayoutRow>,
    /// Región bajo el puntero para resaltar filas y acciones.
    hover: Option<(&'static str, u64)>,
    hits: Hits,
    /// Icono PNG por ruta de ejecutable, o `None` si no se pudo obtener.
    icons: HashMap<PathBuf, Option<Vec<u8>>>,
    /// Fuente de la lista; las pruebas la sustituyen por datos fijos.
    sample: SampleFn,
    /// Cierre de procesos; las pruebas lo sustituyen para no matar nada real.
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
            filter: PortFilter::All,
            selected: None,
            collapsed: HashSet::new(),
            confirm: None,
            notice: None,
            list: dux_ui::list::ListState::new(),
            list_view_h: 0.0,
            content_h: 0.0,
            layout: Vec::new(),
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

    /// Toma una muestra nueva y conserva búsqueda, filtro, selección y grupos plegados
    /// mientras su PID siga existiendo.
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
        self.collapsed
            .retain(|pid| entries.iter().any(|entry| entry.pid == *pid));
        let hover_valid = match self.hover {
            None => true,
            // Las filas hijas se indexan por posición en el layout: caducan al refrescar.
            Some((ROW, _)) => false,
            Some((_, 0)) => true,
            Some((_, value)) => entries.iter().any(|entry| u64::from(entry.pid) == value),
        };
        if !hover_valid {
            self.hover = None;
        }
    }

    /// Entradas de la última muestra (sin filtrar).
    pub fn entries(&self) -> &[PortEntry] {
        &self.entries
    }

    /// Filtro de protocolo activo.
    pub fn filter(&self) -> PortFilter {
        self.filter
    }

    /// Cambia el filtro de protocolo y vuelve al inicio de la lista.
    pub fn set_filter(&mut self, filter: PortFilter) {
        if self.filter != filter {
            self.filter = filter;
            self.confirm = None;
            self.list.scroll = 0.0;
        }
    }

    /// PID seleccionado, si lo hay.
    pub fn selected_pid(&self) -> Option<u32> {
        self.selected
    }

    /// PID pendiente de confirmar para cerrar, si lo hay.
    pub fn pending_kill(&self) -> Option<u32> {
        self.confirm.map(|pending| pending.pid)
    }

    /// Indica si el grupo del PID está plegado.
    pub fn is_collapsed(&self, pid: u32) -> bool {
        self.collapsed.contains(&pid)
    }

    /// Grupos visibles según la búsqueda y el filtro actuales, en orden de presentación.
    pub fn groups(&self) -> Vec<PortGroup<'_>> {
        group_entries(&self.entries, self.search.edit.text(), self.filter)
    }

    /// Entradas visibles (búsqueda + filtro) en orden de presentación: grupos y puertos.
    pub fn visible_entries(&self) -> Vec<&PortEntry> {
        self.groups()
            .into_iter()
            .flat_map(|group| group.entries)
            .collect()
    }

    /// Texto del contador del pie: «N puertos · M procesos» o «Mostrando N de M · …».
    pub fn count_summary(&self) -> String {
        let groups = self.groups();
        self.count_text(&groups)
    }

    fn count_text(&self, groups: &[PortGroup<'_>]) -> String {
        let shown: usize = groups.iter().map(|group| group.entries.len()).sum();
        let total = self.entries.len();
        let filtering =
            !self.search.edit.text().trim().is_empty() || self.filter != PortFilter::All;
        let head = if filtering {
            tr("ports.showing", "Mostrando {shown} de {total}")
                .replace("{shown}", &shown.to_string())
                .replace("{total}", &total.to_string())
        } else {
            plural_ports(shown)
        };
        format!("{head} · {}", plural_processes(groups.len()))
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

    /// Resalta la fila, chip o acción bajo el puntero; devuelve si cambió el hover.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let next = self
            .hits
            .hit(x, y)
            .filter(|hit| {
                matches!(
                    hit.id,
                    GROUP | ROW | KILL | KILL_CANCEL | REFRESH | CLEAR | FILTER | NOTICE_CLOSE
                )
            })
            .map(|hit| (hit.id, hit.extra));
        if next == self.hover {
            return false;
        }
        self.hover = next;
        true
    }

    /// Muestra un error externo como aviso temporal.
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

    /// Alto total del contenido con la búsqueda, el filtro y el plegado actuales.
    fn layout_height(&self) -> f32 {
        let groups = self.groups();
        build_layout(&groups, &self.collapsed, GROUP_H, CHILD_H).1
    }

    fn max_scroll(&self) -> f32 {
        (self.layout_height() - self.list_view_h).max(0.0)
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

    fn toggle_group(&mut self, pid: u32) {
        if !self.collapsed.remove(&pid) {
            self.collapsed.insert(pid);
        }
        // Si el grupo queda plegado, el scroll puede pasarse del máximo hasta el próximo dibujo.
        let max = self.max_scroll();
        if self.list.scroll > max {
            self.list.scroll = max;
        }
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
            FILTER => {
                if let Some(filter) = PortFilter::from_index(extra) {
                    self.filter = filter;
                    self.confirm = None;
                    self.list.scroll = 0.0;
                    self.hover = Some((FILTER, extra));
                }
            }
            GROUP => {
                let pid = extra as u32;
                self.selected = Some(pid);
                self.confirm = None;
                self.toggle_group(pid);
            }
            ROW => {
                if let Some(row) = self.layout.get(extra as usize) {
                    self.selected = Some(row.pid);
                }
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
            KILL_CANCEL => {
                self.confirm = None;
            }
            NOTICE_CLOSE => {
                self.notice = None;
            }
            _ => {}
        }
    }

    /// Primer clic: marca el PID pendiente. Segundo clic dentro de [`CONFIRM_WINDOW`]:
    /// cierra el proceso, refresca la lista y deja un aviso humano.
    fn on_kill_click(&mut self, pid: u32, now: Instant) {
        let confirmed = self
            .confirm
            .is_some_and(|pending| pending.pid == pid && pending.is_active(now));
        if confirmed {
            self.confirm = None;
            match (self.kill)(pid) {
                Ok(()) => {
                    self.notice = Some(Notice {
                        kind: NoticeKind::Killed,
                        at: now,
                    });
                    self.refresh();
                }
                Err(error) => {
                    dux_core::logging::warn(&format!(
                        "Puertos: no se pudo cerrar el proceso PID {pid}: {error:?}"
                    ));
                    let gone = matches!(error, KillError::Gone);
                    self.notice = Some(Notice {
                        kind: NoticeKind::Failed { error },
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
            let page = (self.list_view_h - CHILD_H).max(CHILD_H);
            match vk {
                // Flechas y RePág/AvPág desplazan la lista; Inicio/Fin van a los extremos.
                0x26 => return self.scroll_by(-CHILD_H),
                0x28 => return self.scroll_by(CHILD_H),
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
        if self.list_view_h <= 0.0 || delta == 0 {
            return false;
        }
        let step = delta as f32 / 120.0 * CHILD_H * WHEEL_ROWS;
        if !step.is_finite() {
            return false;
        }
        let before = self.list.scroll;
        let next = (before - step).clamp(0.0, self.max_scroll());
        self.list.scroll = if next.is_finite() { next } else { 0.0 };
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
    /// de búsqueda, filtros Todos/TCP/UDP, lista agrupada por proceso y pie con contador.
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

        // Cabecera compacta: buscador con lupa y × a la izquierda; Actualizar (icono) a la derecha.
        let bar_y = if embedded { 2.0 } else { 84.0 };
        let bar_h = if embedded { 32.0 } else { 36.0 };
        let refresh_w = bar_h;
        let gap = 8.0;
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
        let refresh_hover = self.hover == Some((REFRESH, 0));
        painter.rounded_rect(
            refresh_rect,
            9.0,
            if refresh_hover {
                theme.glass_hover
            } else {
                theme.glass
            },
        )?;
        painter.round_rect_stroke(
            refresh_rect,
            9.0,
            1.0,
            if refresh_hover {
                theme.border
            } else {
                theme.line
            },
        )?;
        painter.icon(
            REFRESH_GLYPH,
            refresh_rect,
            if embedded { 13.0 } else { 14.0 },
            if refresh_hover {
                theme.text
            } else {
                theme.muted
            },
            Align::Center,
        )?;
        self.hits.add_painted(painter, REFRESH, refresh_rect, 0);

        // Barra de filtros: Todos | TCP | UDP.
        let filters_y = bar_y + bar_h + if embedded { 6.0 } else { 10.0 };
        let filter_h = if embedded { 24.0 } else { 26.0 };
        let filter_size = if embedded { 11.0 } else { 11.5 };
        let filter_labels = [
            tr("ports.filter.all", "Todos"),
            tr("ports.filter.tcp", "TCP"),
            tr("ports.filter.udp", "UDP"),
        ];
        let filter_pad = 2.0;
        let filter_gap = 2.0;
        let mut chip_widths = [0.0_f32; PortFilter::COUNT];
        let mut chips_total = filter_pad * 2.0;
        for (index, label) in filter_labels.iter().enumerate() {
            chip_widths[index] = (painter.measure_text(label, filter_size, 600) + 22.0).max(44.0);
            chips_total += chip_widths[index];
            if index + 1 < PortFilter::COUNT {
                chips_total += filter_gap;
            }
        }
        let filter_track = Rect::new(margin, filters_y, chips_total, filter_h);
        painter.rounded_rect(filter_track, 8.0, theme.glass)?;
        let mut chip_x = filter_track.x + filter_pad;
        for (index, label) in filter_labels.iter().enumerate() {
            let chip = Rect::new(
                chip_x,
                filter_track.y + filter_pad,
                chip_widths[index],
                filter_h - filter_pad * 2.0,
            );
            let active = self.filter.index() as usize == index;
            let hovered = self.hover == Some((FILTER, index as u64));
            if active {
                painter.rounded_rect(chip, 6.0, theme.accent_soft)?;
                painter.round_rect_stroke(chip, 6.0, 1.0, theme.border)?;
            } else if hovered {
                painter.rounded_rect(chip, 6.0, theme.glass_strong)?;
            }
            painter.text(
                label,
                chip,
                TextStyle::new(
                    filter_size,
                    if active { 600 } else { 500 },
                    if active { theme.text } else { theme.muted },
                    Align::Center,
                ),
            )?;
            self.hits.add_painted(painter, FILTER, chip, index as u64);
            chip_x += chip_widths[index] + filter_gap;
        }

        let card_top = filters_y + filter_h + if embedded { 8.0 } else { 10.0 };
        let footer_h = if embedded { 26.0 } else { 34.0 };
        let footer_y = height - footer_h;

        let notice_active = self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.is_active(now));
        let notice_space = if notice_active { NOTICE_H + 4.0 } else { 0.0 };
        let card_bottom = footer_y - 4.0 - notice_space;

        let groups = group_entries(&self.entries, self.search.edit.text(), self.filter);
        let card_h = card_bottom - card_top;
        let confirm_pid = self
            .confirm
            .filter(|pending| pending.is_active(now))
            .map(|pending| pending.pid);

        if card_h > 56.0 {
            let card = Rect::new(margin, card_top, inner_w, card_h);
            if embedded {
                widgets::glass_card(painter, theme, card, 14.0, None)?;
            } else {
                painter.rounded_rect(card, 16.0, theme.card)?;
                painter.round_rect_stroke(card, 16.0, 1.0, theme.line)?;
            }
            let list_rect = Rect::new(
                card.x + 4.0,
                card.y + 4.0,
                (card.w - 8.0).max(0.0),
                (card.h - 8.0).max(0.0),
            );
            self.list_view_h = list_rect.h;

            if groups.is_empty() {
                self.layout.clear();
                self.content_h = 0.0;
                self.list.scroll = 0.0;
                let (glyph, title, description) = if self.entries.is_empty() {
                    (
                        HEADER_GLYPH,
                        tr("ports.empty", "No hay puertos en escucha"),
                        String::new(),
                    )
                } else if !self.search.edit.is_empty() {
                    (
                        SEARCH_GLYPH,
                        tr("ports.no_results", "Ningún puerto coincide con la búsqueda"),
                        tr(
                            "ports.no_results_hint",
                            "Prueba con otro puerto, proceso o PID",
                        ),
                    )
                } else {
                    let protocol = match self.filter {
                        PortFilter::Udp => tr("ports.protocol.udp", "UDP"),
                        PortFilter::Tcp => tr("ports.protocol.tcp", "TCP"),
                        PortFilter::All => String::new(),
                    };
                    (
                        HEADER_GLYPH,
                        tr("ports.filter_empty", "No hay puertos {protocol}")
                            .replace("{protocol}", &protocol),
                        tr(
                            "ports.no_results_hint",
                            "Prueba con otro puerto, proceso o PID",
                        ),
                    )
                };
                kit::draw_empty_state(
                    painter,
                    theme,
                    list_rect,
                    &EmptyState {
                        glyph,
                        title: &title,
                        description: &description,
                        action_label: None,
                    },
                )?;
            } else {
                let (layout, content_h) = build_layout(&groups, &self.collapsed, GROUP_H, CHILD_H);
                self.layout = layout;
                self.content_h = content_h;
                let max_scroll = (content_h - list_rect.h).max(0.0);
                self.list.scroll = if self.list.scroll.is_finite() {
                    self.list.scroll.clamp(0.0, max_scroll)
                } else {
                    0.0
                };
                let scroll = self.list.scroll;
                let has_bar = max_scroll > 0.0;
                let row_w = (list_rect.w - if has_bar { SCROLLBAR_SPACE } else { 0.0 }).max(0.0);
                let list_bottom = list_rect.y + list_rect.h;

                let confirm_label = tr("ports.kill_confirm", "¿Cerrar proceso?");
                let cancel_label = tr("ports.kill_cancel", "Cancelar");
                let kill_label = tr("ports.kill", "Cerrar proceso");
                let protected_label = tr("ports.protected", "Protegido");
                let tcp_label = tr("ports.protocol.tcp", "TCP");
                let udp_label = tr("ports.protocol.udp", "UDP");
                let name_size = 13.0_f32;
                let pid_size = 11.5_f32;
                let action_size = 11.5_f32;
                let count_size = 11.5_f32;
                let addr_size = if embedded { 11.5 } else { 12.0 };

                // Ancho fijo de la zona de acción (alinea el contador de todos los grupos).
                let kill_w =
                    7.0 + 12.0 + 5.0 + painter.measure_text(&kill_label, action_size, 600) + 7.0;
                let confirm_w = 14.0 + painter.measure_text(&confirm_label, action_size, 700);
                let cancel_w = 12.0 + painter.measure_text(&cancel_label, action_size, 600);
                let zone_w = kill_w.max(confirm_w + 2.0 + cancel_w);
                let aux_h = if embedded { 24.0 } else { 26.0 };

                let selected_pid = self.selected;
                let hover = self.hover;
                let collapsed = &self.collapsed;
                let rows = &self.layout;
                let icons = &mut self.icons;
                let hits = &mut self.hits;

                painter.push_clip(list_rect);
                for (row_index, lrow) in rows.iter().enumerate() {
                    let top = list_rect.y - scroll + lrow.y;
                    let bottom = top + lrow.h;
                    if bottom <= list_rect.y || top >= list_bottom {
                        continue;
                    }
                    let row = Rect::new(list_rect.x, top, row_w, lrow.h);
                    match lrow.kind {
                        LayoutKind::Group { group } => {
                            let Some(g) = groups.get(group) else {
                                continue;
                            };
                            let pid = g.pid;
                            let pid_u64 = u64::from(pid);
                            let protected = is_protected_pid(pid);
                            let confirming = confirm_pid == Some(pid);
                            let selected = selected_pid == Some(pid);
                            let hovered = matches!(
                                hover,
                                Some((GROUP | KILL | KILL_CANCEL, id)) if id == pid_u64
                            );
                            let is_collapsed = collapsed.contains(&pid);

                            if let Some(clipped) = clip_rect(row, list_rect) {
                                hits.add_painted(painter, GROUP, clipped, pid_u64);
                            }

                            let inset = Rect::new(
                                row.x + 2.0,
                                row.y + 1.0,
                                (row.w - 4.0).max(0.0),
                                (row.h - 2.0).max(0.0),
                            );
                            if confirming {
                                painter.rounded_rect(
                                    inset,
                                    9.0,
                                    theme
                                        .danger
                                        .with_alpha(if theme.is_light { 20 } else { 30 }),
                                )?;
                            } else if selected {
                                painter.rounded_rect(inset, 9.0, theme.accent_soft)?;
                            } else if hovered {
                                painter.rounded_rect(inset, 9.0, theme.glass_strong)?;
                            }

                            // Chevron de plegado.
                            painter.icon(
                                if is_collapsed {
                                    CHEVRON_RIGHT_GLYPH
                                } else {
                                    CHEVRON_DOWN_GLYPH
                                },
                                Rect::new(row.x + 8.0, row.y + (row.h - 16.0) / 2.0, 16.0, 16.0),
                                9.5,
                                theme.muted,
                                Align::Center,
                            )?;

                            // Icono real del proceso (caché) o ficha con la inicial.
                            let icon_rect = Rect::new(
                                row.x + 28.0,
                                row.y + (row.h - ICON_DIP) / 2.0,
                                ICON_DIP,
                                ICON_DIP,
                            );
                            let icon = g.path.as_deref().and_then(|path| cached_icon(icons, path));
                            let icon_painted = icon
                                .is_some_and(|bytes| painter.image(icon_rect, 3.5, bytes).is_ok());
                            let label = process_label(&g.process);
                            if !icon_painted {
                                painter.rounded_rect(icon_rect, 4.0, theme.accent_soft)?;
                                painter.text(
                                    &initial_of(&label),
                                    icon_rect,
                                    TextStyle::new(9.5, 700, theme.accent, Align::Center),
                                )?;
                            }

                            let name_x = row.x + 52.0;
                            let right = row.x + row.w - 10.0;
                            let zone_x = right - zone_w;
                            let action_y = row.y + (row.h - aux_h) / 2.0;

                            // Contador de puertos del grupo, alineado a la derecha junto a la acción.
                            let count_text = plural_ports(g.entries.len());
                            let count_w = painter.measure_text(&count_text, count_size, 500);
                            let mut content_right = zone_x - 10.0;
                            if content_right - count_w >= name_x + 96.0 {
                                painter.text(
                                    &count_text,
                                    Rect::new(content_right - count_w, row.y, count_w, row.h),
                                    TextStyle::new(count_size, 500, theme.muted, Align::Right),
                                )?;
                                content_right -= count_w + 10.0;
                            }

                            // Nombre + PID (monoespaciado) con el espacio que sobra.
                            let pid_text = format!("PID {pid}");
                            let pid_w = painter.measure_text_mono(&pid_text, pid_size, 400);
                            let show_pid = content_right - 8.0 - pid_w >= name_x + 60.0;
                            let name_max = if show_pid {
                                content_right - 8.0 - pid_w - 8.0 - name_x
                            } else {
                                (content_right - 8.0 - name_x).max(0.0)
                            };
                            let name = ellipsize(painter, &label, name_size, 600, name_max);
                            let name_color = if g.process.is_empty() || g.process == UNKNOWN_PROCESS
                            {
                                theme.muted
                            } else {
                                theme.text
                            };
                            let name_drawn_w = painter
                                .measure_text(&name, name_size, 600)
                                .min(name_max.max(0.0));
                            if !name.is_empty() {
                                painter.text(
                                    &name,
                                    Rect::new(name_x, row.y, name_max.max(0.0), row.h),
                                    TextStyle::new(name_size, 600, name_color, Align::Left),
                                )?;
                            }
                            if show_pid {
                                painter.text(
                                    &pid_text,
                                    Rect::new(
                                        name_x + name_drawn_w + 8.0,
                                        row.y,
                                        pid_w + 2.0,
                                        row.h,
                                    ),
                                    TextStyle::mono(pid_size, 400, theme.muted, Align::Left),
                                )?;
                            }

                            if protected {
                                // Insignia «Protegido»: nunca hay acción de cierre.
                                let badge_w = 6.0
                                    + 11.0
                                    + 4.0
                                    + painter.measure_text(&protected_label, 10.5, 600)
                                    + 8.0;
                                let badge_w = badge_w.min(zone_w);
                                let badge = Rect::new(
                                    right - badge_w,
                                    row.y + (row.h - 22.0) / 2.0,
                                    badge_w,
                                    22.0,
                                );
                                painter.rounded_rect(badge, 6.0, theme.glass_strong)?;
                                painter.icon(
                                    LOCK_GLYPH,
                                    Rect::new(badge.x + 6.0, badge.y, 11.0, badge.h),
                                    10.0,
                                    theme.muted,
                                    Align::Center,
                                )?;
                                painter.text(
                                    &protected_label,
                                    Rect::new(
                                        badge.x + 6.0 + 11.0 + 4.0,
                                        badge.y,
                                        (badge.w - 6.0 - 11.0 - 4.0 - 4.0).max(0.0),
                                        badge.h,
                                    ),
                                    TextStyle::new(10.5, 600, theme.muted, Align::Left),
                                )?;
                            } else if confirming {
                                // Segundo paso: «¿Cerrar proceso?» queda pegado al borde
                                // derecho (bajo el puntero) y «Cancelar» a su izquierda.
                                let confirm_rect =
                                    Rect::new(right - confirm_w, action_y, confirm_w, aux_h);
                                painter.rounded_rect(
                                    confirm_rect,
                                    7.0,
                                    theme
                                        .danger
                                        .with_alpha(if theme.is_light { 22 } else { 34 }),
                                )?;
                                painter.text(
                                    &confirm_label,
                                    confirm_rect,
                                    TextStyle::new(action_size, 700, theme.danger, Align::Center),
                                )?;
                                let cancel_rect = Rect::new(
                                    confirm_rect.x - 2.0 - cancel_w,
                                    action_y,
                                    cancel_w,
                                    aux_h,
                                );
                                let cancel_hover = hover == Some((KILL_CANCEL, pid_u64));
                                if cancel_hover {
                                    painter.rounded_rect(cancel_rect, 7.0, theme.glass_hover)?;
                                }
                                painter.text(
                                    &cancel_label,
                                    cancel_rect,
                                    TextStyle::new(
                                        action_size,
                                        600,
                                        if cancel_hover {
                                            theme.text
                                        } else {
                                            theme.muted
                                        },
                                        Align::Center,
                                    ),
                                )?;
                                if let Some(clipped) = clip_rect(confirm_rect, list_rect) {
                                    hits.add_painted(painter, KILL, clipped, pid_u64);
                                }
                                if let Some(clipped) = clip_rect(cancel_rect, list_rect) {
                                    hits.add_painted(painter, KILL_CANCEL, clipped, pid_u64);
                                }
                            } else {
                                // Acción fantasma: solo se pinta con hover, selección o confirmación.
                                let kill_rect = Rect::new(right - kill_w, action_y, kill_w, aux_h);
                                if let Some(clipped) = clip_rect(kill_rect, list_rect) {
                                    hits.add_painted(painter, KILL, clipped, pid_u64);
                                }
                                if hovered || selected {
                                    let action_hover = hover == Some((KILL, pid_u64));
                                    if action_hover {
                                        painter.rounded_rect(
                                            kill_rect,
                                            7.0,
                                            theme.danger.with_alpha(if theme.is_light {
                                                22
                                            } else {
                                                32
                                            }),
                                        )?;
                                    }
                                    let color = if action_hover {
                                        theme.danger
                                    } else {
                                        theme.muted
                                    };
                                    painter.icon(
                                        POWER_GLYPH,
                                        Rect::new(
                                            kill_rect.x + 7.0,
                                            kill_rect.y,
                                            12.0,
                                            kill_rect.h,
                                        ),
                                        action_size,
                                        color,
                                        Align::Center,
                                    )?;
                                    painter.text(
                                        &kill_label,
                                        Rect::new(
                                            kill_rect.x + 7.0 + 12.0 + 5.0,
                                            kill_rect.y,
                                            (kill_w - 7.0 - 12.0 - 5.0 - 7.0).max(0.0),
                                            kill_rect.h,
                                        ),
                                        TextStyle::new(action_size, 600, color, Align::Left),
                                    )?;
                                }
                            }

                            if is_collapsed && row_index + 1 < rows.len() {
                                painter.hline(
                                    row.x + 10.0,
                                    row.y + row.h - 0.5,
                                    (row.w - 20.0).max(0.0),
                                    1.0,
                                    theme.line,
                                )?;
                            }
                        }
                        LayoutKind::Child { group, entry, last } => {
                            let Some(g) = groups.get(group) else {
                                continue;
                            };
                            let Some(port_entry) = g.entries.get(entry) else {
                                continue;
                            };
                            let child_hovered = hover == Some((ROW, row_index as u64));
                            if let Some(clipped) = clip_rect(row, list_rect) {
                                hits.add_painted(painter, ROW, clipped, row_index as u64);
                            }
                            let inset = Rect::new(
                                row.x + 2.0,
                                row.y + 1.0,
                                (row.w - 4.0).max(0.0),
                                (row.h - 2.0).max(0.0),
                            );
                            if child_hovered {
                                painter.rounded_rect(inset, 8.0, theme.glass)?;
                            }
                            // Guía vertical sutil que conecta las hijas con su proceso.
                            painter.rounded_rect(
                                Rect::new(row.x + 20.0, row.y, 1.0, row.h),
                                0.0,
                                theme.line,
                            )?;

                            // Chip de protocolo pequeño y neutro.
                            let chip =
                                Rect::new(row.x + 52.0, row.y + (row.h - 18.0) / 2.0, 36.0, 18.0);
                            let (proto_fill, proto_stroke, proto_color, proto_label) =
                                match port_entry.protocol {
                                    Protocol::Tcp => {
                                        (Some(theme.accent_soft), None, theme.text, &tcp_label)
                                    }
                                    Protocol::Udp => {
                                        (None, Some(theme.border), theme.muted, &udp_label)
                                    }
                                };
                            if let Some(fill) = proto_fill {
                                painter.rounded_rect(chip, 5.0, fill)?;
                            }
                            if let Some(stroke) = proto_stroke {
                                painter.round_rect_stroke(chip, 5.0, 1.0, stroke)?;
                            }
                            painter.text(
                                proto_label,
                                chip,
                                TextStyle::new(10.0, 700, proto_color, Align::Center),
                            )?;

                            let addr_x = chip.x + chip.w + 10.0;
                            let addr_w = (row.x + row.w - 12.0 - addr_x).max(0.0);
                            if addr_w > 0.0 {
                                draw_endpoint(
                                    painter,
                                    Rect::new(addr_x, row.y, addr_w, row.h),
                                    port_entry,
                                    addr_size,
                                    theme,
                                )?;
                            }

                            if last && row_index + 1 < rows.len() {
                                painter.hline(
                                    row.x + 10.0,
                                    row.y + row.h - 0.5,
                                    (row.w - 20.0).max(0.0),
                                    1.0,
                                    theme.line,
                                )?;
                            }
                        }
                    }
                }
                painter.pop_clip();

                // Barra de scroll fina (6 DIP).
                if has_bar {
                    let track = list_rect.h;
                    let thumb = (track * track / content_h).clamp(SCROLLBAR_MIN.min(track), track);
                    let y = list_rect.y
                        + (track - thumb)
                            * if max_scroll > 0.0 {
                                scroll / max_scroll
                            } else {
                                0.0
                            };
                    painter.rounded_rect(
                        Rect::new(
                            list_rect.x + list_rect.w - SCROLLBAR_W,
                            y,
                            SCROLLBAR_W,
                            thumb,
                        ),
                        SCROLLBAR_W / 2.0,
                        theme
                            .muted
                            .with_alpha(if theme.is_light { 96 } else { 110 }),
                    )?;
                }
            }
        } else {
            self.layout.clear();
            self.content_h = 0.0;
        }

        // Pie: punto de acento y contador a la izquierda.
        let count_text = self.count_text(&groups);
        let footer_size = if embedded { 11.5 } else { 12.0 };
        let dot = Rect::new(margin + 3.0, footer_y + (footer_h - 6.0) / 2.0, 6.0, 6.0);
        painter.rounded_rect(dot, 3.0, theme.accent)?;
        let count_max = (inner_w - 16.0).max(0.0);
        if count_max > 24.0 {
            let label = ellipsize(painter, &count_text, footer_size, 500, count_max);
            painter.text(
                &label,
                Rect::new(margin + 16.0, footer_y, count_max, footer_h),
                TextStyle::new(footer_size, 500, theme.muted, Align::Left),
            )?;
        }

        // Aviso temporal encima del pie, sin competir con el contador.
        if notice_active && let Some(notice) = self.notice.as_ref().filter(|n| n.is_active(now)) {
            let notice_rect = Rect::new(margin, card_bottom + 4.0, inner_w, NOTICE_H);
            painter.rounded_rect(notice_rect, 8.0, theme.glass_strong)?;
            painter.round_rect_stroke(notice_rect, 8.0, 1.0, theme.border)?;
            let (glyph, color) = if notice.is_error() {
                (ERROR_GLYPH, theme.danger)
            } else {
                (CHECK_GLYPH, theme.success())
            };
            painter.icon(
                glyph,
                Rect::new(notice_rect.x + 8.0, notice_rect.y, 14.0, notice_rect.h),
                12.0,
                color,
                Align::Center,
            )?;
            let close_hover = self.hover == Some((NOTICE_CLOSE, 0));
            let close_rect = Rect::new(
                notice_rect.x + notice_rect.w - 6.0 - 20.0,
                notice_rect.y + (notice_rect.h - 20.0) / 2.0,
                20.0,
                20.0,
            );
            if close_hover {
                painter.rounded_rect(close_rect, 10.0, theme.glass_hover)?;
            }
            painter.icon(
                CLEAR_GLYPH,
                close_rect,
                8.5,
                if close_hover { theme.text } else { theme.muted },
                Align::Center,
            )?;
            self.hits.add_painted(painter, NOTICE_CLOSE, close_rect, 0);
            let text_x = notice_rect.x + 8.0 + 14.0 + 6.0;
            let text_w = (close_rect.x - 6.0 - text_x).max(0.0);
            let notice_size = 11.5_f32;
            let text = ellipsize(painter, &notice.text(), notice_size, 600, text_w);
            if !text.is_empty() {
                painter.text(
                    &text,
                    Rect::new(text_x, notice_rect.y, text_w, notice_rect.h),
                    TextStyle::new(notice_size, 600, color, Align::Left),
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

//! Panel del Administrador de tareas: una sola lista de procesos ordenada por CPU, con
//! búsqueda, iconos de proceso y terminación en dos clics.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dux_core::format::human_bytes;
use dux_ui::input::{Key, TextField};
use dux_ui::list::{self, ListState};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::sampler::{
    ProcessInfo, ProcessSampler, ProcessSort, process_image_path, sort_processes,
};

/// Intervalo mínimo entre muestras automáticas.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(1000);
/// Máximo de procesos que se listan; la lista tiene scroll para el resto.
pub const MAX_ROWS: usize = 80;

/// Ids de región del panel.
pub const SEARCH: &str = "taskmanager.search";
pub const REFRESH: &str = "taskmanager.refresh";
pub const ROW: &str = "taskmanager.row";
pub const KILL: &str = "taskmanager.kill";

/// Lado del icono de proceso en DIP.
const ICON_DIP: f32 = 16.0;
/// Lado del PNG que se pide a Windows (nítido también con escalado DPI).
const ICON_PIXELS: u32 = 32;
/// Entradas máximas de la caché de iconos antes de vaciarla.
const ICON_CACHE_LIMIT: usize = 400;

/// Acciones que el panel delega en la aplicación.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

const ROW_H: f32 = 36.0;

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

/// Ruta del ejecutable recordada para un PID; el nombre detecta reutilizaciones del PID.
struct CachedPath {
    name: String,
    path: Option<PathBuf>,
}

/// Columnas de la cabecera y de las filas; las cifras van alineadas a la derecha.
#[derive(Clone, Copy)]
struct Columns {
    icon_x: f32,
    name_x: f32,
    name_w: f32,
    pid_x: f32,
    pid_w: f32,
    cpu_x: f32,
    cpu_w: f32,
    mem_x: f32,
    mem_w: f32,
    disk_x: f32,
    disk_w: f32,
    kill_x: f32,
    kill_w: f32,
}

impl Columns {
    /// Calcula las columnas dentro de la tarjeta; `compact` reduce anchos y el botón Terminar.
    fn new(card: Rect, compact: bool) -> Self {
        let kill_w = if compact { 74.0 } else { 88.0 };
        let kill_x = card.x + card.w - 16.0 - kill_w;
        let disk_w = if compact { 68.0 } else { 76.0 };
        let disk_x = kill_x - 10.0 - disk_w;
        let mem_w = if compact { 64.0 } else { 80.0 };
        let mem_x = disk_x - 8.0 - mem_w;
        let cpu_w = if compact { 48.0 } else { 64.0 };
        let cpu_x = mem_x - 8.0 - cpu_w;
        let pid_w = if compact { 44.0 } else { 56.0 };
        let pid_x = cpu_x - 8.0 - pid_w;
        // La lista empieza en `card.x + 6`: el icono deja 10 DIP de margen y el nombre 8.
        let icon_x = card.x + 16.0;
        let name_x = icon_x + ICON_DIP + 8.0;
        let name_w = (pid_x - 10.0 - name_x).max(20.0);
        Self {
            icon_x,
            name_x,
            name_w,
            pid_x,
            pid_w,
            cpu_x,
            cpu_w,
            mem_x,
            mem_w,
            disk_x,
            disk_w,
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

/// Inicial en mayúscula del nombre para la ficha de respaldo del icono.
fn initial_of(name: &str) -> String {
    name.chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

/// Ruta del ejecutable del proceso, resuelta solo la primera vez que aparece el PID y
/// guardada en `cache`; un fallo también se recuerda para no repetir la consulta. Si el PID
/// reaparece con otro nombre se vuelve a resolver.
fn cached_image_path(
    cache: &mut HashMap<u32, CachedPath>,
    pid: u32,
    name: &str,
) -> Option<PathBuf> {
    if let Some(cached) = cache.get(&pid)
        && cached.name == name
    {
        return cached.path.clone();
    }
    let path = process_image_path(pid).map(PathBuf::from);
    cache.insert(
        pid,
        CachedPath {
            name: name.to_string(),
            path: path.clone(),
        },
    );
    path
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

/// Indica si un proceso coincide con la búsqueda: nombre (sin distinguir mayúsculas) o PID.
pub fn search_matches(process: &ProcessInfo, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    process.name.to_lowercase().contains(&query) || process.pid.to_string().contains(&query)
}

/// Filtra por `query` y ordena siempre por CPU descendente (empates: memoria y nombre).
pub fn filter_processes(processes: &[ProcessInfo], query: &str) -> Vec<ProcessInfo> {
    let mut filtered: Vec<ProcessInfo> = processes
        .iter()
        .filter(|process| search_matches(process, query))
        .cloned()
        .collect();
    sort_processes(&mut filtered, ProcessSort::Cpu);
    filtered
}

/// Porcentaje de CPU con un decimal y acotado a `0..=100`.
pub fn format_cpu(percent: f32) -> String {
    let value = if percent.is_finite() {
        percent.clamp(0.0, 100.0)
    } else {
        0.0
    };
    format!("{value:.1} %")
}

/// Memoria de trabajo legible (`human_bytes`).
pub fn format_memory(bytes: u64) -> String {
    human_bytes(bytes)
}

/// Uso de disco legible en bytes por segundo: `"512 KB/s"`, `"12.3 MB/s"`, `"1.0 GB/s"`.
/// Sin dato o en cero devuelve `"0 MB/s"`; menos de 1 KB/s se muestra como `"<1 KB/s"`.
pub fn format_disk(bytes_per_sec: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * KB;
    const GB: f64 = 1024.0 * MB;
    if bytes_per_sec == 0 {
        return "0 MB/s".to_string();
    }
    let rate = bytes_per_sec as f64;
    if rate >= 1000.0 * MB {
        format!("{:.1} GB/s", rate / GB)
    } else if rate >= MB {
        format!("{:.1} MB/s", rate / MB)
    } else {
        let kb = (rate / KB).round();
        if kb >= 1024.0 {
            format!("{:.1} MB/s", rate / MB)
        } else if kb >= 1.0 {
            format!("{kb:.0} KB/s")
        } else {
            "<1 KB/s".to_string()
        }
    }
}

/// Panel del Administrador de tareas. La primera muestra se toma en `new` (dos seguidas para
/// que el porcentaje de CPU sea real) y después se refresca desde `tick` cada segundo.
///
/// Hay una sola vista con todos los procesos ordenados por CPU descendente. Las rutas de los
/// ejecutables se resuelven una vez por PID al dibujar (solo para las filas visibles) y los
/// iconos se cachean como PNG por ruta, de modo que cada tick no vuelve a abrir procesos ni
/// a pedir iconos ya conocidos.
pub struct TaskManagerPanel {
    sampler: ProcessSampler,
    processes: Vec<ProcessInfo>,
    last_sample: Instant,
    search: TextField,
    selected: Option<u32>,
    confirm_kill: Option<u32>,
    error: Option<String>,
    list: ListState,
    list_view_h: f32,
    /// Alto de fila de la última vista dibujada (36 en ventana, 30 en embebido).
    row_h: f32,
    /// Región bajo el puntero para resaltar filas o el botón de actualizar.
    hover: Option<(&'static str, u64)>,
    hits: Hits,
    /// Ruta del ejecutable por PID (ver [`cached_image_path`]).
    paths: HashMap<u32, CachedPath>,
    /// Icono PNG por ruta de ejecutable, o `None` si no se pudo obtener.
    icons: HashMap<PathBuf, Option<Vec<u8>>>,
}

impl Default for TaskManagerPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskManagerPanel {
    /// Crea el panel con una muestra inicial de procesos (CPU ya calculada).
    pub fn new() -> Self {
        let mut sampler = ProcessSampler::new();
        // La primera muestra fija los tiempos base; la segunda ya calcula el porcentaje de CPU.
        let _ = sampler.sample();
        let processes = sampler.sample();
        Self {
            sampler,
            processes,
            last_sample: Instant::now(),
            search: TextField::new(true),
            selected: None,
            confirm_kill: None,
            error: None,
            list: ListState::new(),
            list_view_h: 0.0,
            row_h: ROW_H,
            hover: None,
            hits: Hits::default(),
            paths: HashMap::new(),
            icons: HashMap::new(),
        }
    }

    /// Toma una muestra nueva de procesos y limpia selección/confirmación si el PID desapareció.
    pub fn refresh(&mut self) {
        self.processes = self.sampler.sample();
        self.last_sample = Instant::now();
        // Solo se conservan las rutas de procesos que siguen existiendo con el mismo nombre.
        let processes = &self.processes;
        self.paths.retain(|pid, cached| {
            processes
                .iter()
                .any(|process| process.pid == *pid && process.name == cached.name)
        });
        if let Some(pid) = self.confirm_kill
            && !self.processes.iter().any(|process| process.pid == pid)
        {
            self.confirm_kill = None;
        }
        if let Some(pid) = self.selected
            && !self.processes.iter().any(|process| process.pid == pid)
        {
            self.selected = None;
        }
    }

    /// Procesos filtrados, ordenados por CPU descendente y acotados a [`MAX_ROWS`].
    pub fn visible_processes(&self) -> Vec<ProcessInfo> {
        let mut visible = filter_processes(&self.processes, self.search.edit.text());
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

    /// Guarda la región de fila o botón de actualizar bajo el puntero para resaltarla.
    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.hover = self
            .hits
            .hit(x, y)
            .filter(|hit| hit.id == ROW || hit.id == KILL || hit.id == REFRESH)
            .map(|hit| (hit.id, hit.extra));
    }

    /// Toma una muestra nueva si ha pasado [`REFRESH_INTERVAL`] desde la anterior.
    pub fn tick(&mut self) {
        if self.last_sample.elapsed() >= REFRESH_INTERVAL {
            self.refresh();
        }
    }

    fn on_search_changed(&mut self) {
        self.confirm_kill = None;
        self.error = None;
        self.list.scroll = 0.0;
    }

    fn hit_id_click(&mut self, id: &str, extra: u64) {
        match id {
            SEARCH => {}
            REFRESH => {
                self.confirm_kill = None;
                self.error = None;
                self.refresh();
            }
            ROW => {
                self.selected = Some(extra as u32);
                self.confirm_kill = None;
            }
            KILL => {
                let pid = extra as u32;
                self.selected = Some(pid);
                if self.confirm_kill == Some(pid) {
                    self.confirm_kill = None;
                    match self.sampler.terminate(pid) {
                        Ok(()) => {
                            self.error = None;
                            self.refresh();
                        }
                        Err(message) => self.error = Some(message),
                    }
                } else {
                    self.confirm_kill = Some(pid);
                    self.error = None;
                }
            }
            _ => {}
        }
    }

    /// Aplica un clic en coordenadas del panel usando las regiones de la última vista dibujada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        match self.hits.hit(x, y) {
            Some(hit) => self.hit_id_click(hit.id, hit.extra),
            None => self.confirm_kill = None,
        }
        None
    }

    /// Teclado con el foco en el buscador. Devuelve si la tecla fue consumida por el panel.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if ctrl && !shift {
            match vk {
                0x41 => {
                    self.confirm_kill = None;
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
            match vk {
                0x26 => return self.wheel(120),
                0x28 => return self.wheel(-120),
                0x1B => {
                    let changed = self.confirm_kill.is_some() || self.error.is_some();
                    self.confirm_kill = None;
                    self.error = None;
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

    /// Desplaza la lista de procesos (convención Win32: `delta` positivo sube).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.list_view_h <= 0.0 {
            return false;
        }
        let count = self.visible_processes().len();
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

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera grande, con barra
    /// superior compacta (búsqueda y Actualizar), filas de 30 DIP con icono de 16 DIP y pie de
    /// contador. Registra las mismas regiones que `draw`.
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
                "\u{E7C4}",
                &tr("taskmanager.title", "Administrador de tareas"),
                &tr("taskmanager.subtitle", "Procesos en ejecución"),
                width,
            )?;
        }

        let margin = if embedded { 14.0 } else { 24.0 };
        let inner_w = (width - margin * 2.0).max(0.0);
        let min_w = if embedded { 200.0 } else { 240.0 };
        let min_h = if embedded { 150.0 } else { 280.0 };
        if inner_w < min_w || height < min_h {
            return Ok(());
        }

        let bar_y = if embedded { 4.0 } else { 84.0 };
        let bar_h = if embedded { 32.0 } else { 36.0 };
        let row_h = if embedded { 30.0 } else { ROW_H };
        self.row_h = row_h;

        // Barra superior: buscador a la izquierda; en embebido, Actualizar a la derecha.
        let gap = if embedded { 8.0 } else { 12.0 };
        let refresh_w = if embedded {
            86.0_f32.min(inner_w * 0.22)
        } else {
            0.0
        };
        let reserved = if embedded { refresh_w + gap } else { 0.0 };
        let search_w = (inner_w - reserved).max(80.0);
        let search_rect = Rect::new(margin, bar_y, search_w, bar_h);
        let placeholder = tr("taskmanager.search_hint", "Buscar por nombre o PID");
        self.search.draw(
            painter,
            theme,
            SEARCH,
            search_rect,
            true,
            Some(&placeholder),
        )?;
        self.hits.add(SEARCH, search_rect, 0);

        if embedded {
            let refresh_rect = Rect::new(margin + inner_w - refresh_w, bar_y, refresh_w, bar_h);
            let (fill, color) = if self.hover == Some((REFRESH, 0)) {
                (theme.glass_hover, theme.text)
            } else {
                (theme.glass_strong, theme.text)
            };
            painter.rounded_rect(refresh_rect, bar_h / 2.0, fill)?;
            painter.round_rect_stroke(refresh_rect, bar_h / 2.0, 1.0, theme.border)?;
            painter.text(
                &tr("taskmanager.refresh", "Actualizar"),
                refresh_rect,
                TextStyle::new(12.0, 600, color, Align::Center),
            )?;
            self.hits.add_painted(painter, REFRESH, refresh_rect, 0);
        }

        // Aviso de error: reservado en ventana; en embebido solo ocupa alto si existe.
        let card_top = if embedded {
            if let Some(error) = &self.error {
                let y = bar_y + bar_h + 4.0;
                let text = ellipsize(painter, error, 11.5, 500, (inner_w - 8.0).max(0.0));
                painter.text(
                    &text,
                    Rect::new(margin + 4.0, y, (inner_w - 8.0).max(0.0), 16.0),
                    TextStyle::new(11.5, 500, theme.danger, Align::Left),
                )?;
                y + 16.0 + 4.0
            } else {
                bar_y + bar_h + 6.0
            }
        } else {
            let y = bar_y + bar_h + 6.0;
            if let Some(error) = &self.error {
                let text = ellipsize(painter, error, 12.5, 500, (inner_w - 8.0).max(0.0));
                painter.text(
                    &text,
                    Rect::new(margin + 4.0, y, (inner_w - 8.0).max(0.0), 20.0),
                    TextStyle::new(12.5, 500, theme.danger, Align::Left),
                )?;
            }
            y + 20.0 + 8.0
        };

        // Tarjeta con cabecera de columnas fijas (sin orden clicable) y lista virtualizada.
        let filtered = self.visible_processes();
        let shown = filtered.len();
        let total = self.processes.len();
        let footer_h = if embedded { 32.0 } else { 46.0 };
        let card_h = height - card_top - footer_h;
        if card_h > 44.0 {
            let card = Rect::new(margin, card_top, inner_w, card_h);
            if embedded {
                widgets::glass_card(painter, theme, card, 14.0, None)?;
            } else {
                painter.rounded_rect(card, 16.0, theme.card)?;
            }

            let cols = Columns::new(card, embedded);
            let header_y = card.y + if embedded { 2.0 } else { 4.0 };
            let header_h = if embedded { 22.0 } else { 28.0 };
            let header_size = if embedded { 10.5 } else { 11.5 };
            let header_style = TextStyle::new(header_size, 600, theme.muted, Align::Right);
            painter.text(
                &tr("taskmanager.col.name", "Proceso"),
                Rect::new(
                    cols.icon_x,
                    header_y,
                    (cols.pid_x - 4.0 - cols.icon_x).max(20.0),
                    header_h,
                ),
                TextStyle::new(header_size, 600, theme.muted, Align::Left),
            )?;
            painter.text(
                &tr("taskmanager.col.pid", "PID"),
                Rect::new(cols.pid_x, header_y, cols.pid_w, header_h),
                header_style,
            )?;
            painter.text(
                &tr("taskmanager.col.cpu", "CPU %"),
                Rect::new(cols.cpu_x, header_y, cols.cpu_w, header_h),
                header_style,
            )?;
            painter.text(
                &tr("taskmanager.col.memory", "Memoria"),
                Rect::new(cols.mem_x, header_y, cols.mem_w, header_h),
                header_style,
            )?;
            painter.text(
                &tr("taskmanager.col.disk", "Disco"),
                Rect::new(cols.disk_x, header_y, cols.disk_w, header_h),
                header_style,
            )?;
            let rule_y = if embedded {
                card.y + 23.0
            } else {
                card.y + 34.0
            };
            painter.hline(card.x + 12.0, rule_y, card.w - 24.0, 1.0, theme.line)?;

            let list_top = if embedded {
                rule_y + 2.0
            } else {
                card.y + 35.0
            };
            let list_rect = Rect::new(
                card.x + 6.0,
                list_top,
                card.w - 12.0,
                (card.y + card.h - 4.0 - list_top).max(0.0),
            );
            self.list_view_h = list_rect.h;
            if filtered.is_empty() {
                painter.text(
                    &tr("taskmanager.empty", "Sin procesos que coincidan"),
                    list_rect,
                    TextStyle::new(
                        if embedded { 12.5 } else { 13.0 },
                        400,
                        theme.muted,
                        Align::Center,
                    ),
                )?;
            } else {
                let selected_pid = self.selected;
                let confirm = self.confirm_kill;
                let hover = self.hover;
                let kill_label = tr("taskmanager.kill", "Terminar");
                let confirm_label = tr("taskmanager.confirm_kill", "¿Terminar?");
                let name_size = if embedded { 12.5 } else { 13.0 };
                let value_size = if embedded { 12.0 } else { 12.5 };
                let kill_h = if embedded { 24.0 } else { 26.0 };
                let kill_size = if embedded { 11.0 } else { 11.5 };
                let hits = &mut self.hits;
                let paths = &mut self.paths;
                let icons = &mut self.icons;
                list::draw_list(
                    painter,
                    theme,
                    &mut self.list,
                    ROW,
                    list_rect,
                    filtered.len(),
                    row_h,
                    |painter, row, index, _selected| {
                        let process = &filtered[index];
                        let clipped_top = row.y.max(list_rect.y);
                        let clipped_bottom = (row.y + row_h).min(list_rect.y + list_rect.h);
                        if clipped_bottom > clipped_top {
                            hits.add(
                                ROW,
                                Rect::new(row.x, clipped_top, row.w, clipped_bottom - clipped_top),
                                u64::from(process.pid),
                            );
                        }
                        let hovered_row = hover == Some((ROW, u64::from(process.pid)));
                        if confirm == Some(process.pid) {
                            painter.rounded_rect(
                                Rect::new(row.x + 4.0, row.y + 2.0, row.w - 8.0, row_h - 4.0),
                                8.0,
                                theme.danger.with_alpha(30),
                            )?;
                        } else if selected_pid == Some(process.pid) {
                            painter.rounded_rect(
                                Rect::new(row.x + 4.0, row.y + 2.0, row.w - 8.0, row_h - 4.0),
                                8.0,
                                theme.accent_soft,
                            )?;
                        } else if hovered_row {
                            painter.rounded_rect(
                                Rect::new(row.x + 4.0, row.y + 2.0, row.w - 8.0, row_h - 4.0),
                                8.0,
                                theme.glass_strong,
                            )?;
                        }

                        // Icono de 16 DIP: PNG del ejecutable o ficha con la inicial.
                        let icon_rect = Rect::new(
                            cols.icon_x,
                            row.y + (row_h - ICON_DIP) / 2.0,
                            ICON_DIP,
                            ICON_DIP,
                        );
                        let icon = cached_image_path(paths, process.pid, &process.name)
                            .as_deref()
                            .and_then(|path| cached_icon(icons, path));
                        let icon_painted =
                            icon.is_some_and(|bytes| painter.image(icon_rect, 3.5, bytes).is_ok());
                        if !icon_painted {
                            painter.rounded_rect(icon_rect, 4.0, theme.accent_soft)?;
                            painter.text(
                                &initial_of(&process.name),
                                icon_rect,
                                TextStyle::new(9.5, 700, theme.accent, Align::Center),
                            )?;
                        }

                        let name = ellipsize(painter, &process.name, name_size, 500, cols.name_w);
                        painter.text(
                            &name,
                            Rect::new(cols.name_x, row.y, cols.name_w, row_h),
                            TextStyle::new(name_size, 500, theme.text, Align::Left),
                        )?;
                        painter.text(
                            &process.pid.to_string(),
                            Rect::new(cols.pid_x, row.y, cols.pid_w, row_h),
                            TextStyle::new(value_size, 400, theme.muted, Align::Right),
                        )?;
                        painter.text(
                            &format_cpu(process.cpu_percent),
                            Rect::new(cols.cpu_x, row.y, cols.cpu_w, row_h),
                            TextStyle::new(value_size, 600, theme.text, Align::Right),
                        )?;
                        painter.text(
                            &format_memory(process.memory_bytes),
                            Rect::new(cols.mem_x, row.y, cols.mem_w, row_h),
                            TextStyle::new(value_size, 500, theme.text, Align::Right),
                        )?;
                        painter.text(
                            &format_disk(process.disk_bytes_per_sec),
                            Rect::new(cols.disk_x, row.y, cols.disk_w, row_h),
                            TextStyle::new(value_size, 500, theme.text, Align::Right),
                        )?;

                        let confirming = confirm == Some(process.pid);
                        let button = Rect::new(
                            cols.kill_x,
                            row.y + (row_h - kill_h) / 2.0,
                            cols.kill_w,
                            kill_h,
                        );
                        let hovered_kill = hover == Some((KILL, u64::from(process.pid)));
                        let (fill, color) = if confirming {
                            (theme.danger, theme.on_accent)
                        } else if hovered_kill {
                            (theme.glass_hover, theme.text)
                        } else if embedded {
                            (theme.glass_strong, theme.text)
                        } else {
                            (theme.track, theme.text)
                        };
                        painter.rounded_rect(button, kill_h / 2.0, fill)?;
                        if !confirming && embedded {
                            painter.round_rect_stroke(button, kill_h / 2.0, 1.0, theme.border)?;
                        }
                        painter.text(
                            if confirming {
                                &confirm_label
                            } else {
                                &kill_label
                            },
                            button,
                            TextStyle::new(kill_size, 600, color, Align::Center),
                        )?;
                        hits.add_painted(painter, KILL, button, u64::from(process.pid));
                        Ok(())
                    },
                )?;
            }
        }

        // Pie: contador de procesos y, en ventana, botón de actualizar.
        let footer_y = height - footer_h;
        let footer_text = format!(
            "{}: {} / {}",
            tr("taskmanager.processes", "Procesos"),
            shown,
            total
        );
        let dot_y = if embedded { 13.0 } else { 20.0 };
        let dot = Rect::new(margin + 2.0, footer_y + dot_y, 6.0, 6.0);
        painter.rounded_rect(dot, 3.0, theme.accent)?;
        if embedded {
            let text_w = (inner_w - 16.0).max(0.0);
            let label = ellipsize(painter, &footer_text, 11.5, 500, text_w);
            painter.text(
                &label,
                Rect::new(margin + 16.0, footer_y + 2.0, text_w, 28.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
        } else {
            let footer_refresh_w = 118.0_f32.min(inner_w);
            let refresh_rect = Rect::new(
                margin + inner_w - footer_refresh_w,
                footer_y + 8.0,
                footer_refresh_w,
                30.0,
            );
            let text_w = (refresh_rect.x - 14.0 - (margin + 16.0)).max(0.0);
            let footer_label = ellipsize(painter, &footer_text, 12.0, 500, text_w);
            painter.text(
                &footer_label,
                Rect::new(margin + 16.0, footer_y + 8.0, text_w, 30.0),
                TextStyle::new(12.0, 500, theme.muted, Align::Left),
            )?;
            painter.rounded_rect(refresh_rect, 15.0, theme.accent)?;
            painter.text(
                &tr("taskmanager.refresh", "Actualizar"),
                refresh_rect,
                TextStyle::new(12.5, 600, theme.on_accent, Align::Center),
            )?;
            self.hits.add_painted(painter, REFRESH, refresh_rect, 0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(pid: u32, name: &str, memory_bytes: u64, cpu_percent: f32) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: 0,
            name: name.to_string(),
            memory_bytes,
            cpu_percent,
            disk_bytes_per_sec: 0,
        }
    }

    fn with_disk(mut process: ProcessInfo, disk_bytes_per_sec: u64) -> ProcessInfo {
        process.disk_bytes_per_sec = disk_bytes_per_sec;
        process
    }

    fn sample_processes() -> Vec<ProcessInfo> {
        vec![
            fake(4, "System", 1_000, 0.0),
            fake(120, "chrome.exe", 500_000_000, 12.5),
            with_disk(fake(340, "Code.exe", 900_000_000, 4.0), 2_621_440),
            fake(1200, "explorer.exe", 120_000_000, 1.25),
            with_disk(fake(1205, "Spotify.exe", 250_000_000, 0.05), 52_428_800),
        ]
    }

    #[test]
    fn busqueda_por_nombre_y_pid() {
        let processes = sample_processes();
        let pids = |query: &str| -> Vec<u32> {
            filter_processes(&processes, query)
                .iter()
                .map(|process| process.pid)
                .collect()
        };
        assert_eq!(
            pids(""),
            vec![120, 340, 1200, 1205, 4],
            "orden fijo por CPU"
        );
        assert_eq!(pids("CHROME"), vec![120]);
        // El PID también sirve como búsqueda parcial y el orden se conserva.
        assert_eq!(pids("120"), vec![120, 1200, 1205]);
        assert!(pids("no-existe").is_empty());
    }

    #[test]
    fn orden_fijo_por_cpu_descendente_y_empates() {
        let processes = vec![
            fake(1, "zeta.exe", 100, 5.0),
            fake(2, "alfa.exe", 100, 5.0),
            fake(3, "beta.exe", 300, 5.0),
            fake(4, "gamma.exe", 900, 50.0),
        ];
        let pids: Vec<u32> = filter_processes(&processes, "")
            .iter()
            .map(|process| process.pid)
            .collect();
        // CPU descendente; a igual CPU, más memoria y después nombre.
        assert_eq!(pids, vec![4, 3, 2, 1]);

        // El filtro no cambia el orden fijo (beta.exe antes que zeta.exe por memoria).
        let filtered: Vec<u32> = filter_processes(&processes, "eta")
            .iter()
            .map(|process| process.pid)
            .collect();
        assert_eq!(filtered, vec![3, 1]);
    }

    #[test]
    fn formateo_de_cpu_y_memoria() {
        assert_eq!(format_cpu(12.34), "12.3 %");
        assert_eq!(format_cpu(0.0), "0.0 %");
        assert_eq!(format_cpu(100.0), "100.0 %");
        assert_eq!(format_cpu(180.0), "100.0 %");
        assert_eq!(format_cpu(-3.0), "0.0 %");
        assert_eq!(format_cpu(f32::NAN), "0.0 %");
        assert_eq!(format_memory(0), "0 B");
        assert_eq!(format_memory(1_572_864), "1.5 MB");
        assert_eq!(format_memory(1024 * 1024 * 1024), "1 GB");
    }

    #[test]
    fn formateo_de_disco() {
        const KB: u64 = 1024;
        const MB: u64 = 1024 * KB;
        const GB: u64 = 1024 * MB;
        assert_eq!(format_disk(0), "0 MB/s");
        assert_eq!(format_disk(300), "<1 KB/s");
        assert_eq!(format_disk(KB), "1 KB/s");
        assert_eq!(format_disk(KB + KB / 2), "2 KB/s");
        assert_eq!(format_disk(512 * KB), "512 KB/s");
        // Justo por debajo de 1 MB redondea a MB/s para no mostrar "1024 KB/s".
        assert_eq!(format_disk(MB - 1), "1.0 MB/s");
        assert_eq!(format_disk(1_572_864), "1.5 MB/s");
        assert_eq!(format_disk(12_897_485), "12.3 MB/s");
        assert_eq!(format_disk(999 * MB), "999.0 MB/s");
        assert_eq!(format_disk(1000 * MB), "1.0 GB/s");
        assert_eq!(format_disk(2 * GB), "2.0 GB/s");
    }

    #[test]
    fn panel_filtra_con_el_buscador_y_teclado() {
        let mut panel = TaskManagerPanel::new();
        assert!(panel.wants_ticks());
        assert!(panel.processes.iter().any(|p| p.pid == std::process::id()));

        // La vista única está ordenada por CPU descendente y acotada a MAX_ROWS.
        let visible = panel.visible_processes();
        assert!(!visible.is_empty());
        assert!(visible.len() <= MAX_ROWS);
        assert!(
            visible
                .windows(2)
                .all(|pair| pair[0].cpu_percent >= pair[1].cpu_percent)
        );

        assert!(panel.char_input('c'));
        assert!(panel.char_input('h'));
        // Selección y copia del texto del buscador.
        assert!(panel.key(0x41, true, false));
        assert_eq!(panel.copy().as_deref(), Some("ch"));
        assert!(!panel.paste(""));
        assert!(panel.paste("chrome"));
        // Retroceso y Escape limpian el estado sin fallar.
        assert!(panel.key(0x08, false, false));
        assert!(!panel.key(0x1B, false, false));
        panel.tick();
    }

    #[test]
    fn visible_processes_acota_al_maximo_y_mantiene_orden() {
        let mut panel = TaskManagerPanel::new();
        let total = MAX_ROWS + 20;
        panel.processes = (0..total)
            .map(|index| fake(index as u32 + 1, "x.exe", 0, index as f32))
            .collect();
        let visible = panel.visible_processes();
        assert_eq!(visible.len(), MAX_ROWS);
        assert_eq!(visible[0].pid, total as u32, "mayor CPU primero");
        assert!(
            visible
                .windows(2)
                .all(|pair| pair[0].cpu_percent >= pair[1].cpu_percent)
        );
    }

    #[test]
    fn clic_sin_dibujo_no_entra_en_panico() {
        let mut panel = TaskManagerPanel::new();
        assert_eq!(panel.click(10.0, 10.0), None);
        assert!(!panel.wheel(-120));
        assert!(!panel.key(0x0D, false, false));
        assert!(!panel.char_input('\n'));
    }

    #[test]
    fn embebido_busca_hover_y_confirmacion() {
        let mut panel = TaskManagerPanel::new();
        assert!(panel.is_typing());
        assert_eq!(panel.row_h, ROW_H);

        // Hover: sin regiones no resalta nada; con regiones guarda fila/botón.
        panel.mouse_move(10.0, 10.0);
        assert_eq!(panel.hover, None);
        panel.hits.add(ROW, Rect::new(10.0, 10.0, 100.0, 30.0), 42);
        panel.mouse_move(20.0, 20.0);
        assert_eq!(panel.hover, Some((ROW, 42)));
        panel.mouse_move(500.0, 500.0);
        assert_eq!(panel.hover, None);

        // Clic en Terminar: primer clic pide confirmación; clic fuera la cancela.
        panel.hits.add(KILL, Rect::new(10.0, 10.0, 80.0, 24.0), 42);
        assert_eq!(panel.click(20.0, 20.0), None);
        assert_eq!(panel.confirm_kill, Some(42));
        assert_eq!(panel.selected, Some(42));
        assert_eq!(panel.click(-5.0, -5.0), None);
        assert_eq!(panel.confirm_kill, None);
        // El clic en la fila selecciona el PID y limpia la confirmación pendiente.
        panel.confirm_kill = Some(7);
        panel.hits.add(ROW, Rect::new(10.0, 10.0, 100.0, 30.0), 42);
        panel.click(20.0, 20.0);
        assert_eq!(panel.selected, Some(42));
        assert_eq!(panel.confirm_kill, None);

        // Búsqueda en embebido se comporta igual que en ventana.
        assert!(panel.char_input('x'));
        assert_eq!(panel.search.edit.text(), "x");
        assert!(panel.key(0x08, false, false));
        assert_eq!(panel.search.edit.text(), "");
    }

    #[test]
    fn cache_de_rutas_resuelve_una_vez_por_pid() {
        let mut cache = HashMap::new();
        let own = std::process::id();
        let path = cached_image_path(&mut cache, own, "dux.exe").expect("ruta del proceso actual");
        assert!(path.to_string_lossy().to_lowercase().ends_with(".exe"));
        assert_eq!(cache.len(), 1);
        // La segunda consulta con el mismo nombre sale de la caché.
        assert_eq!(cached_image_path(&mut cache, own, "dux.exe"), Some(path));
        // Otro nombre para el mismo PID invalida la entrada y se vuelve a resolver.
        cached_image_path(&mut cache, own, "otro.exe");
        assert_eq!(
            cache.get(&own).map(|cached| cached.name.as_str()),
            Some("otro.exe")
        );
    }

    #[test]
    fn cache_de_iconos_se_vacia_al_superar_el_limite() {
        let mut cache: HashMap<PathBuf, Option<Vec<u8>>> = HashMap::new();
        for index in 0..ICON_CACHE_LIMIT {
            cache.insert(PathBuf::from(format!("proceso-{index}.exe")), None);
        }
        // Una ruta nueva con la caché llena la vacía y guarda solo la nueva entrada.
        assert_eq!(cached_icon(&mut cache, Path::new("nuevo.exe")), None);
        assert_eq!(cache.len(), 1);
        assert!(cache.contains_key(Path::new("nuevo.exe")));
    }

    #[test]
    fn dibujo_embebido_registra_regiones_e_iconos() {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use dux_ui::paint_target;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Ok(target) = BitmapTarget::new(628, 294) else {
            return;
        };
        let Ok(dwrite) = dwrite_factory() else {
            return;
        };
        let mut panel = TaskManagerPanel::new();
        let theme = Theme::dark();
        let size = (628.0, 294.0);
        let hits = target
            .draw(|rt| {
                paint_target(rt, &dwrite, 1.0, |painter| {
                    panel.draw_embedded(painter, &theme, size)
                })
            })
            .expect("dibujo embebido");
        let regions = hits.regions();
        assert!(regions.iter().any(|region| region.id == SEARCH));
        assert!(regions.iter().any(|region| region.id == REFRESH));
        assert!(regions.iter().any(|region| region.id == ROW));
        assert!(
            regions
                .iter()
                .all(|region| !region.id.starts_with("taskmanager.sort")),
            "sin cabeceras de orden"
        );

        // Regiones propias del panel: ROW y KILL llevan el PID como dato.
        let listed: Vec<u64> = panel
            .visible_processes()
            .iter()
            .map(|process| u64::from(process.pid))
            .collect();
        let rows: Vec<Region> = panel
            .hits
            .regions
            .iter()
            .filter(|region| region.id == ROW)
            .copied()
            .collect();
        assert!(!rows.is_empty(), "debe haber filas visibles");
        for row in &rows {
            assert!(listed.contains(&row.extra), "fila de un proceso listado");
        }
        let kills: Vec<&Region> = panel
            .hits
            .regions
            .iter()
            .filter(|region| region.id == KILL)
            .collect();
        assert_eq!(
            kills.len(),
            rows.len(),
            "un botón Terminar por fila visible"
        );
        for kill in &kills {
            assert!(
                rows.iter().any(|row| row.extra == kill.extra),
                "cada botón Terminar pertenece a una fila visible"
            );
        }
        // Solo se consultan rutas de las filas dibujadas y sus iconos son PNG válidos.
        assert!(panel.paths.len() <= rows.len());
        for bytes in panel.icons.values().flatten() {
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
        assert!(panel.icons.len() <= ICON_CACHE_LIMIT);
    }

    #[test]
    fn columnas_no_se_solapan_y_caben_los_textos() {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use dux_ui::paint_target;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // Area embebida 628x294: margen 14 y tarjeta de 600 de ancho.
        let embedded = Columns::new(Rect::new(14.0, 66.0, 600.0, 180.0), true);
        let windowed = Columns::new(Rect::new(24.0, 120.0, 772.0, 400.0), false);
        for (cols, card_right, compact) in [(embedded, 614.0_f32, true), (windowed, 796.0, false)] {
            assert!(cols.icon_x + ICON_DIP <= cols.name_x);
            assert!(cols.name_x + cols.name_w <= cols.pid_x);
            assert!(cols.pid_x + cols.pid_w <= cols.cpu_x);
            assert!(cols.cpu_x + cols.cpu_w <= cols.mem_x);
            assert!(cols.mem_x + cols.mem_w <= cols.disk_x);
            assert!(cols.disk_x + cols.disk_w <= cols.kill_x);
            assert!(cols.kill_x + cols.kill_w <= card_right);
            if compact {
                assert!(cols.name_w >= 200.0, "nombre util: {}", cols.name_w);
            }
        }

        let Ok(target) = BitmapTarget::new(628, 294) else {
            return;
        };
        let Ok(dwrite) = dwrite_factory() else {
            return;
        };
        target
            .draw(|rt| {
                paint_target(rt, &dwrite, 1.0, |painter| {
                    let header_size = 10.5;
                    let value_size = 12.0;
                    let checks: [(&str, f32, u16, f32); 10] = [
                        ("Memoria", header_size, 600, embedded.mem_w),
                        ("Disco", header_size, 600, embedded.disk_w),
                        ("CPU %", header_size, 600, embedded.cpu_w),
                        ("PID", header_size, 600, embedded.pid_w),
                        ("100.0 %", value_size, 600, embedded.cpu_w),
                        ("999 MB", value_size, 400, embedded.mem_w),
                        ("999.9 MB/s", value_size, 500, embedded.disk_w),
                        ("10.0 GB/s", value_size, 500, embedded.disk_w),
                        ("0 MB/s", value_size, 500, embedded.disk_w),
                        ("123456", value_size, 400, embedded.pid_w),
                    ];
                    for (text, size, weight, max_w) in checks {
                        let measured = painter.measure_text(text, size, weight);
                        assert!(
                            measured <= max_w,
                            "{text:?} mide {measured} y no cabe en {max_w}"
                        );
                    }
                    Ok(())
                })
            })
            .expect("medicion de columnas");
    }

    #[test]
    fn dibujo_embebido_pinta_disco_y_mantiene_regiones_en_el_area() {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use dux_ui::paint_target;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Ok(target) = BitmapTarget::new(628, 294) else {
            return;
        };
        let Ok(dwrite) = dwrite_factory() else {
            return;
        };
        let mut panel = TaskManagerPanel::new();
        panel.processes = vec![
            with_disk(fake(120, "chrome.exe", 500_000_000, 12.5), 12_897_485),
            fake(340, "Code.exe", 900_000_000, 4.0),
            with_disk(
                fake(1200, "explorer.exe", 120_000_000, 1.25),
                1024 * 1024 * 1024,
            ),
        ];
        let theme = Theme::dark();
        let hits = target
            .draw(|rt| {
                paint_target(rt, &dwrite, 1.0, |painter| {
                    panel.draw_embedded(painter, &theme, (628.0, 294.0))
                })
            })
            .expect("dibujo embebido con disco");
        let regions = hits.regions();
        assert_eq!(regions.iter().filter(|region| region.id == ROW).count(), 3);
        assert_eq!(regions.iter().filter(|region| region.id == KILL).count(), 3);
        for region in regions {
            assert!(region.rect.x >= 0.0 && region.rect.y >= 0.0);
            assert!(region.rect.x + region.rect.w <= 628.0 + 0.01);
            assert!(region.rect.y + region.rect.h <= 294.0 + 0.01);
        }
    }
}

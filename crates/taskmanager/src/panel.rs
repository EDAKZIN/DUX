//! Panel del Administrador de tareas: procesos en ejecución, búsqueda, orden y terminación.

use std::time::{Duration, Instant};

use dux_core::format::human_bytes;
use dux_ui::input::{Key, TextField};
use dux_ui::list::{self, ListState};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::sampler::{ProcessInfo, ProcessSampler, ProcessSort, sort_processes};

/// Intervalo mínimo entre muestras automáticas.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(1000);
/// Máximo de filas que se muestran en la lista (el resto se acota con la búsqueda).
pub const MAX_ROWS: usize = 50;

/// Ids de región del panel.
pub const SEARCH: &str = "taskmanager.search";
pub const REFRESH: &str = "taskmanager.refresh";
pub const SORT_CPU: &str = "taskmanager.sort.cpu";
pub const SORT_MEMORY: &str = "taskmanager.sort.memory";
pub const ROW: &str = "taskmanager.row";
pub const KILL: &str = "taskmanager.kill";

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

/// Indica si un proceso coincide con la búsqueda: nombre (sin distinguir mayúsculas) o PID.
pub fn search_matches(process: &ProcessInfo, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    process.name.to_lowercase().contains(&query) || process.pid.to_string().contains(&query)
}

/// Filtra por `query` y ordena por CPU o memoria (el orden por nombre se trata como CPU).
pub fn filter_and_sort(
    processes: &[ProcessInfo],
    query: &str,
    sort: ProcessSort,
) -> Vec<ProcessInfo> {
    let mut filtered: Vec<ProcessInfo> = processes
        .iter()
        .filter(|process| search_matches(process, query))
        .cloned()
        .collect();
    let sort = match sort {
        ProcessSort::Memory => ProcessSort::Memory,
        _ => ProcessSort::Cpu,
    };
    sort_processes(&mut filtered, sort);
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

/// Panel del Administrador de tareas. La primera muestra se toma en `new` (dos seguidas para
/// que el porcentaje de CPU sea real) y después se refresca desde `tick` cada segundo.
pub struct TaskManagerPanel {
    sampler: ProcessSampler,
    processes: Vec<ProcessInfo>,
    last_sample: Instant,
    search: TextField,
    sort: ProcessSort,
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
            sort: ProcessSort::Cpu,
            selected: None,
            confirm_kill: None,
            error: None,
            list: ListState::new(),
            list_view_h: 0.0,
            row_h: ROW_H,
            hover: None,
            hits: Hits::default(),
        }
    }

    /// Toma una muestra nueva de procesos y limpia selección/confirmación si el PID desapareció.
    pub fn refresh(&mut self) {
        self.processes = self.sampler.sample();
        self.last_sample = Instant::now();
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

    /// Criterio de orden actual (siempre `Cpu` o `Memory`).
    pub fn sort(&self) -> ProcessSort {
        self.sort
    }

    /// Cambia el orden entre CPU y memoria y limpia la confirmación pendiente.
    pub fn set_sort(&mut self, sort: ProcessSort) {
        let sort = match sort {
            ProcessSort::Memory => ProcessSort::Memory,
            _ => ProcessSort::Cpu,
        };
        if self.sort != sort {
            self.sort = sort;
            self.list.scroll = 0.0;
        }
        self.confirm_kill = None;
    }

    /// Procesos filtrados, ordenados y acotados a [`MAX_ROWS`].
    pub fn visible_processes(&self) -> Vec<ProcessInfo> {
        let mut visible = filter_and_sort(&self.processes, self.search.edit.text(), self.sort);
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
            SORT_CPU => self.set_sort(ProcessSort::Cpu),
            SORT_MEMORY => self.set_sort(ProcessSort::Memory),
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
    /// superior compacta (búsqueda, orden y Actualizar), filas de 30 DIP y pie de contador.
    /// Registra las mismas regiones que `draw`.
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

        // Barra superior: buscador a la izquierda, orden (y Actualizar en embebido) a la derecha.
        let gap = if embedded { 8.0 } else { 12.0 };
        let refresh_w = if embedded {
            86.0_f32.min(inner_w * 0.22)
        } else {
            118.0_f32.min(inner_w)
        };
        let seg_w = if embedded {
            132.0_f32.min(inner_w * 0.3)
        } else {
            196.0_f32.min(inner_w * 0.4)
        };
        let reserved = seg_w + gap + if embedded { refresh_w + gap } else { 0.0 };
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

        let seg_x = margin + search_w + gap;
        let seg_rect = Rect::new(seg_x, bar_y + 2.0, seg_w, bar_h - 4.0);
        let cpu_label = tr("taskmanager.sort.cpu", "CPU");
        let memory_label = tr("taskmanager.sort.memory", "Memoria");
        let labels = [cpu_label.as_str(), memory_label.as_str()];
        let selected_sort = usize::from(self.sort == ProcessSort::Memory);
        widgets::segmented(
            painter,
            theme,
            SORT_CPU,
            &[SORT_CPU, SORT_MEMORY],
            seg_rect,
            &labels,
            selected_sort,
        )?;
        let cell_w = seg_rect.w / 2.0;
        for (index, id) in [SORT_CPU, SORT_MEMORY].into_iter().enumerate() {
            self.hits.add(
                id,
                Rect::new(
                    seg_rect.x + cell_w * index as f32,
                    seg_rect.y,
                    cell_w,
                    seg_rect.h,
                ),
                0,
            );
        }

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

        // Tarjeta con cabecera de columnas y lista virtualizada.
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

            let kill_w = 88.0;
            let kill_x = card.x + card.w - 16.0 - kill_w;
            let mem_right = kill_x - 12.0;
            let cpu_right = mem_right - 96.0;
            let pid_right = cpu_right - 88.0;
            let name_x = card.x + 42.0;
            let name_w = (pid_right - 62.0 - name_x).max(20.0);
            let header_y = card.y + if embedded { 2.0 } else { 4.0 };
            let header_h = if embedded { 22.0 } else { 28.0 };
            let header_size = if embedded { 10.5 } else { 11.5 };

            let header_style = |active: bool| {
                let color = if active { theme.accent } else { theme.muted };
                TextStyle::new(header_size, 600, color, Align::Right)
            };
            painter.text(
                &tr("taskmanager.col.name", "Proceso"),
                Rect::new(card.x + 16.0, header_y, name_w + 20.0, header_h),
                TextStyle::new(header_size, 600, theme.muted, Align::Left),
            )?;
            painter.text(
                &tr("taskmanager.col.pid", "PID"),
                Rect::new(pid_right - 62.0, header_y, 62.0, header_h),
                header_style(false),
            )?;
            let cpu_header = Rect::new(cpu_right - 96.0, header_y, 88.0, header_h);
            painter.text(
                &tr("taskmanager.col.cpu", "CPU %"),
                cpu_header,
                header_style(self.sort == ProcessSort::Cpu),
            )?;
            self.hits.add(SORT_CPU, cpu_header, 0);
            let memory_header = Rect::new(mem_right - 96.0, header_y, 96.0, header_h);
            painter.text(
                &tr("taskmanager.col.memory", "Memoria"),
                memory_header,
                header_style(self.sort == ProcessSort::Memory),
            )?;
            self.hits.add(SORT_MEMORY, memory_header, 0);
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
                let hits = &mut self.hits;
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

                        // Icono con la inicial del ejecutable.
                        let avatar_side = 22.0_f32.min(row_h - 4.0);
                        let avatar = Rect::new(
                            row.x + 8.0,
                            row.y + (row_h - avatar_side) / 2.0,
                            avatar_side,
                            avatar_side,
                        );
                        painter.rounded_rect(avatar, 7.0, theme.accent_soft)?;
                        let initial: String = process
                            .name
                            .chars()
                            .next()
                            .map(|ch| ch.to_uppercase().collect())
                            .unwrap_or_else(|| "?".to_string());
                        painter.text(
                            &initial,
                            avatar,
                            TextStyle::new(11.0, 700, theme.accent, Align::Center),
                        )?;

                        let name = ellipsize(painter, &process.name, name_size, 500, name_w);
                        painter.text(
                            &name,
                            Rect::new(name_x, row.y, name_w, row_h),
                            TextStyle::new(name_size, 500, theme.text, Align::Left),
                        )?;
                        painter.text(
                            &process.pid.to_string(),
                            Rect::new(pid_right - 62.0, row.y, 62.0, row_h),
                            TextStyle::new(value_size, 400, theme.muted, Align::Right),
                        )?;
                        painter.text(
                            &format_cpu(process.cpu_percent),
                            Rect::new(cpu_right - 88.0, row.y, 88.0, row_h),
                            TextStyle::new(value_size, 600, theme.text, Align::Right),
                        )?;
                        painter.text(
                            &format_memory(process.memory_bytes),
                            Rect::new(mem_right - 96.0, row.y, 96.0, row_h),
                            TextStyle::new(value_size, 500, theme.text, Align::Right),
                        )?;

                        let confirming = confirm == Some(process.pid);
                        let button =
                            Rect::new(kill_x, row.y + (row_h - kill_h) / 2.0, kill_w, kill_h);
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
                            TextStyle::new(11.5, 600, color, Align::Center),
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
        }
    }

    fn sample_processes() -> Vec<ProcessInfo> {
        vec![
            fake(4, "System", 1_000, 0.0),
            fake(120, "chrome.exe", 500_000_000, 12.5),
            fake(340, "Code.exe", 900_000_000, 4.0),
            fake(1200, "explorer.exe", 120_000_000, 1.25),
            fake(1205, "Spotify.exe", 250_000_000, 0.05),
        ]
    }

    #[test]
    fn busqueda_por_nombre_y_pid() {
        let processes = sample_processes();
        let all: Vec<u32> = filter_and_sort(&processes, "", ProcessSort::Cpu)
            .iter()
            .map(|process| process.pid)
            .collect();
        assert_eq!(all.len(), 5);
        assert_eq!(
            all,
            vec![120, 340, 1200, 1205, 4],
            "orden por CPU por defecto"
        );

        let chrome: Vec<u32> = filter_and_sort(&processes, "CHROME", ProcessSort::Cpu)
            .iter()
            .map(|process| process.pid)
            .collect();
        assert_eq!(chrome, vec![120]);

        // El PID también sirve como búsqueda parcial.
        let by_pid: Vec<u32> = filter_and_sort(&processes, "120", ProcessSort::Cpu)
            .iter()
            .map(|process| process.pid)
            .collect();
        assert_eq!(by_pid, vec![120, 1200, 1205]);

        assert!(filter_and_sort(&processes, "no-existe", ProcessSort::Cpu).is_empty());
    }

    #[test]
    fn orden_por_memoria_y_empates() {
        let processes = sample_processes();
        let by_memory: Vec<u32> = filter_and_sort(&processes, "", ProcessSort::Memory)
            .iter()
            .map(|process| process.pid)
            .collect();
        assert_eq!(by_memory, vec![340, 120, 1205, 1200, 4]);

        // El orden por nombre se trata como CPU.
        let as_cpu: Vec<u32> = filter_and_sort(&processes, "", ProcessSort::Name)
            .iter()
            .map(|process| process.pid)
            .collect();
        assert_eq!(as_cpu, vec![120, 340, 1200, 1205, 4]);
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
    fn panel_filtra_con_el_buscador_y_teclado() {
        let mut panel = TaskManagerPanel::new();
        assert!(panel.wants_ticks());
        assert!(panel.processes.iter().any(|p| p.pid == std::process::id()));
        assert_eq!(panel.sort(), ProcessSort::Cpu);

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
        panel.set_sort(ProcessSort::Memory);
        assert_eq!(panel.sort(), ProcessSort::Memory);
        panel.set_sort(ProcessSort::Name);
        assert_eq!(panel.sort(), ProcessSort::Cpu);
        panel.tick();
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
}

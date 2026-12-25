//! Contenido de la isla: pill cerrada con hora y fecha, vista expandida con pestañas
//! Inicio/Tareas sobre tarjetas translúcidas, y modo reducido.
//!
//! La isla no guarda estado: la app rellena la `View` (textos ya traducidos, tareas y
//! aviso) y llama a `draw`; las regiones registradas se consultan con el `HitMap`.

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::Theme;

/// Id de la región que alterna entre pill cerrada y expandida (solo en Collapsed y Slim).
pub const TOGGLE: &str = "toggle";
/// Pestaña Inicio de la isla expandida.
pub const TAB_HOME: &str = "tab.home";
/// Pestaña Tareas de la isla expandida.
pub const TAB_TASKS: &str = "tab.tasks";
/// Pestaña Módulos de la isla expandida.
pub const TAB_MODULES: &str = "tab.modules";
/// Tarjeta de un módulo en la pestaña Módulos (`extra` = índice).
pub const MODULE: &str = "module";
/// Botón de ajustes de la cabecera de la isla expandida.
pub const OPEN_SETTINGS: &str = "open.settings";
/// Botón de cerrar (volver a la pill) de la isla expandida.
pub const COLLAPSE: &str = "collapse";
/// Botón "Ver tareas" de la pestaña Inicio.
pub const VIEW_TASKS: &str = "home.tasks";
/// Botón de cancelar una tarea; su región lleva el id de la tarea en `extra`.
pub const TASK_CANCEL: &str = "task.cancel";
/// Botón "Cancelar todas" de la pestaña Tareas.
pub const CANCEL_ALL: &str = "task.cancel_all";

/// Máximo de tareas visibles en la pestaña Tareas antes de resumirlas en "+N".
const MAX_TASK_ROWS: usize = 3;
const PAD: f32 = 14.0;
const HEADER_Y: f32 = 10.0;
const HEADER_H: f32 = 32.0;
const CONTENT_Y: f32 = 58.0;
const CARD_H: f32 = 46.0;
const CARD_GAP: f32 = 5.0;
const FOOTER_H: f32 = 26.0;
const HOME_CARD_H: f32 = 112.0;
const HOME_TOAST_Y: f32 = 178.0;
const TOAST_H: f32 = 40.0;

// Glifos de Segoe MDL2 Assets / Segoe Fluent Icons.
const ICON_HOME: &str = "\u{E80F}";
const ICON_TASKS: &str = "\u{E8FD}";
const ICON_SETTINGS: &str = "\u{E713}";
const ICON_CLOSE: &str = "\u{E711}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_INFO: &str = "\u{E946}";
const ICON_RIGHT: &str = "\u{E76C}";
const ICON_MODULES: &str = "\u{E71D}";

/// Tamaño y radio de la pill en DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Shape {
    pub const COLLAPSED: Self = Self {
        width: 150.0,
        height: 34.0,
        radius: 17.0,
    };
    pub const EXPANDED: Self = Self {
        width: 380.0,
        height: 250.0,
        radius: 28.0,
    };
    /// Pill pequeña y translúcida cuando otra ventana ocupa la parte superior.
    pub const SLIM: Self = Self {
        width: 96.0,
        height: 24.0,
        radius: 12.0,
    };

    /// Interpolación lineal componente a componente; `t` se limita a 0..=1.
    pub fn lerp(from: Self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            width: from.width + (to.width - from.width) * t,
            height: from.height + (to.height - from.height) * t,
            radius: from.radius + (to.radius - from.radius) * t,
        }
    }

    /// Radio efectivo sin pasar de media anchura ni media altura.
    pub fn corner_radius(&self) -> f32 {
        self.radius.min(self.width / 2.0).min(self.height / 2.0)
    }
}

/// Qué contenido dibuja la pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Collapsed,
    Expanded,
    Slim,
}

/// Pestaña activa de la isla expandida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Tasks,
    Modules,
}

/// Entrada del lanzador de módulos.
#[derive(Clone, Copy, Debug)]
pub struct ModuleEntry<'a> {
    /// Glifo Segoe MDL2 / Fluent Icons.
    pub glyph: &'a str,
    /// Nombre visible ya traducido.
    pub label: &'a str,
    /// Identificador interno del módulo.
    pub id: &'a str,
}

/// Tarea en curso tal como la muestra la isla.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskItem {
    /// Id de la tarea (se devuelve como `extra` en la región `TASK_CANCEL`).
    pub id: u64,
    pub title: String,
    /// Fracción 0..=1 o `None` si el avance es indeterminado.
    pub fraction: Option<f32>,
    /// Mensaje de estado opcional.
    pub message: Option<String>,
}

/// Textos ya traducidos que la app pasa a la isla.
#[derive(Clone, Copy, Debug)]
pub struct Texts<'a> {
    /// Etiqueta de la pestaña Inicio ("Inicio").
    pub home: &'a str,
    /// Etiqueta de la pestaña Tareas ("Tareas").
    pub tasks: &'a str,
    /// Etiqueta de la pestaña Módulos ("Módulos").
    pub modules: &'a str,
    /// Texto cuando no hay tareas ("No hay tareas en curso").
    pub no_tasks: &'a str,
    /// Frase de apoyo cuando no hay tareas ni avisos.
    pub empty_hint: &'a str,
    /// Etiqueta del botón "Ver tareas" de la pestaña Inicio.
    pub view_tasks: &'a str,
    /// Etiqueta del botón para cancelar todas ("Cancelar todas").
    pub cancel_all: &'a str,
    /// Resumen de tareas activas ya formateado ("2 tareas activas").
    pub active_tasks: &'a str,
}

/// Datos de un fotograma de la isla.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// Hora formateada según la configuración.
    pub clock: &'a str,
    /// Fecha corta ("lun 24 dic") que acompaña a la hora en la pill cerrada.
    pub date: &'a str,
    /// Pestaña activa cuando la isla está expandida.
    pub tab: Tab,
    /// Módulos que ofrece el lanzador de la pestaña Módulos.
    pub modules: &'a [ModuleEntry<'a>],
    /// Tareas activas, de la más reciente a la más antigua; la primera es la que
    /// resume la pill cerrada.
    pub tasks: &'a [TaskItem],
    /// Aviso interno que sustituye a la hora en Collapsed/Slim y sale como tarjeta en Home.
    pub toast: Option<&'a str>,
    /// Fase 0..=1 para las barras indeterminadas.
    pub phase: f32,
    pub texts: Texts<'a>,
}

/// Dibuja la pill. `shape` es el tamaño actual (puede estar animándose) y `content`
/// decide qué se muestra.
pub fn draw(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    content: Content,
    view: &View<'_>,
) -> Result<()> {
    draw_shell(painter, theme, shape, content)?;
    match content {
        Content::Expanded => draw_expanded(painter, theme, view)?,
        Content::Collapsed => {
            draw_collapsed(painter, theme, shape, view)?;
            painter.region(TOGGLE, Rect::new(0.0, 0.0, shape.width, shape.height));
        }
        Content::Slim => {
            draw_slim(painter, theme, shape, view)?;
            painter.region(TOGGLE, Rect::new(0.0, 0.0, shape.width, shape.height));
        }
    }
    Ok(())
}

/// Fondo de vidrio con un borde interior fino de 1 píxel lógico.
fn draw_shell(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    content: Content,
) -> Result<()> {
    let bounds = Rect::new(0.0, 0.0, shape.width, shape.height);
    let radius = shape.corner_radius();
    let alpha = theme.surface.3;
    let (top, bottom) = match content {
        Content::Slim => (
            theme.surface.with_alpha(alpha.min(150)),
            theme.surface.with_alpha(alpha.min(136)),
        ),
        _ => (
            theme.surface,
            theme.surface.with_alpha(alpha.saturating_sub(14)),
        ),
    };
    let border = if content == Content::Slim {
        theme
            .line
            .with_alpha(theme.line.3.saturating_sub(14).max(18))
    } else {
        theme.line
    };
    painter.rounded_rect(bounds, radius, border)?;
    let inset = 0.8;
    let inner = Rect::new(
        inset,
        inset,
        (shape.width - inset * 2.0).max(0.0),
        (shape.height - inset * 2.0).max(0.0),
    );
    painter.linear_gradient(
        inner,
        (radius - inset).max(0.0),
        &[(0.0, top), (1.0, bottom)],
    )
}

/// Porcentaje legible de una fracción 0..=1.
fn percent_label(fraction: f32) -> String {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    format!("{}%", (fraction * 100.0).round() as i32)
}

/// Recorta `text` con puntos suspensivos si no cabe en `max_width` con el estilo dado.
fn fit_text(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text(&candidate, size, weight) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted: String = chars[..low].iter().collect();
    fitted.push('…');
    fitted
}

/// Mensaje no vacío de una tarea, si lo tiene.
fn task_message(task: &TaskItem) -> Option<&str> {
    task.message.as_deref().filter(|text| !text.is_empty())
}

/// Resumen "+N" cuando hay más tareas que filas visibles.
fn hidden_tasks(total: usize) -> Option<String> {
    (total > MAX_TASK_ROWS).then(|| format!("+{}", total - MAX_TASK_ROWS))
}

/// Franja inferior fina recortada por las esquinas redondeadas de la pill.
fn bottom_bar_rect(shape: Shape, thickness: f32) -> Rect {
    let h = thickness.clamp(0.0, shape.height);
    let radius = shape.corner_radius();
    let dy = (radius - h).max(0.0);
    let half = (radius * radius - dy * dy).max(0.0).sqrt();
    let inset = (radius - half).max(0.0);
    Rect::new(
        inset,
        shape.height - h,
        (shape.width - inset * 2.0).max(0.0),
        h,
    )
}

/// Barra de progreso translúcida: rellena o deslizante cuando no hay fracción.
fn bar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    fraction: Option<f32>,
    phase: f32,
) -> Result<()> {
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.glass_strong)?;
    let (start, len) = match fraction {
        Some(value) => (
            0.0,
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            },
        ),
        None => {
            let w = 0.34;
            let p = if phase.is_finite() {
                phase.rem_euclid(1.0)
            } else {
                0.0
            };
            (p * (1.0 + w) - w, w)
        }
    };
    if len <= 0.0 {
        return Ok(());
    }
    let x = rect.x + rect.w * start.max(0.0);
    let end = rect.x + rect.w * (start + len).min(1.0);
    let w = (end - x).max(0.0);
    if w > 0.4 {
        let r = radius.min(w / 2.0).min(rect.h / 2.0);
        painter.rounded_rect(Rect::new(x, rect.y, w, rect.h), r, theme.accent)?;
    }
    Ok(())
}

fn draw_collapsed(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    match view.toast.filter(|text| !text.is_empty()) {
        Some(toast) => {
            let layout = Rect::new(12.0, 0.0, Shape::COLLAPSED.width - 24.0, shape.height);
            let text = fit_text(painter, toast, 12.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(12.5, 600, theme.text, Align::Center),
            )?;
        }
        None => {
            let has_clock = !view.clock.is_empty();
            let has_date = !view.date.is_empty();
            let h = shape.height;
            if has_clock && has_date {
                // Hora y fecha centradas como un solo grupo.
                let clock_size = 14.5;
                let date_size = 11.5;
                let w_clock = painter.measure_text(view.clock, clock_size, 600);
                let w_date = painter.measure_text(view.date, date_size, 500);
                let gap = 8.0;
                let total = w_clock + gap + w_date;
                let x = ((Shape::COLLAPSED.width - total) / 2.0).max(8.0);
                painter.text(
                    view.clock,
                    Rect::new(x, 0.0, w_clock + 2.0, h),
                    TextStyle::new(clock_size, 600, theme.text, Align::Left),
                )?;
                painter.text(
                    view.date,
                    Rect::new(x + w_clock + gap, 0.0, w_date + 2.0, h),
                    TextStyle::new(date_size, 500, theme.muted, Align::Left),
                )?;
            } else if has_clock {
                painter.text(
                    view.clock,
                    Rect::new(0.0, 0.0, Shape::COLLAPSED.width, h),
                    TextStyle::new(14.5, 600, theme.text, Align::Center),
                )?;
            } else if has_date {
                painter.text(
                    view.date,
                    Rect::new(0.0, 0.0, Shape::COLLAPSED.width, h),
                    TextStyle::new(11.5, 500, theme.muted, Align::Center),
                )?;
            }
        }
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            task.fraction,
            view.phase,
        )?;
    }
    Ok(())
}

fn draw_slim(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    match view.toast.filter(|text| !text.is_empty()) {
        Some(toast) => {
            let layout = Rect::new(4.0, 0.0, Shape::SLIM.width - 8.0, shape.height);
            let text = fit_text(painter, toast, 10.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(10.5, 600, theme.text, Align::Center),
            )?;
        }
        None => {
            let layout = Rect::new(0.0, 0.0, Shape::SLIM.width, shape.height);
            painter.text(
                view.clock,
                layout,
                TextStyle::new(11.5, 500, theme.text.with_alpha(220), Align::Center),
            )?;
        }
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            task.fraction,
            view.phase,
        )?;
    }
    Ok(())
}

fn draw_expanded(painter: &mut Painter<'_>, theme: &Theme, view: &View<'_>) -> Result<()> {
    let width = Shape::EXPANDED.width;
    let has_tasks = !view.tasks.is_empty();
    let home_w = tab_width(painter, view.texts.home);
    let tasks_w = tab_width(painter, view.texts.tasks) + if has_tasks { 22.0 } else { 0.0 };
    let modules_w = tab_width(painter, view.texts.modules);
    let home = Rect::new(PAD, HEADER_Y, home_w, HEADER_H);
    let tasks = Rect::new(PAD + home_w + 4.0, HEADER_Y, tasks_w, HEADER_H);
    let modules = Rect::new(tasks.x + tasks_w + 4.0, HEADER_Y, modules_w, HEADER_H);
    draw_tab(
        painter,
        theme,
        TAB_HOME,
        home,
        ICON_HOME,
        view.texts.home,
        view.tab == Tab::Home,
        None,
    )?;
    draw_tab(
        painter,
        theme,
        TAB_TASKS,
        tasks,
        ICON_TASKS,
        view.texts.tasks,
        view.tab == Tab::Tasks,
        has_tasks.then_some(view.tasks.len()),
    )?;
    draw_tab(
        painter,
        theme,
        TAB_MODULES,
        modules,
        ICON_MODULES,
        view.texts.modules,
        view.tab == Tab::Modules,
        None,
    )?;

    // Acciones a la derecha: ajustes y volver a la pill.
    let close = Rect::new(width - PAD - 32.0, HEADER_Y, 32.0, 32.0);
    let settings = Rect::new(close.x - 8.0 - 32.0, HEADER_Y, 32.0, 32.0);
    draw_icon_button(painter, theme, OPEN_SETTINGS, settings, ICON_SETTINGS)?;
    draw_icon_button(painter, theme, COLLAPSE, close, ICON_CLOSE)?;

    match view.tab {
        Tab::Home => draw_home(painter, theme, view, width),
        Tab::Tasks => draw_tasks(painter, theme, view, width),
        Tab::Modules => draw_modules(painter, theme, view, width),
    }
}

fn tab_width(painter: &Painter<'_>, label: &str) -> f32 {
    8.0 + 14.0 + 5.0 + painter.measure_text(label, 12.5, 600) + 8.0
}

#[allow(clippy::too_many_arguments)]
fn draw_tab(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
    label: &str,
    active: bool,
    badge: Option<usize>,
) -> Result<()> {
    if active {
        painter.rounded_rect(rect, rect.h / 2.0, theme.glass_strong)?;
    }
    let fg = if active { theme.text } else { theme.muted };
    let icon_color = if active { theme.accent } else { theme.muted };
    painter.icon(
        glyph,
        Rect::new(rect.x + 8.0, rect.y, 14.0, rect.h),
        13.0,
        icon_color,
        Align::Left,
    )?;
    let label_w = painter.measure_text(label, 12.5, 600);
    painter.text(
        label,
        Rect::new(rect.x + 27.0, rect.y, label_w + 2.0, rect.h),
        TextStyle::new(12.5, 600, fg, Align::Left),
    )?;
    if let Some(count) = badge {
        let d = 15.0;
        let badge_rect = Rect::new(rect.x + rect.w - 6.0 - d, rect.y + (rect.h - d) / 2.0, d, d);
        painter.rounded_rect(badge_rect, d / 2.0, theme.accent)?;
        let text = if count > 99 {
            "99+".to_string()
        } else {
            count.to_string()
        };
        painter.text(
            &text,
            badge_rect,
            TextStyle::new(9.5, 700, theme.on_accent, Align::Center),
        )?;
    }
    painter.region(id, rect);
    Ok(())
}

fn draw_icon_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
) -> Result<()> {
    painter.rounded_rect(rect, 10.0, theme.glass)?;
    painter.icon(glyph, rect, 14.0, theme.muted, Align::Center)?;
    painter.region(id, rect);
    Ok(())
}

fn draw_home(painter: &mut Painter<'_>, theme: &Theme, view: &View<'_>, width: f32) -> Result<()> {
    let inner = width - PAD * 2.0;
    let card = Rect::new(PAD, CONTENT_Y, inner, HOME_CARD_H);
    painter.rounded_rect(card, 18.0, theme.glass)?;
    if let Some(task) = view.tasks.first() {
        let pct = task
            .fraction
            .filter(|value| value.is_finite())
            .map(percent_label)
            .unwrap_or_else(|| "…".to_string());
        let pct_w = 64.0;
        let title_w = inner - 32.0 - pct_w - 8.0;
        let title = fit_text(painter, &task.title, 15.5, 600, title_w);
        painter.text(
            &title,
            Rect::new(card.x + 16.0, card.y + 16.0, title_w, 26.0),
            TextStyle::new(15.5, 600, theme.text, Align::Left),
        )?;
        painter.text(
            &pct,
            Rect::new(card.x + inner - 16.0 - pct_w, card.y + 16.0, pct_w, 26.0),
            TextStyle::new(14.0, 700, theme.accent, Align::Right),
        )?;
        bar(
            painter,
            theme,
            Rect::new(card.x + 16.0, card.y + 50.0, inner - 32.0, 6.0),
            task.fraction,
            view.phase,
        )?;
        let button_w = (painter.measure_text(view.texts.view_tasks, 12.0, 600) + 40.0).max(98.0);
        painter.text(
            view.texts.active_tasks,
            Rect::new(
                card.x + 16.0,
                card.y + 70.0,
                inner - 32.0 - button_w - 8.0,
                28.0,
            ),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
        let button = Rect::new(
            card.x + inner - 16.0 - button_w,
            card.y + 70.0,
            button_w,
            28.0,
        );
        painter.rounded_rect(button, 14.0, theme.glass_strong)?;
        painter.text(
            view.texts.view_tasks,
            Rect::new(button.x, button.y, button.w - 14.0, button.h),
            TextStyle::new(12.0, 600, theme.text, Align::Center),
        )?;
        painter.icon(
            ICON_RIGHT,
            Rect::new(button.x + button.w - 26.0, button.y, 14.0, button.h),
            10.0,
            theme.text,
            Align::Center,
        )?;
        painter.region(VIEW_TASKS, button);
    } else {
        let circle = Rect::new(
            card.x + 18.0,
            card.y + (HOME_CARD_H - 38.0) / 2.0,
            38.0,
            38.0,
        );
        painter.rounded_rect(circle, 19.0, theme.accent_soft)?;
        painter.icon(ICON_CHECK, circle, 16.0, theme.accent, Align::Center)?;
        let text_x = card.x + 70.0;
        let text_w = inner - 70.0 - 16.0;
        painter.text(
            view.texts.no_tasks,
            Rect::new(text_x, card.y + 32.0, text_w, 24.0),
            TextStyle::new(15.0, 600, theme.text, Align::Left),
        )?;
        let hint = fit_text(painter, view.texts.empty_hint, 11.5, 500, text_w);
        painter.text(
            &hint,
            Rect::new(text_x, card.y + 58.0, text_w, 18.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
    }

    if let Some(toast) = view.toast.filter(|text| !text.is_empty()) {
        let toast_card = Rect::new(PAD, HOME_TOAST_Y, inner, TOAST_H);
        painter.rounded_rect(toast_card, 14.0, theme.glass)?;
        painter.icon(
            ICON_INFO,
            Rect::new(toast_card.x + 14.0, toast_card.y, 16.0, TOAST_H),
            13.0,
            theme.accent,
            Align::Left,
        )?;
        let text_w = inner - 38.0 - 14.0;
        let fitted = fit_text(painter, toast, 12.5, 600, text_w);
        painter.text(
            &fitted,
            Rect::new(toast_card.x + 38.0, toast_card.y, text_w, TOAST_H),
            TextStyle::new(12.5, 600, theme.text, Align::Left),
        )?;
    }
    Ok(())
}

fn draw_modules(
    painter: &mut Painter<'_>,
    theme: &Theme,
    view: &View<'_>,
    width: f32,
) -> Result<()> {
    let inner = width - PAD * 2.0;
    let gap = 8.0;
    let card_w = ((inner - gap) / 2.0).max(0.0);
    let card_h = 31.0;
    let row_gap = 5.0;
    let start_y = CONTENT_Y + 2.0;
    if view.modules.is_empty() {
        painter.text(
            "—",
            Rect::new(PAD, start_y, inner, 60.0),
            TextStyle::new(13.0, 500, theme.muted, Align::Center),
        )?;
        return Ok(());
    }
    for (index, module) in view.modules.iter().enumerate() {
        let column = index % 2;
        let row = index / 2;
        let rect = Rect::new(
            PAD + column as f32 * (card_w + gap),
            start_y + row as f32 * (card_h + row_gap),
            card_w,
            card_h,
        );
        if rect.y + rect.h > Shape::EXPANDED.height - 8.0 {
            break;
        }
        painter.rounded_rect(rect, 12.0, theme.glass)?;
        painter.icon(
            module.glyph,
            Rect::new(rect.x + 10.0, rect.y, 18.0, rect.h),
            14.0,
            theme.accent,
            Align::Center,
        )?;
        let text_w = (rect.w - 38.0).max(0.0);
        let label = fit_text(painter, module.label, 11.5, 600, text_w);
        painter.text(
            &label,
            Rect::new(rect.x + 32.0, rect.y, text_w, rect.h),
            TextStyle::new(11.5, 600, theme.text, Align::Left),
        )?;
        painter.region_with(MODULE, rect, index as u64);
    }
    Ok(())
}

fn draw_tasks(painter: &mut Painter<'_>, theme: &Theme, view: &View<'_>, width: f32) -> Result<()> {
    let inner = width - PAD * 2.0;
    if view.tasks.is_empty() {
        let card = Rect::new(PAD, CONTENT_Y, inner, 148.0);
        painter.rounded_rect(card, 18.0, theme.glass)?;
        let circle = Rect::new(card.x + (inner - 38.0) / 2.0, card.y + 34.0, 38.0, 38.0);
        painter.rounded_rect(circle, 19.0, theme.accent_soft)?;
        painter.icon(ICON_CHECK, circle, 16.0, theme.accent, Align::Center)?;
        painter.text(
            view.texts.no_tasks,
            Rect::new(card.x + 12.0, card.y + 82.0, inner - 24.0, 22.0),
            TextStyle::new(14.5, 600, theme.text, Align::Center),
        )?;
        let hint = fit_text(painter, view.texts.empty_hint, 11.5, 500, inner - 40.0);
        painter.text(
            &hint,
            Rect::new(card.x + 20.0, card.y + 106.0, inner - 40.0, 18.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Center),
        )?;
        return Ok(());
    }

    for (index, task) in view.tasks.iter().take(MAX_TASK_ROWS).enumerate() {
        let y = CONTENT_Y + index as f32 * (CARD_H + CARD_GAP);
        let card = Rect::new(PAD, y, inner, CARD_H);
        painter.rounded_rect(card, 14.0, theme.glass)?;
        let right_w = 24.0 + 8.0 + 44.0;
        let text_w = inner - 12.0 - 12.0 - right_w - 6.0;
        let title = fit_text(painter, &task.title, 13.0, 600, text_w);
        painter.text(
            &title,
            Rect::new(card.x + 12.0, card.y + 4.0, text_w, 21.0),
            TextStyle::new(13.0, 600, theme.text, Align::Left),
        )?;
        if let Some(fraction) = task.fraction.filter(|value| value.is_finite()) {
            let pct = percent_label(fraction);
            painter.text(
                &pct,
                Rect::new(
                    card.x + inner - 12.0 - 24.0 - 8.0 - 44.0,
                    card.y + 4.0,
                    44.0,
                    21.0,
                ),
                TextStyle::new(11.5, 600, theme.accent, Align::Right),
            )?;
        }
        let cancel = Rect::new(card.x + inner - 12.0 - 24.0, card.y + 4.0, 24.0, 24.0);
        painter.rounded_rect(cancel, 8.0, theme.glass_strong)?;
        painter.icon(ICON_CLOSE, cancel, 10.5, theme.muted, Align::Center)?;
        painter.region_with(TASK_CANCEL, cancel, task.id);
        if let Some(message) = task_message(task) {
            let sub = fit_text(painter, message, 11.0, 500, text_w);
            painter.text(
                &sub,
                Rect::new(card.x + 12.0, card.y + 23.0, text_w, 16.0),
                TextStyle::new(11.0, 500, theme.muted, Align::Left),
            )?;
        }
        bar(
            painter,
            theme,
            Rect::new(card.x + 12.0, card.y + CARD_H - 5.0, inner - 24.0, 2.5),
            task.fraction,
            view.phase,
        )?;
    }

    let footer_y = Shape::EXPANDED.height - 10.0 - FOOTER_H;
    let button_w = (painter.measure_text(view.texts.cancel_all, 12.0, 600) + 30.0).max(96.0);
    let button = Rect::new(PAD, footer_y, button_w, FOOTER_H);
    painter.rounded_rect(button, FOOTER_H / 2.0, theme.glass)?;
    painter.text(
        view.texts.cancel_all,
        button,
        TextStyle::new(12.0, 600, theme.danger, Align::Center),
    )?;
    painter.region(CANCEL_ALL, button);
    if let Some(more) = hidden_tasks(view.tasks.len()) {
        painter.text(
            &more,
            Rect::new(width - PAD - 50.0, footer_y, 50.0, FOOTER_H),
            TextStyle::new(11.5, 600, theme.muted, Align::Right),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forma_expandida_actual() {
        assert_eq!(Shape::EXPANDED.width, 380.0);
        assert_eq!(Shape::EXPANDED.height, 250.0);
        assert_eq!(Shape::EXPANDED.corner_radius(), 28.0);
    }

    #[test]
    fn lerp_interpola_y_limita() {
        let mid = Shape::lerp(Shape::COLLAPSED, Shape::EXPANDED, 0.5);
        assert_eq!(mid.width, 265.0);
        assert_eq!(mid.height, 142.0);
        assert_eq!(mid.radius, 22.5);
        assert_eq!(
            Shape::lerp(Shape::SLIM, Shape::COLLAPSED, -1.0),
            Shape::SLIM
        );
        assert_eq!(
            Shape::lerp(Shape::SLIM, Shape::COLLAPSED, 2.0),
            Shape::COLLAPSED
        );
    }

    #[test]
    fn porcentaje_legible_y_redondeado() {
        assert_eq!(percent_label(0.0), "0%");
        assert_eq!(percent_label(0.456), "46%");
        assert_eq!(percent_label(1.0), "100%");
        assert_eq!(percent_label(1.7), "100%");
        assert_eq!(percent_label(-0.2), "0%");
        assert_eq!(percent_label(f32::NAN), "0%");
    }

    #[test]
    fn mensaje_vacio_se_ignora() {
        let task = TaskItem {
            id: 1,
            title: "Convertir".into(),
            fraction: Some(0.5),
            message: Some("Mitad".into()),
        };
        assert_eq!(task_message(&task), Some("Mitad"));
        let task = TaskItem {
            message: Some(String::new()),
            ..task
        };
        assert_eq!(task_message(&task), None);
        let task = TaskItem {
            message: None,
            ..task
        };
        assert_eq!(task_message(&task), None);
    }

    #[test]
    fn resumen_de_tareas_ocultas() {
        assert_eq!(hidden_tasks(3), None);
        assert_eq!(hidden_tasks(5).as_deref(), Some("+2"));
    }

    #[test]
    fn barra_inferior_respeta_las_esquinas() {
        let bar = bottom_bar_rect(Shape::COLLAPSED, 2.0);
        assert_eq!(bar.y, 32.0);
        assert_eq!(bar.h, 2.0);
        assert!((bar.x - 9.0).abs() < 0.01);
        assert!((bar.w - 132.0).abs() < 0.01);

        let slim = bottom_bar_rect(Shape::SLIM, 2.0);
        assert!((slim.x - 5.37).abs() < 0.02);
        assert!((slim.w - 85.26).abs() < 0.02);

        let tiny = bottom_bar_rect(Shape::SLIM, 40.0);
        assert_eq!(tiny.h, 24.0);
        assert!(tiny.x.abs() < 0.001);
        assert!((tiny.w - 96.0).abs() < 0.001);
    }
}

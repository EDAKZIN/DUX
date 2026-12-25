//! Contenido de la isla: pill cerrada con la hora y actividad, vista expandida con
//! pestañas Inicio/Tareas y modo reducido.
//!
//! La isla no guarda estado: la app rellena la `View` (textos ya traducidos, tareas y
//! aviso) y llama a `draw`; las regiones registradas se consultan con el `HitMap`.

use std::f32::consts::TAU;

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::Theme;
use crate::widgets;

/// Id de la región que alterna entre pill cerrada y expandida (solo en Collapsed y Slim).
pub const TOGGLE: &str = "toggle";
/// Pestaña Inicio de la isla expandida.
pub const TAB_HOME: &str = "tab.home";
/// Pestaña Tareas de la isla expandida.
pub const TAB_TASKS: &str = "tab.tasks";
/// Botón "Abrir ajustes" de la isla expandida.
pub const OPEN_SETTINGS: &str = "open.settings";
/// Botón de cerrar (volver a la pill) de la isla expandida.
pub const COLLAPSE: &str = "collapse";
/// Botón de cancelar una tarea; su región lleva el id de la tarea en `extra`.
pub const TASK_CANCEL: &str = "task.cancel";
/// Botón "Cancelar todas" de la pestaña Tareas.
pub const CANCEL_ALL: &str = "task.cancel_all";

/// Máximo de tareas visibles en la pestaña Tareas antes de resumirlas en "+N".
const MAX_TASK_ROWS: usize = 3;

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
        height: 236.0,
        radius: 26.0,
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
}

/// Tarea en curso tal como la muestra la isla.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskItem {
    /// Id de la tarea (se devuelve como `extra` en la región `TASK_CANCEL`).
    pub id: u64,
    pub title: String,
    /// Fracción 0..=1 o `None` si el avance es indeterminado.
    pub fraction: Option<f32>,
    /// Mensaje de estado opcional; si existe sustituye al porcentaje.
    pub message: Option<String>,
}

/// Textos ya traducidos que la app pasa a la isla.
#[derive(Clone, Copy, Debug)]
pub struct Texts<'a> {
    /// Etiqueta de la pestaña Inicio ("Inicio").
    pub home: &'a str,
    /// Etiqueta de la pestaña Tareas ("Tareas").
    pub tasks: &'a str,
    /// Etiqueta del botón de ajustes ("Abrir ajustes").
    pub open_settings: &'a str,
    /// Texto cuando no hay tareas ("No hay tareas en curso").
    pub no_tasks: &'a str,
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
    /// Pestaña activa cuando la isla está expandida.
    pub tab: Tab,
    /// Tareas activas, de la más reciente a la más antigua; la primera es la que
    /// resume la pill cerrada.
    pub tasks: &'a [TaskItem],
    /// Aviso interno que sustituye a la hora en Collapsed/Slim y sale como tarjeta en Home.
    pub toast: Option<&'a str>,
    /// Fase 0..=1 para animaciones (pulso del punto y barras indeterminadas).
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
    let fill = match content {
        Content::Slim => theme.surface.with_alpha(160),
        _ => theme.surface,
    };
    painter.rounded_rect(
        Rect::new(0.0, 0.0, shape.width, shape.height),
        shape.corner_radius(),
        fill,
    )?;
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

/// Alfa del punto de actividad para una fase 0..=1 (entre 90 y 255).
fn pulse_alpha(phase: f32) -> u8 {
    let t = if phase.is_finite() {
        phase.rem_euclid(1.0)
    } else {
        0.0
    };
    let wave = 0.5 + 0.5 * (t * TAU).sin();
    (90.0 + (255.0 - 90.0) * wave).round() as u8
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

/// Segunda línea de una tarea: su mensaje o, si no hay, el porcentaje.
fn task_subtitle(task: &TaskItem) -> String {
    match (&task.message, task.fraction) {
        (Some(message), _) if !message.is_empty() => message.clone(),
        (_, Some(fraction)) => percent_label(fraction),
        _ => String::new(),
    }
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

fn draw_collapsed(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    let active = view.tasks.first();
    // Punto de acento a la izquierda; pulsa si hay tareas activas.
    let dot = 6.0;
    let dot_color = if active.is_some() {
        theme.accent.with_alpha(pulse_alpha(view.phase))
    } else {
        theme.accent
    };
    painter.rounded_rect(
        Rect::new(14.0, (shape.height - dot) / 2.0, dot, dot),
        dot / 2.0,
        dot_color,
    )?;
    match view.toast {
        Some(toast) if !toast.is_empty() => {
            let layout = Rect::new(24.0, 0.0, Shape::COLLAPSED.width - 34.0, shape.height);
            let text = fit_text(painter, toast, 12.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(12.5, 600, theme.text, Align::Center),
            )?;
        }
        _ => {
            // Hora centrada sobre el ancho final y el alto actual, para que siga centrada al animar.
            let layout = Rect::new(0.0, 0.0, Shape::COLLAPSED.width, shape.height);
            painter.text(
                view.clock,
                layout,
                TextStyle::new(14.0, 600, theme.text, Align::Center),
            )?;
        }
    }
    if let Some(task) = active {
        widgets::progress(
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
    // Sin punto de acento: solo la hora o el aviso, más pequeño.
    match view.toast {
        Some(toast) if !toast.is_empty() => {
            let layout = Rect::new(4.0, 0.0, Shape::SLIM.width - 8.0, shape.height);
            let text = fit_text(painter, toast, 10.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(10.5, 600, theme.text, Align::Center),
            )?;
        }
        _ => {
            let layout = Rect::new(0.0, 0.0, Shape::SLIM.width, shape.height);
            painter.text(
                view.clock,
                layout,
                TextStyle::new(11.0, 500, theme.text.with_alpha(210), Align::Center),
            )?;
        }
    }
    if let Some(task) = view.tasks.first() {
        widgets::progress(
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
    let pad = 18.0;

    // Cabecera: marca, hora y botón de cerrar.
    painter.text(
        "DUX",
        Rect::new(pad, 12.0, 80.0, 34.0),
        TextStyle::new(20.0, 700, theme.text, Align::Left),
    )?;
    let close_size = 28.0;
    let close = Rect::new(width - pad - close_size, 15.0, close_size, close_size);
    painter.rounded_rect(close, 8.0, theme.card)?;
    painter.text(
        "×",
        close,
        TextStyle::new(16.0, 600, theme.muted, Align::Center),
    )?;
    painter.region(COLLAPSE, close);
    let time = Rect::new(width - pad - close_size - 8.0 - 120.0, 12.0, 120.0, 34.0);
    painter.text(
        view.clock,
        time,
        TextStyle::new(13.0, 500, theme.muted, Align::Right),
    )?;

    // Pestañas Inicio y Tareas.
    let tab_w = 96.0;
    let tab = Rect::new(pad, 52.0, tab_w, 30.0);
    widgets::tab(
        painter,
        theme,
        TAB_HOME,
        tab,
        view.texts.home,
        view.tab == Tab::Home,
    )?;
    let tab = Rect::new(pad + tab_w + 8.0, 52.0, tab_w, 30.0);
    widgets::tab(
        painter,
        theme,
        TAB_TASKS,
        tab,
        view.texts.tasks,
        view.tab == Tab::Tasks,
    )?;
    painter.hline(pad, 91.0, width - pad * 2.0, 1.0, theme.line)?;

    match view.tab {
        Tab::Home => draw_home(painter, theme, view, width, pad),
        Tab::Tasks => draw_tasks(painter, theme, view, width, pad),
    }
}

fn draw_home(
    painter: &mut Painter<'_>,
    theme: &Theme,
    view: &View<'_>,
    width: f32,
    pad: f32,
) -> Result<()> {
    let inner = width - pad * 2.0;
    let latest = view.tasks.first();
    if let Some(task) = latest {
        let pct = task
            .fraction
            .map(percent_label)
            .unwrap_or_else(|| "…".to_string());
        let title_w = inner - 64.0;
        painter.text(
            &task.title,
            Rect::new(pad, 94.0, title_w, 20.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        painter.text(
            &pct,
            Rect::new(pad + title_w + 4.0, 94.0, inner - title_w - 4.0, 20.0),
            TextStyle::new(12.0, 500, theme.muted, Align::Right),
        )?;
        widgets::progress(
            painter,
            theme,
            Rect::new(pad, 120.0, inner, 6.0),
            task.fraction,
            view.phase,
        )?;
    }

    if let Some(toast) = view.toast.filter(|text| !text.is_empty()) {
        let toast_w = inner;
        let card = Rect::new(
            pad,
            if latest.is_some() { 136.0 } else { 100.0 },
            toast_w,
            26.0,
        );
        painter.rounded_rect(card, 10.0, theme.card)?;
        let dot = 6.0;
        painter.rounded_rect(
            Rect::new(card.x + 12.0, card.y + (card.h - dot) / 2.0, dot, dot),
            dot / 2.0,
            theme.accent,
        )?;
        let text_rect = Rect::new(
            card.x + 12.0 + dot + 8.0,
            card.y,
            toast_w - 12.0 - dot - 8.0 - 12.0,
            card.h,
        );
        let fitted = fit_text(painter, toast, 12.0, 500, text_rect.w);
        painter.text(
            &fitted,
            text_rect,
            TextStyle::new(12.0, 500, theme.text, Align::Left),
        )?;
    }

    let status = if view.tasks.is_empty() {
        view.texts.no_tasks
    } else {
        view.texts.active_tasks
    };
    painter.text(
        status,
        Rect::new(pad, 164.0, inner, 20.0),
        TextStyle::new(12.0, 500, theme.muted, Align::Left),
    )?;

    // Botón primario "Abrir ajustes" abajo a la izquierda.
    let label_w = painter.measure_text(view.texts.open_settings, 13.0, 600);
    let button_w = (label_w + 32.0).max(110.0).min(inner);
    let button = Rect::new(pad, Shape::EXPANDED.height - 16.0 - 30.0, button_w, 30.0);
    widgets::button(
        painter,
        theme,
        OPEN_SETTINGS,
        button,
        view.texts.open_settings,
        true,
    )
}

fn draw_tasks(
    painter: &mut Painter<'_>,
    theme: &Theme,
    view: &View<'_>,
    width: f32,
    pad: f32,
) -> Result<()> {
    let inner = width - pad * 2.0;
    if view.tasks.is_empty() {
        painter.text(
            view.texts.no_tasks,
            Rect::new(pad, 108.0, inner, 56.0),
            TextStyle::new(13.0, 500, theme.muted, Align::Center),
        )?;
        return Ok(());
    }

    let row_h = 30.0;
    let gap = 2.0;
    let cancel_size = 26.0;
    for (index, task) in view.tasks.iter().take(MAX_TASK_ROWS).enumerate() {
        let y = 96.0 + index as f32 * (row_h + gap);
        let text_w = inner - cancel_size - 10.0;
        painter.text(
            &task.title,
            Rect::new(pad, y - 2.0, text_w, 18.0),
            TextStyle::new(13.0, 600, theme.text, Align::Left),
        )?;
        let subtitle = task_subtitle(task);
        painter.text(
            &subtitle,
            Rect::new(pad, y + 12.0, text_w, 16.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Left),
        )?;
        // Botón de cancelar la tarea; la región lleva su id en `extra`.
        let cancel = Rect::new(width - pad - cancel_size, y + 2.0, cancel_size, cancel_size);
        painter.rounded_rect(cancel, 7.0, theme.card)?;
        painter.text(
            "×",
            cancel,
            TextStyle::new(15.0, 600, theme.muted, Align::Center),
        )?;
        painter.region_with(TASK_CANCEL, cancel, task.id);
        widgets::progress(
            painter,
            theme,
            Rect::new(pad, y + row_h - 2.0, text_w, 2.0),
            task.fraction,
            view.phase,
        )?;
    }

    // Pie: cancelar todas e indicador de tareas ocultas.
    let footer_y = Shape::EXPANDED.height - 16.0 - 26.0;
    let label_w = painter.measure_text(view.texts.cancel_all, 13.0, 600);
    let cancel_w = (label_w + 32.0).max(104.0).min(inner);
    widgets::button(
        painter,
        theme,
        CANCEL_ALL,
        Rect::new(pad, footer_y, cancel_w, 26.0),
        view.texts.cancel_all,
        false,
    )?;
    if let Some(more) = hidden_tasks(view.tasks.len()) {
        painter.text(
            &more,
            Rect::new(width - pad - 50.0, footer_y, 50.0, 26.0),
            TextStyle::new(12.0, 500, theme.muted, Align::Right),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_es_mas_grande_que_antes() {
        assert_eq!(Shape::EXPANDED.width, 380.0);
        assert_eq!(Shape::EXPANDED.height, 236.0);
        assert_eq!(Shape::EXPANDED.corner_radius(), 26.0);
    }

    #[test]
    fn lerp_interpola_y_limita() {
        let mid = Shape::lerp(Shape::COLLAPSED, Shape::EXPANDED, 0.5);
        assert_eq!(mid.width, 265.0);
        assert_eq!(mid.height, 135.0);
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
    fn subtitulo_prefiere_mensaje_y_luego_porcentaje() {
        let task = TaskItem {
            id: 1,
            title: "Convertir".into(),
            fraction: Some(0.5),
            message: Some("Mitad".into()),
        };
        assert_eq!(task_subtitle(&task), "Mitad");
        let task = TaskItem {
            message: None,
            ..task
        };
        assert_eq!(task_subtitle(&task), "50%");
        let task = TaskItem {
            fraction: None,
            ..task
        };
        assert_eq!(task_subtitle(&task), "");
    }

    #[test]
    fn resumen_de_tareas_ocultas() {
        assert_eq!(hidden_tasks(3), None);
        assert_eq!(hidden_tasks(5).as_deref(), Some("+2"));
    }

    #[test]
    fn pulso_entre_90_y_255() {
        assert_eq!(pulse_alpha(0.0), 173);
        assert_eq!(pulse_alpha(0.25), 255);
        assert_eq!(pulse_alpha(0.75), 90);
        assert_eq!(pulse_alpha(-0.75), pulse_alpha(0.25));
        assert_eq!(pulse_alpha(f32::NAN), 173);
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

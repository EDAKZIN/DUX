//! Contenido de la isla: pill cerrada con la hora, vista expandida y modo reducido.

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::Theme;

/// Id de la región que alterna entre pill cerrada y expandida.
pub const TOGGLE: &str = "toggle";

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
        width: 360.0,
        height: 120.0,
        radius: 24.0,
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

/// Dibuja la pill. `shape` es el tamaño actual (puede estar animándose) y `content`
/// decide qué se muestra.
pub fn draw(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    content: Content,
    clock: &str,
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
        Content::Expanded => draw_expanded(painter, theme, clock)?,
        Content::Collapsed => draw_collapsed(painter, theme, shape, clock)?,
        Content::Slim => draw_slim(painter, theme, shape, clock)?,
    }
    painter.region(TOGGLE, Rect::new(0.0, 0.0, shape.width, shape.height));
    Ok(())
}

fn draw_collapsed(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    clock: &str,
) -> Result<()> {
    // Indicador de acento a la izquierda.
    let dot = 6.0;
    painter.rounded_rect(
        Rect::new(14.0, (shape.height - dot) / 2.0, dot, dot),
        dot / 2.0,
        theme.accent,
    )?;
    // Hora centrada sobre el ancho final y el alto actual, para que siga centrada al animar.
    let layout = Rect::new(0.0, 0.0, Shape::COLLAPSED.width, shape.height);
    painter.text(
        clock,
        layout,
        TextStyle::new(14.0, 600, theme.text, Align::Center),
    )
}

fn draw_slim(painter: &mut Painter<'_>, theme: &Theme, shape: Shape, clock: &str) -> Result<()> {
    // Sin punto de acento: solo la hora, más pequeña y atenuada.
    let layout = Rect::new(0.0, 0.0, Shape::SLIM.width, shape.height);
    painter.text(
        clock,
        layout,
        TextStyle::new(11.0, 500, theme.text.with_alpha(210), Align::Center),
    )
}

fn draw_expanded(painter: &mut Painter<'_>, theme: &Theme, clock: &str) -> Result<()> {
    // El contenido usa siempre el tamaño expandido final; la superficie lo recorta mientras crece.
    let width = Shape::EXPANDED.width;
    let pad = 20.0;

    let title = Rect::new(pad, 14.0, 160.0, 32.0);
    painter.text(
        "DUX",
        title,
        TextStyle::new(20.0, 700, theme.text, Align::Left),
    )?;
    let time = Rect::new(width - pad - 100.0, 14.0, 100.0, 32.0);
    painter.text(
        clock,
        time,
        TextStyle::new(14.0, 600, theme.muted, Align::Right),
    )?;

    painter.hline(pad, 56.0, width - pad * 2.0, 1.0, theme.line)?;

    let dot = 6.0;
    painter.rounded_rect(Rect::new(pad, 81.0, dot, dot), dot / 2.0, theme.accent)?;
    let caption = Rect::new(pad + dot + 8.0, 68.0, 220.0, 32.0);
    painter.text(
        "Overlay nativo",
        caption,
        TextStyle::new(13.0, 400, theme.muted, Align::Left),
    )
}

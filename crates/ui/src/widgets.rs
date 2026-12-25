//! Widgets sin estado: dibujan su forma y registran su región de hit-test.

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::{Rgba, Theme};

/// Tamaño y grosor del texto de los controles.
const LABEL_SIZE: f32 = 13.0;
const LABEL_WEIGHT: u16 = 600;

/// Botón de texto en forma de pill. El primario usa el color de acento; el secundario,
/// un fondo translúcido resaltado.
pub fn button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    label: &str,
    primary: bool,
) -> Result<()> {
    let (fill, color) = if primary {
        (theme.accent, theme.on_accent)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, (rect.h / 2.0).min(12.0), fill)?;
    painter.text(
        label,
        rect,
        TextStyle::new(LABEL_SIZE, LABEL_WEIGHT, color, Align::Center),
    )?;
    painter.region(id, rect);
    Ok(())
}

/// Interruptor deslizante (44x24 DIPs como tamaño sugerido).
pub fn switch(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    on: bool,
) -> Result<()> {
    let radius = rect.h / 2.0;
    let track = if on { theme.accent } else { theme.track };
    painter.rounded_rect(rect, radius, track)?;
    let knob = (rect.h - 6.0).max(2.0);
    let x = if on {
        rect.x + rect.w - 3.0 - knob
    } else {
        rect.x + 3.0
    };
    let y = rect.y + (rect.h - knob) / 2.0;
    // Sombra de un píxel bajo la perilla para darle volumen.
    painter.rounded_rect(
        Rect::new(x, y + 1.0, knob, knob),
        knob / 2.0,
        Rgba::BLACK.with_alpha(48),
    )?;
    painter.rounded_rect(Rect::new(x, y, knob, knob), knob / 2.0, Rgba::WHITE)?;
    painter.region(id, rect);
    Ok(())
}

/// Selector segmentado. Cada opción registra su región con el id de `ids` en su posición;
/// si faltan ids se usa `id_base` como respaldo.
pub fn segmented(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id_base: &'static str,
    ids: &[&'static str],
    rect: Rect,
    labels: &[&str],
    selected: usize,
) -> Result<()> {
    let count = labels.len();
    if count == 0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    painter.rounded_rect(rect, rect.h / 2.0, theme.track)?;
    let cell_w = rect.w / count as f32;
    let inset = 2.0;
    for (index, label) in labels.iter().enumerate() {
        let cell = Rect::new(rect.x + cell_w * index as f32, rect.y, cell_w, rect.h);
        let active = index == selected;
        if active {
            let inner = Rect::new(
                cell.x + inset,
                cell.y + inset,
                (cell.w - inset * 2.0).max(0.0),
                (cell.h - inset * 2.0).max(0.0),
            );
            painter.rounded_rect(inner, inner.h / 2.0, theme.accent)?;
        }
        let (color, weight) = if active {
            (theme.on_accent, LABEL_WEIGHT)
        } else {
            (theme.muted, 500)
        };
        painter.text(
            label,
            cell,
            TextStyle::new(12.5, weight, color, Align::Center),
        )?;
        let id = ids.get(index).copied().unwrap_or(id_base);
        painter.region(id, cell);
    }
    Ok(())
}

/// Pestaña o elemento de navegación; la activa se resalta con el color de acento.
pub fn tab(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    label: &str,
    active: bool,
) -> Result<()> {
    if active {
        painter.rounded_rect(rect, 10.0, theme.accent)?;
        painter.text(
            label,
            rect,
            TextStyle::new(LABEL_SIZE, LABEL_WEIGHT, theme.on_accent, Align::Center),
        )?;
    } else {
        painter.rounded_rect(rect, 10.0, theme.track)?;
        painter.text(
            label,
            rect,
            TextStyle::new(LABEL_SIZE, 500, theme.muted, Align::Center),
        )?;
    }
    painter.region(id, rect);
    Ok(())
}

/// Barra de progreso. Con `Some(fraction)` (0..=1) rellena la fracción; con `None`
/// desliza un segmento según `phase` (0..=1).
pub fn progress(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    fraction: Option<f32>,
    phase: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.track)?;
    match fraction {
        Some(fraction) => {
            let fraction = if fraction.is_finite() {
                fraction.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let width = rect.w * fraction;
            if width > 0.5 {
                painter.rounded_rect(
                    Rect::new(rect.x, rect.y, width, rect.h),
                    radius,
                    theme.accent,
                )?;
            }
        }
        None => {
            let phase = if phase.is_finite() {
                phase.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let width = (rect.w * 0.35).max(rect.h).min(rect.w);
            let x = rect.x + (rect.w - width) * phase;
            painter.rounded_rect(Rect::new(x, rect.y, width, rect.h), radius, theme.accent)?;
        }
    }
    Ok(())
}

/// Título de sección (22px, negrita).
pub fn heading(painter: &mut Painter<'_>, text: &str, rect: Rect, theme: &Theme) -> Result<()> {
    painter.text(
        text,
        rect,
        TextStyle::new(22.0, 700, theme.text, Align::Left),
    )
}

/// Texto de apoyo (12px, atenuado).
pub fn hint(painter: &mut Painter<'_>, text: &str, rect: Rect, theme: &Theme) -> Result<()> {
    painter.text(
        text,
        rect,
        TextStyle::new(12.0, 400, theme.muted, Align::Left),
    )
}

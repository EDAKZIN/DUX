//! Widgets sin estado: dibujan su forma y registran su región de hit-test.
//! Incluye helpers de vidrio compartidos por la isla y los paneles.

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::{Rgba, Theme};

/// Tamaño y grosor del texto de los controles.
const LABEL_SIZE: f32 = 13.0;
const LABEL_WEIGHT: u16 = 600;

/// Sin brillo de vidrio: se mantiene la firma para no tocar a quien la llama, pero el
/// estilo es de transparencia plana.
pub fn sheen(_painter: &mut Painter<'_>, _rect: Rect, _radius: f32) -> Result<()> {
    Ok(())
}

/// Tarjeta translúcida plana: relleno uniforme y borde fino de 1 DIP.
pub fn glass_card(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    radius: f32,
    _accent: Option<Rgba>,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
    painter.rounded_rect(rect, radius, theme.glass)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)
}

/// Ficha redondeada de icono: radio 8–11, fondo del color al 18 % e icono centrado.
pub fn icon_badge(
    painter: &mut Painter<'_>,
    rect: Rect,
    glyph: &str,
    color: Rgba,
    size: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let side = rect.w.min(rect.h);
    let radius = (side * 0.32).clamp(8.0, 11.0).min(side / 2.0);
    painter.rounded_rect(rect, radius, color.with_alpha(46))?;
    let size = if size > 0.0 {
        size
    } else {
        (side * 0.46).clamp(10.0, 20.0)
    };
    painter.icon(glyph, rect, size, color, Align::Center)
}

/// Botón de texto en forma de pill. El primario usa el color de acento; el secundario,
/// vidrio con brillo superior y borde de 1 DIP.
pub fn button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    label: &str,
    primary: bool,
) -> Result<()> {
    button_hovered(painter, theme, id, rect, label, primary, false)
}

/// Igual que [`button`], con estado de hover (`glass_hover` en los secundarios).
#[allow(clippy::too_many_arguments)]
pub fn button_hovered(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    label: &str,
    primary: bool,
    hovered: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        painter.region(id, rect);
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let (fill, color) = if primary {
        (theme.accent, theme.on_accent)
    } else if hovered {
        (theme.glass_hover, theme.text)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !primary || hovered {
        sheen(painter, rect, radius)?;
    }
    if !primary {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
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
    switch_hovered(painter, theme, id, rect, on, false)
}

/// Igual que [`switch`], con estado de hover (borde más marcado).
pub fn switch_hovered(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    on: bool,
    hovered: bool,
) -> Result<()> {
    switch_hover_mix(
        painter,
        theme,
        id,
        rect,
        on,
        if hovered { 1.0 } else { 0.0 },
    )
}

/// Igual que [`switch_hovered`] con el hover interpolado 0..=1: el borde marcado
/// aparece con opacidad progresiva al acercar el ratón.
pub fn switch_hover_mix(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    on: bool,
    hover: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        painter.region(id, rect);
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let track = if on { theme.accent } else { theme.track };
    painter.rounded_rect(rect, radius, track)?;
    let hover = if hover.is_finite() {
        hover.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if hover >= 0.999 {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    } else {
        if !on {
            painter.round_rect_stroke(rect, radius, 1.0, theme.line)?;
        }
        if hover > 0.001 {
            let alpha = (theme.border.3 as f32 * hover).round().clamp(0.0, 255.0) as u8;
            painter.round_rect_stroke(rect, radius, 1.0, theme.border.with_alpha(alpha))?;
        }
    }
    let knob = (rect.h - 6.0).max(2.0).min(rect.w);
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
    // Sobre pista clara (encendido) la perilla va oscura; sobre la pista apagada, clara.
    let knob_color = if on { theme.on_accent } else { theme.text };
    painter.rounded_rect(Rect::new(x, y, knob, knob), knob / 2.0, knob_color)?;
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
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.track)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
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
            let inner_radius = inner.h / 2.0;
            painter.rounded_rect(inner, inner_radius, theme.accent)?;
            sheen(painter, inner, inner_radius)?;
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
        sheen(painter, rect, 10.0)?;
        painter.text(
            label,
            rect,
            TextStyle::new(LABEL_SIZE, LABEL_WEIGHT, theme.on_accent, Align::Center),
        )?;
    } else {
        painter.rounded_rect(rect, 10.0, theme.glass_strong)?;
        painter.round_rect_stroke(rect, 10.0, 1.0, theme.border)?;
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
    progress_colored(painter, rect, fraction, phase, theme.track, theme.load)
}

/// Barra de progreso con colores explícitos de pista y relleno (métricas, tareas).
pub fn progress_colored(
    painter: &mut Painter<'_>,
    rect: Rect,
    fraction: Option<f32>,
    phase: f32,
    track: Rgba,
    fill: Rgba,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, track)?;
    match fraction {
        Some(fraction) => {
            let fraction = if fraction.is_finite() {
                fraction.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let width = rect.w * fraction;
            if width > 0.5 {
                painter.rounded_rect(Rect::new(rect.x, rect.y, width, rect.h), radius, fill)?;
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
            painter.rounded_rect(Rect::new(x, rect.y, width, rect.h), radius, fill)?;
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

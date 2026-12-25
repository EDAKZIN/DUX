//! Lista virtualizada con scroll vertical, barra fina y selección.
//!
//! Cada fila visible registra la región `id` con `extra = índice`; su parte fuera del
//! rectángulo de la lista no se registra, así un clic fuera no selecciona filas ocultas.

use windows::core::Result;

use crate::painter::{Painter, Rect};
use crate::theme::Theme;

/// Filas que avanza una muesca de rueda (`delta` 120).
const ROWS_PER_NOTCH: f32 = 3.0;
/// Espacio reservado a la derecha para la barra cuando hay desbordamiento.
const SCROLLBAR_SPACE: f32 = 8.0;
const THUMB_WIDTH: f32 = 4.0;
const THUMB_MIN: f32 = 24.0;

/// Estado de una lista con scroll y fila seleccionada.
#[derive(Clone, Debug, Default)]
pub struct ListState {
    /// Desplazamiento vertical en DIPs desde el origen del contenido.
    pub scroll: f32,
    /// Índice de la fila seleccionada.
    pub selected: Option<usize>,
}

impl ListState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Desplaza según la rueda (convención Win32: `delta` positivo, rueda hacia arriba,
    /// reduce el scroll; negativo baja) y lo limita al contenido. Una muesca (120) = 3 filas.
    pub fn wheel(&mut self, delta: i32, row_h: f32, item_count: usize, viewport_h: f32) {
        let max = Self::max_scroll(row_h, item_count, viewport_h);
        let step = delta as f32 / 120.0 * row_h * ROWS_PER_NOTCH;
        let next = if step.is_finite() {
            self.scroll - step
        } else {
            self.scroll
        };
        self.scroll = if next.is_finite() {
            next.clamp(0.0, max)
        } else {
            0.0
        };
    }

    /// Scroll máximo útil para `item_count` filas de `row_h` en un alto visible `viewport_h`.
    pub fn max_scroll(row_h: f32, item_count: usize, viewport_h: f32) -> f32 {
        if row_h <= 0.0 || !row_h.is_finite() || !viewport_h.is_finite() {
            return 0.0;
        }
        (item_count as f32 * row_h - viewport_h.max(0.0)).max(0.0)
    }

    pub fn set_selected(&mut self, index: usize) {
        self.selected = Some(index);
    }

    pub fn clear_selected(&mut self) {
        self.selected = None;
    }

    /// Ajusta `scroll` lo mínimo para que la fila `index` quede visible.
    pub fn scroll_to(&mut self, index: usize, row_h: f32, item_count: usize, viewport_h: f32) {
        if row_h <= 0.0 || !row_h.is_finite() || !viewport_h.is_finite() || viewport_h <= 0.0 {
            return;
        }
        let max = Self::max_scroll(row_h, item_count, viewport_h);
        let scroll = if self.scroll.is_finite() {
            self.scroll.clamp(0.0, max)
        } else {
            0.0
        };
        let top = index as f32 * row_h;
        let bottom = top + row_h;
        let next = if top < scroll {
            top
        } else if bottom > scroll + viewport_h {
            bottom - viewport_h
        } else {
            scroll
        };
        self.scroll = next.clamp(0.0, max);
    }

    /// Verdadero si la fila `index` cabe completa en el alto visible actual.
    pub fn is_visible(&self, index: usize, row_h: f32, viewport_h: f32) -> bool {
        if row_h <= 0.0 || !row_h.is_finite() || !viewport_h.is_finite() {
            return false;
        }
        let top = index as f32 * row_h;
        top >= self.scroll && top + row_h <= self.scroll + viewport_h + 0.001
    }
}

/// Rango `[primera, última)` de filas que tocan el alto visible para un `scroll` dado.
pub fn visible_range(
    scroll: f32,
    row_h: f32,
    viewport_h: f32,
    item_count: usize,
) -> (usize, usize) {
    if row_h <= 0.0
        || !row_h.is_finite()
        || viewport_h <= 0.0
        || !viewport_h.is_finite()
        || item_count == 0
    {
        return (0, 0);
    }
    let scroll = if scroll.is_finite() {
        scroll.max(0.0)
    } else {
        0.0
    };
    let first = ((scroll / row_h).floor() as usize).min(item_count);
    let last = (((scroll + viewport_h) / row_h).ceil() as usize).min(item_count);
    (first, last.max(first))
}

/// Dibuja una lista virtualizada: recorta a `rect`, pinta solo las filas visibles con
/// `draw_row(painter, fila, índice, seleccionada)`, dibuja la barra si hace falta y
/// registra cada fila visible (parte recortada) con `id` y `extra = índice`.
#[allow(clippy::too_many_arguments)]
pub fn draw_list<F>(
    painter: &mut Painter<'_>,
    theme: &Theme,
    state: &mut ListState,
    id: &'static str,
    rect: Rect,
    item_count: usize,
    row_h: f32,
    mut draw_row: F,
) -> Result<()>
where
    F: FnMut(&mut Painter<'_>, Rect, usize, bool) -> Result<()>,
{
    if rect.w <= 0.0 || rect.h <= 0.0 || row_h <= 0.0 || !row_h.is_finite() {
        state.scroll = 0.0;
        return Ok(());
    }
    let max_scroll = ListState::max_scroll(row_h, item_count, rect.h);
    state.scroll = if state.scroll.is_finite() {
        state.scroll.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    let has_bar = max_scroll > 0.0;
    let row_w = (rect.w - if has_bar { SCROLLBAR_SPACE } else { 0.0 }).max(0.0);
    let (first, last) = visible_range(state.scroll, row_h, rect.h, item_count);
    painter.push_clip(rect);
    for index in first..last {
        let top = rect.y - state.scroll + index as f32 * row_h;
        let row = Rect::new(rect.x, top, row_w, row_h);
        draw_row(painter, row, index, state.selected == Some(index))?;
        // Solo la parte dentro del viewport es clickeable.
        let visible_top = top.max(rect.y);
        let visible_bottom = (top + row_h).min(rect.y + rect.h);
        if visible_bottom > visible_top {
            painter.region_with(
                id,
                Rect::new(row.x, visible_top, row.w, visible_bottom - visible_top),
                index as u64,
            );
        }
    }
    painter.pop_clip();

    if has_bar {
        let track = rect.h;
        let content = item_count as f32 * row_h;
        let thumb = (track * track / content).clamp(THUMB_MIN.min(track), track);
        let y = rect.y + (track - thumb) * (state.scroll / max_scroll);
        painter.rounded_rect(
            Rect::new(rect.x + rect.w - THUMB_WIDTH - 2.0, y, THUMB_WIDTH, thumb),
            THUMB_WIDTH / 2.0,
            theme.muted.with_alpha(110),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rueda_desplaza_tres_filas_por_muesca_y_limita() {
        let mut state = ListState::new();
        // 10 filas de 30 = 300; viewport 100 -> max 200.
        state.wheel(-120, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 90.0);
        state.wheel(-120, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 180.0);
        state.wheel(-120, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 200.0);
        state.wheel(120, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 110.0);
        state.wheel(1200, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 0.0);
    }

    #[test]
    fn rueda_sin_desbordamiento_no_mueve() {
        let mut state = ListState {
            scroll: 50.0,
            selected: None,
        };
        state.wheel(-120, 30.0, 2, 100.0);
        assert_eq!(state.scroll, 0.0);
        assert_eq!(ListState::max_scroll(30.0, 2, 100.0), 0.0);
        assert_eq!(ListState::max_scroll(0.0, 10, 100.0), 0.0);
    }

    #[test]
    fn seleccion_y_scroll_hasta_fila() {
        let mut state = ListState::new();
        assert_eq!(state.selected, None);
        state.set_selected(7);
        assert_eq!(state.selected, Some(7));
        // Fila 7 (210..240) con viewport 100 baja el scroll a 140.
        state.scroll_to(7, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 140.0);
        assert!(state.is_visible(7, 30.0, 100.0));
        // Fila 0 sube el scroll a 0.
        state.scroll_to(0, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 0.0);
        // Fila 9 no puede bajar más allá del máximo 200.
        state.scroll_to(9, 30.0, 10, 100.0);
        assert_eq!(state.scroll, 200.0);
        assert!(state.is_visible(9, 30.0, 100.0));
        assert!(!state.is_visible(0, 30.0, 100.0));
        state.clear_selected();
        assert_eq!(state.selected, None);
    }

    #[test]
    fn rango_visible_incluye_parciales() {
        assert_eq!(visible_range(0.0, 30.0, 100.0, 10), (0, 4));
        assert_eq!(visible_range(15.0, 30.0, 100.0, 10), (0, 4));
        assert_eq!(visible_range(30.0, 30.0, 100.0, 10), (1, 5));
        assert_eq!(visible_range(200.0, 30.0, 100.0, 10), (6, 10));
        assert_eq!(visible_range(0.0, 30.0, 100.0, 0), (0, 0));
        assert_eq!(visible_range(0.0, 30.0, 100.0, 2), (0, 2));
        assert_eq!(visible_range(f32::NAN, 30.0, 100.0, 5), (0, 4));
    }
}

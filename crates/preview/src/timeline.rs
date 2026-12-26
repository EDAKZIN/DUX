//! Widget común de línea de tiempo con rango `[0, duración]` y tiradores de inicio y fin.

use dux_ui::form::{VK_END, VK_HOME, VK_LEFT, VK_RIGHT};
use dux_ui::painter::{Painter, Rect};
use dux_ui::{Rgba, Theme};

use crate::PreviewValues;

/// Región de la tarjeta de la línea de tiempo (clic y arrastre).
pub const TIMELINE_ID: &str = "preview.timeline";
/// Duración mínima de la selección en milisegundos.
pub const MIN_RANGE_MS: u64 = 50;
/// Ancho de cada tirador en DIPs.
pub const HANDLE_W: f32 = 8.0;
/// Diámetro del pomo circular de cada tirador en DIPs.
pub const KNOB_DIAMETER: f32 = 14.0;
/// Radio de agarre alrededor de cada tirador en DIPs.
pub const GRAB_HALF: f32 = 16.0;
/// Margen interior horizontal de la tarjeta hasta la pista.
pub const TRACK_PAD_H: f32 = 12.0;
/// Margen interior vertical de la tarjeta hasta la pista.
pub const TRACK_PAD_V: f32 = 18.0;

/// Tirador de inicio o fin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

/// Estado del rango seleccionado y del arrastre en curso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeRangeState {
    pub duration_ms: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub active: Handle,
    /// Tirador que se está arrastrando mientras el botón izquierdo sigue pulsado.
    pub drag: Option<Handle>,
}

impl TimeRangeState {
    /// Crea el estado normalizando el rango inicial: `None`, `end == 0` o `end > duración`
    /// equivalen a terminar en la duración; el rango siempre deja al menos [`MIN_RANGE_MS`].
    pub fn new(duration_ms: u64, initial: Option<(u64, u64)>) -> Self {
        let duration = duration_ms.max(1);
        let gap = MIN_RANGE_MS.min(duration);
        let (mut start, mut end) = match initial {
            Some((start, end)) => (
                start.min(duration),
                if end == 0 || end > duration {
                    duration
                } else {
                    end
                },
            ),
            None => (0, duration),
        };
        if end < gap {
            end = gap;
        }
        if start > end - gap {
            start = end - gap;
        }
        Self {
            duration_ms: duration,
            start_ms: start,
            end_ms: end,
            active: Handle::Start,
            drag: None,
        }
    }

    /// Milisegundos seleccionados.
    pub fn selected_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }

    /// Mueve un tirador limitándolo a la duración y a la separación mínima.
    pub fn move_handle(&mut self, handle: Handle, ms: u64) -> bool {
        let gap = MIN_RANGE_MS.min(self.duration_ms);
        let (start, end) = match handle {
            Handle::Start => {
                let max_start = self.end_ms.saturating_sub(gap);
                (ms.min(self.duration_ms).min(max_start), self.end_ms)
            }
            Handle::End => {
                let min_end = self.start_ms.saturating_add(gap).min(self.duration_ms);
                (self.start_ms, ms.min(self.duration_ms).max(min_end))
            }
        };
        let changed = start != self.start_ms || end != self.end_ms;
        self.start_ms = start;
        self.end_ms = end;
        changed
    }

    /// Suma `delta_ms` (positivo o negativo) al tirador indicado.
    pub fn nudge(&mut self, handle: Handle, delta_ms: i64) -> bool {
        let current = match handle {
            Handle::Start => self.start_ms,
            Handle::End => self.end_ms,
        };
        let target = (current as i64).saturating_add(delta_ms).max(0) as u64;
        self.move_handle(handle, target)
    }

    /// Selecciona el rango completo `[0, duración]`.
    pub fn set_full(&mut self) -> bool {
        let changed = self.start_ms != 0 || self.end_ms != self.duration_ms;
        self.start_ms = 0;
        self.end_ms = self.duration_ms;
        changed
    }

    /// Clic en la pista: si toca un tirador lo activa y prepara su arrastre; si no,
    /// coloca el tirador activo en la posición pulsada y lo deja listo para arrastrar.
    pub fn press(&mut self, x: f32, track: Rect) -> bool {
        if track.w <= 0.0 {
            return false;
        }
        let xs = self.x_at_ms(self.start_ms, track);
        let xe = self.x_at_ms(self.end_ms, track);
        let ds = (x - xs).abs();
        let de = (x - xe).abs();
        if ds <= GRAB_HALF || de <= GRAB_HALF {
            let hit = if ds <= de { Handle::Start } else { Handle::End };
            let changed = self.active != hit;
            self.active = hit;
            self.drag = Some(hit);
            return changed;
        }
        self.drag = Some(self.active);
        let ms = self.ms_at_x(x, track);
        self.move_handle(self.active, ms)
    }

    /// Movimiento del puntero durante un arrastre. Sin botón pulsado termina el arrastre.
    pub fn drag_to(&mut self, x: f32, held: bool, track: Rect) -> bool {
        let Some(handle) = self.drag else {
            return false;
        };
        if !held {
            self.drag = None;
            return true;
        }
        let ms = self.ms_at_x(x, track);
        self.move_handle(handle, ms)
    }

    /// Cancela el arrastre en curso (p. ej. al pulsar fuera de la línea de tiempo).
    pub fn release(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// Teclado: flechas mueven 0,1 s (Mayús: 1 s); Inicio y Fin llevan el tirador activo
    /// a su límite inferior o superior.
    pub fn key(&mut self, vk: u32, shift: bool) -> bool {
        let step = if shift { 1000 } else { 100 };
        let gap = MIN_RANGE_MS.min(self.duration_ms);
        match vk {
            VK_LEFT => self.nudge(self.active, -step),
            VK_RIGHT => self.nudge(self.active, step),
            VK_HOME => match self.active {
                Handle::Start => self.move_handle(Handle::Start, 0),
                Handle::End => {
                    let target = self.start_ms.saturating_add(gap);
                    self.move_handle(Handle::End, target)
                }
            },
            VK_END => match self.active {
                Handle::Start => {
                    let target = self.end_ms.saturating_sub(gap);
                    self.move_handle(Handle::Start, target)
                }
                Handle::End => self.move_handle(Handle::End, self.duration_ms),
            },
            _ => false,
        }
    }

    /// Milisegundos que corresponden a una coordenada `x` de la pista (sujeta a la pista).
    pub fn ms_at_x(&self, x: f32, track: Rect) -> u64 {
        if track.w <= 0.0 || !x.is_finite() || self.duration_ms == 0 {
            return 0;
        }
        let t = f64::from((x - track.x) / track.w).clamp(0.0, 1.0);
        (t * self.duration_ms as f64).round() as u64
    }

    /// Coordenada `x` de la pista para un tiempo en milisegundos.
    pub fn x_at_ms(&self, ms: u64, track: Rect) -> f32 {
        if self.duration_ms == 0 {
            return track.x;
        }
        let t = ms.min(self.duration_ms) as f64 / self.duration_ms as f64;
        track.x + (t as f32) * track.w
    }

    /// Valores que se aplican al formulario.
    pub fn values(&self) -> PreviewValues {
        PreviewValues::TimeRange {
            start_ms: self.start_ms,
            end_ms: self.end_ms,
        }
    }
}

/// Rectángulo interior de la pista dentro de la tarjeta de la línea de tiempo.
pub fn track_rect(card: Rect) -> Rect {
    Rect::new(
        card.x + TRACK_PAD_H,
        card.y + TRACK_PAD_V,
        (card.w - TRACK_PAD_H * 2.0).max(0.0),
        (card.h - TRACK_PAD_V * 2.0).max(0.0),
    )
}

/// Dibuja la tarjeta de la línea de tiempo y registra [`TIMELINE_ID`] sobre ella cuando es
/// editable. `draw_bg` pinta el fondo de la pista (fotogramas o forma de onda) ya recortado.
/// `playhead_ms` (en milisegundos del archivo) dibuja la cabeza de reproducción sobre la pista.
#[allow(clippy::too_many_arguments)]
pub fn draw_timeline(
    painter: &mut Painter<'_>,
    theme: &Theme,
    card: Rect,
    state: &TimeRangeState,
    editable: bool,
    playhead_ms: Option<u64>,
    hovered: bool,
    draw_bg: impl FnOnce(&mut Painter<'_>, Rect) -> dux_ui::Result<()>,
) -> dux_ui::Result<()> {
    if card.w < 24.0 || card.h < 24.0 {
        return Ok(());
    }
    painter.rounded_rect(card, 14.0, theme.glass)?;
    let border = if hovered { theme.border } else { theme.line };
    painter.round_rect_stroke(card, 14.0, 1.0, border)?;
    let track = track_rect(card);
    if track.w <= 0.0 || track.h <= 0.0 {
        return Ok(());
    }
    painter.rounded_rect(track, 10.0, theme.track)?;
    let xs = state.x_at_ms(state.start_ms, track);
    let xe = state.x_at_ms(state.end_ms, track);
    painter.push_clip(track);
    draw_bg(painter, track)?;
    if editable {
        // Oscurece lo que queda fuera del rango seleccionado y tiñe el tramo elegido.
        let scrim = theme.window.with_alpha(150);
        if xs > track.x {
            painter.rounded_rect(
                Rect::new(track.x, track.y, xs - track.x, track.h),
                0.0,
                scrim,
            )?;
        }
        if xe < track.x + track.w {
            painter.rounded_rect(
                Rect::new(xe, track.y, track.x + track.w - xe, track.h),
                0.0,
                scrim,
            )?;
        }
        if xe > xs {
            painter.rounded_rect(
                Rect::new(xs, track.y, xe - xs, track.h),
                0.0,
                theme.load.with_alpha(28),
            )?;
        }
    }
    painter.pop_clip();

    if editable {
        for (handle, x) in [(Handle::Start, xs), (Handle::End, xe)] {
            let active = state.active == handle;
            let bar = Rect::new(x - HANDLE_W / 2.0, track.y - 8.0, HANDLE_W, track.h + 16.0);
            // Halo oscuro para que el tirador se lea sobre fondos claros u oscuros.
            painter.rounded_rect(
                Rect::new(bar.x - 1.0, bar.y - 1.0, bar.w + 2.0, bar.h + 2.0),
                5.0,
                Rgba(0, 0, 0, 110),
            )?;
            painter.rounded_rect(bar, 4.0, theme.accent)?;
            let knob_center = (x, track.y + track.h / 2.0);
            let radius = KNOB_DIAMETER / 2.0;
            painter.rounded_rect(
                Rect::new(
                    knob_center.0 - radius - 2.5,
                    knob_center.1 - radius - 2.5,
                    KNOB_DIAMETER + 5.0,
                    KNOB_DIAMETER + 5.0,
                ),
                radius + 2.5,
                Rgba(0, 0, 0, 120),
            )?;
            painter.rounded_rect(
                Rect::new(
                    knob_center.0 - radius,
                    knob_center.1 - radius,
                    KNOB_DIAMETER,
                    KNOB_DIAMETER,
                ),
                radius,
                theme.accent,
            )?;
            painter.round_rect_stroke(
                Rect::new(
                    knob_center.0 - radius,
                    knob_center.1 - radius,
                    KNOB_DIAMETER,
                    KNOB_DIAMETER,
                ),
                radius,
                1.5,
                theme.on_accent.with_alpha(200),
            )?;
            for dx in [-1.8_f32, 1.8_f32] {
                painter.rounded_rect(
                    Rect::new(knob_center.0 + dx - 0.75, knob_center.1 - 4.0, 1.5, 8.0),
                    0.75,
                    theme.on_accent.with_alpha(190),
                )?;
            }
            if active {
                painter.round_rect_stroke(
                    Rect::new(
                        knob_center.0 - radius - 4.0,
                        knob_center.1 - radius - 4.0,
                        KNOB_DIAMETER + 8.0,
                        KNOB_DIAMETER + 8.0,
                    ),
                    radius + 4.0,
                    2.0,
                    theme.load,
                )?;
            }
        }
        painter.region(TIMELINE_ID, card);
    }

    // Cabeza de reproducción: línea vertical y remate circular arriba, sobre la pista.
    if let Some(ms) = playhead_ms {
        let x = state.x_at_ms(ms.min(state.duration_ms), track);
        painter.push_clip(card);
        painter.rounded_rect(
            Rect::new(x - 2.0, track.y - 5.0, 4.0, track.h + 10.0),
            2.0,
            Rgba(0, 0, 0, 130),
        )?;
        painter.rounded_rect(
            Rect::new(x - 1.0, track.y - 4.0, 2.0, track.h + 8.0),
            1.0,
            theme.text,
        )?;
        painter.rounded_rect(
            Rect::new(x - 6.0, track.y - 8.5, 12.0, 12.0),
            5.0,
            Rgba(0, 0, 0, 130),
        )?;
        painter.rounded_rect(Rect::new(x - 4.5, track.y - 7.0, 9.0, 9.0), 4.5, theme.text)?;
        painter.pop_clip();
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/timeline_tests.rs"]
mod tests;

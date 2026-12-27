//! Widget común de línea de tiempo con rango `[0, duración]` y tiradores de inicio y fin.

use dux_ui::form::{VK_END, VK_HOME, VK_LEFT, VK_RIGHT};
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::{Rgba, Theme};

use crate::PreviewValues;
use crate::common::format_time_ms;

/// Región de la tarjeta de la línea de tiempo (clic y arrastre).
pub const TIMELINE_ID: &str = "preview.timeline";
/// Duración mínima de la selección en milisegundos.
pub const MIN_RANGE_MS: u64 = 50;
/// Ancho de cada tirador en DIPs.
pub const HANDLE_W: f32 = 14.0;
/// Diámetro del pomo de agarre de referencia en DIPs (se conserva para métricas).
pub const KNOB_DIAMETER: f32 = 14.0;
/// Radio de agarre alrededor de cada tirador en DIPs.
pub const GRAB_HALF: f32 = 16.0;
/// Margen interior horizontal de la tarjeta hasta la pista.
pub const TRACK_PAD_H: f32 = 14.0;
/// Margen superior de la tarjeta hasta la banda de la regla.
pub const RULER_TOP: f32 = 8.0;
/// Alto de la banda de la regla donde se explora el fotograma.
pub const RULER_H: f32 = 22.0;
/// Separación entre la regla y la pista.
pub const RULER_GAP: f32 = 4.0;
/// Margen inferior de la tarjeta bajo la pista.
pub const TRACK_BOTTOM: f32 = 12.0;
/// Alto reservado sobre la pista (regla incluida).
pub const TRACK_TOP_OFFSET: f32 = RULER_TOP + RULER_H + RULER_GAP;

/// Tirador de inicio o fin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

/// Desplazamiento en curso de la selección completa (conserva la duración).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeDrag {
    /// Milisegundo bajo el puntero al pulsar.
    pub anchor_ms: u64,
    /// Inicio del rango al pulsar.
    pub origin_start: u64,
    /// Fin del rango al pulsar.
    pub origin_end: u64,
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
    /// Arrastre de la selección completa desde su interior.
    pub range_drag: Option<RangeDrag>,
    /// Tirador bajo el puntero (solo resaltado visual).
    pub hover_handle: Option<Handle>,
    /// El puntero está dentro de la selección y puede arrastrarla.
    pub hover_range: bool,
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
            range_drag: None,
            hover_handle: None,
            hover_range: false,
        }
    }

    /// Milisegundos seleccionados.
    pub fn selected_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }

    /// `true` si la selección cubre todo el archivo.
    pub fn is_full(&self) -> bool {
        self.start_ms == 0 && self.end_ms == self.duration_ms
    }

    /// Tirador bajo la coordenada `x` (dentro de [`GRAB_HALF`] DIP), si lo hay.
    pub fn handle_at(&self, x: f32, track: Rect) -> Option<Handle> {
        if track.w <= 0.0 || !x.is_finite() {
            return None;
        }
        let ds = (x - self.x_at_ms(self.start_ms, track)).abs();
        let de = (x - self.x_at_ms(self.end_ms, track)).abs();
        match (ds <= GRAB_HALF, de <= GRAB_HALF) {
            (true, true) => Some(if ds <= de { Handle::Start } else { Handle::End }),
            (true, false) => Some(Handle::Start),
            (false, true) => Some(Handle::End),
            (false, false) => None,
        }
    }

    /// `true` si `x` cae estrictamente dentro de la selección.
    pub fn inside_selection(&self, x: f32, track: Rect) -> bool {
        if track.w <= 0.0 || !x.is_finite() {
            return false;
        }
        let xs = self.x_at_ms(self.start_ms, track);
        let xe = self.x_at_ms(self.end_ms, track);
        x > xs && x < xe
    }

    /// Actualiza el resaltado por hover (tirador o interior de la selección).
    pub fn update_hover(&mut self, x: f32, track: Rect) -> bool {
        let handle = self.handle_at(x, track);
        let range = handle.is_none() && !self.is_full() && self.inside_selection(x, track);
        if self.hover_handle == handle && self.hover_range == range {
            return false;
        }
        self.hover_handle = handle;
        self.hover_range = range;
        true
    }

    /// Limpia el resaltado por hover (p. ej. al salir de la línea de tiempo).
    pub fn clear_hover(&mut self) -> bool {
        let changed = self.hover_handle.is_some() || self.hover_range;
        self.hover_handle = None;
        self.hover_range = false;
        changed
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
        self.range_drag = None;
        changed
    }

    /// Clic en la pista: si toca un tirador lo activa y prepara su arrastre; si cae
    /// dentro de una selección parcial, prepara el desplazamiento del rango completo
    /// conservando su duración; si no, coloca el tirador activo en la posición pulsada.
    /// Con la selección completa (todo el archivo) siempre se coloca el tirador activo.
    pub fn press(&mut self, x: f32, track: Rect) -> bool {
        if track.w <= 0.0 || !x.is_finite() {
            return false;
        }
        if let Some(hit) = self.handle_at(x, track) {
            self.active = hit;
            self.drag = Some(hit);
            self.range_drag = None;
            self.hover_handle = Some(hit);
            self.hover_range = false;
            return true;
        }
        if !self.is_full() && self.inside_selection(x, track) {
            self.drag = None;
            self.range_drag = Some(RangeDrag {
                anchor_ms: self.ms_at_x(x, track),
                origin_start: self.start_ms,
                origin_end: self.end_ms,
            });
            self.hover_range = true;
            self.hover_handle = None;
            return true;
        }
        self.range_drag = None;
        self.drag = Some(self.active);
        let ms = self.ms_at_x(x, track);
        self.move_handle(self.active, ms);
        true
    }

    /// Movimiento del puntero durante un arrastre. Sin botón pulsado termina el arrastre.
    pub fn drag_to(&mut self, x: f32, held: bool, track: Rect) -> bool {
        if let Some(range) = self.range_drag {
            if !held {
                self.range_drag = None;
                return true;
            }
            if !x.is_finite() || track.w <= 0.0 {
                return false;
            }
            let len = range.origin_end.saturating_sub(range.origin_start);
            let max_start = self.duration_ms.saturating_sub(len);
            let delta = self.ms_at_x(x, track) as i64 - range.anchor_ms as i64;
            let start = (range.origin_start as i64 + delta).clamp(0, max_start as i64) as u64;
            let end = start.saturating_add(len).min(self.duration_ms);
            let changed = start != self.start_ms || end != self.end_ms;
            self.start_ms = start;
            self.end_ms = end;
            return changed;
        }
        let Some(handle) = self.drag else {
            return false;
        };
        if !held {
            self.drag = None;
            return true;
        }
        if !x.is_finite() || track.w <= 0.0 {
            return false;
        }
        let ms = self.ms_at_x(x, track);
        self.move_handle(handle, ms)
    }

    /// Cancela el arrastre en curso (p. ej. al pulsar fuera de la línea de tiempo).
    pub fn release(&mut self) -> bool {
        let had_handle = self.drag.take().is_some();
        let had_range = self.range_drag.take().is_some();
        had_handle || had_range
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
        card.y + TRACK_TOP_OFFSET,
        (card.w - TRACK_PAD_H * 2.0).max(0.0),
        (card.h - TRACK_TOP_OFFSET - TRACK_BOTTOM).max(0.0),
    )
}

/// Banda superior de la tarjeta donde se explora el fotograma (regla de scrub).
pub fn scrub_rect(card: Rect) -> Rect {
    Rect::new(
        card.x + TRACK_PAD_H,
        card.y + 2.0,
        (card.w - TRACK_PAD_H * 2.0).max(0.0),
        (TRACK_TOP_OFFSET - 10.0).max(0.0),
    )
}

/// Dibuja la tarjeta de la línea de tiempo y registra [`TIMELINE_ID`] sobre ella cuando es
/// editable. `draw_bg` pinta el fondo de la pista (fotogramas o forma de onda) ya recortado.
/// `playhead_ms` (en milisegundos del archivo) dibuja la cabeza de reproducción o de scrub.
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
    painter.rounded_rect(card, 16.0, theme.glass)?;
    let border = if hovered {
        theme.load.with_alpha(110)
    } else {
        theme.line
    };
    painter.round_rect_stroke(card, 16.0, 1.0, border)?;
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
        let scrim = theme.window.with_alpha(156);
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
            let selection = Rect::new(xs, track.y, xe - xs, track.h);
            painter.rounded_rect(selection, 8.0, theme.load.with_alpha(24))?;
            let width = if state.hover_range || state.range_drag.is_some() {
                2.5
            } else {
                2.0
            };
            painter.round_rect_stroke(selection, 8.0, width, theme.load)?;
        }
    }
    painter.pop_clip();

    if editable {
        // Regla superior: marcas tenues que invitan a explorar el fotograma.
        let divisions = ((track.w / 96.0).floor() as usize).clamp(3, 8);
        let tick = theme.muted_faint.with_alpha(105);
        for index in 0..=divisions {
            let x = track.x + track.w * index as f32 / divisions as f32;
            let h = if index % 2 == 0 { 7.0 } else { 4.0 };
            painter.rounded_rect(
                Rect::new(x - 0.5, track.y - 10.0 - h + 4.0, 1.0, h),
                0.5,
                tick,
            )?;
        }
        // Indicador de «arrastrar para mover» dentro de la selección.
        let grip_visible =
            (state.hover_range || state.range_drag.is_some()) && !state.is_full() && xe - xs > 48.0;
        if grip_visible {
            let w = 38.0_f32.min(xe - xs - 16.0).max(24.0);
            let grip = Rect::new((xs + xe) / 2.0 - w / 2.0, track.y + 6.0, w, 18.0);
            painter.rounded_rect(grip, 9.0, theme.card.with_alpha(215))?;
            painter.round_rect_stroke(grip, 9.0, 1.0, theme.load.with_alpha(170))?;
            let glyph_color = theme.text;
            painter.icon(
                "\u{E76B}",
                Rect::new(grip.x + 3.0, grip.y, 14.0, grip.h),
                9.0,
                glyph_color,
                Align::Center,
            )?;
            painter.icon(
                "\u{E76C}",
                Rect::new(grip.x + grip.w - 17.0, grip.y, 14.0, grip.h),
                9.0,
                glyph_color,
                Align::Center,
            )?;
        }
    }

    // Cabeza de reproducción/scrub: remate en la regla y línea vertical sobre la pista.
    if let Some(ms) = playhead_ms {
        let x = state.x_at_ms(ms.min(state.duration_ms), track);
        painter.push_clip(card);
        let halo = Rgba(0, 0, 0, 135);
        painter.rounded_rect(
            Rect::new(x - 2.0, track.y - 6.0, 4.0, track.h + 12.0),
            2.0,
            halo,
        )?;
        painter.rounded_rect(
            Rect::new(x - 1.0, track.y - 5.0, 2.0, track.h + 10.0),
            1.0,
            theme.text,
        )?;
        let cap_y = (track.y - 23.0).max(card.y + 5.0);
        painter.rounded_rect(Rect::new(x - 6.0, cap_y - 1.0, 12.0, 12.0), 4.0, halo)?;
        painter.rounded_rect(Rect::new(x - 4.5, cap_y + 0.5, 9.0, 9.0), 3.5, theme.text)?;
        painter.pop_clip();
    }

    if editable {
        let handle_halo = if theme.is_light {
            Rgba(255, 255, 255, 205)
        } else {
            Rgba(0, 0, 0, 140)
        };
        for (handle, x) in [(Handle::Start, xs), (Handle::End, xe)] {
            let active = state.active == handle;
            let hovered_handle = state.hover_handle == Some(handle);
            let dragging_handle = state.drag == Some(handle);
            let bar = Rect::new(x - HANDLE_W / 2.0, track.y - 7.0, HANDLE_W, track.h + 14.0);
            painter.rounded_rect(
                Rect::new(bar.x - 1.5, bar.y - 1.5, bar.w + 3.0, bar.h + 3.0),
                7.5,
                handle_halo,
            )?;
            painter.rounded_rect(bar, 6.0, theme.accent)?;
            // Agarre: tres muescas horizontales centradas en el asa.
            let center_y = bar.y + bar.h / 2.0;
            let grip = theme.on_accent.with_alpha(210);
            let grip_w = KNOB_DIAMETER / 2.0;
            for offset in [-4.5_f32, 0.0, 4.5_f32] {
                painter.rounded_rect(
                    Rect::new(x - grip_w / 2.0, center_y + offset - 0.75, grip_w, 1.5),
                    0.75,
                    grip,
                )?;
            }
            if dragging_handle || hovered_handle || active {
                let ring = Rect::new(bar.x - 2.5, bar.y - 2.5, bar.w + 5.0, bar.h + 5.0);
                let color = if dragging_handle || hovered_handle {
                    theme.load
                } else {
                    theme.load.with_alpha(165)
                };
                painter.round_rect_stroke(
                    ring,
                    8.5,
                    if dragging_handle { 2.5 } else { 1.5 },
                    color,
                )?;
            }
        }

        // Etiqueta flotante con el tiempo: tirador arrastrado, rango en movimiento,
        // tirador bajo el puntero o, en reposo, el tirador activo.
        let pill_bg = theme.load;
        let pill_ink = theme.load.readable_ink();
        if state.range_drag.is_some() {
            let text = format!(
                "{} – {}",
                format_time_ms(state.start_ms),
                format_time_ms(state.end_ms)
            );
            let max_w = (track.w - 8.0).max(40.0);
            let text = fit_pill_text(painter, &text, max_w - 16.0, 10.5);
            let w = (painter.measure_text_mono(&text, 10.5, 600) + 16.0).min(max_w);
            let center = (xs + xe) / 2.0;
            let x = (center - w / 2.0).clamp(track.x + 4.0, track.x + track.w - 4.0 - w);
            let pill = Rect::new(x, card.y + 4.0, w, 20.0);
            painter.rounded_rect(pill, 10.0, pill_bg)?;
            painter.text(
                &text,
                pill,
                TextStyle::new(10.5, 600, pill_ink, Align::Center).with_mono(),
            )?;
        } else {
            let focus = state.drag.or(state.hover_handle).unwrap_or(state.active);
            let (time, x, align_end) = match focus {
                Handle::Start => (state.start_ms, xs, false),
                Handle::End => (state.end_ms, xe, true),
            };
            let text = format_time_ms(time);
            let w = painter.measure_text_mono(&text, 10.5, 600) + 16.0;
            let max_x = track.x + track.w - 4.0 - w;
            let raw_x = if align_end { x - 12.0 - w } else { x + 12.0 };
            let px = raw_x.clamp(track.x + 4.0, max_x.max(track.x + 4.0));
            let py = track.y + 7.0;
            let pill = Rect::new(px, py, w, 20.0);
            let halo = if theme.is_light {
                Rgba(255, 255, 255, 180)
            } else {
                Rgba(0, 0, 0, 140)
            };
            painter.rounded_rect(
                Rect::new(pill.x - 1.0, pill.y - 1.0, pill.w + 2.0, pill.h + 2.0),
                11.0,
                halo,
            )?;
            painter.rounded_rect(pill, 10.0, pill_bg)?;
            painter.text(
                &text,
                pill,
                TextStyle::new(10.5, 600, pill_ink, Align::Center).with_mono(),
            )?;
        }
        painter.region(TIMELINE_ID, card);
    }
    Ok(())
}

/// Recorta el texto de la etiqueta flotante si no cabe en el ancho disponible.
fn fit_pill_text(painter: &Painter<'_>, text: &str, max_width: f32, size: f32) -> String {
    if painter.measure_text_mono(text, size, 600) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text_mono(&candidate, size, 600) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut result: String = chars[..lo].iter().collect();
    result.push('…');
    result
}

#[cfg(test)]
#[path = "../tests/unit/timeline_tests.rs"]
mod tests;

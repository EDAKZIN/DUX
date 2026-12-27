//! Curvas y estado de animaciones breves de la interfaz.
//!
//! Las vistas no guardan relojes propios: la app impulsa un único tick mientras
//! `Anim` no haya terminado y las capturas usan valores ya asentados.

use std::time::Instant;

/// Cadencia del tick de animación (unos 60 fotogramas por segundo).
pub const TICK_MS: u32 = 16;
/// Duración del resaltado de hover al entrar o salir.
pub const HOVER_MS: u32 = 140;
/// Duración de la entrada de contenido al cambiar de apartado o sección.
pub const CONTENT_MS: u32 = 180;
/// Constante de tiempo del scroll suave con rueda.
pub const SCROLL_TAU_MS: f32 = 70.0;
/// Deslizamiento vertical de entrada del contenido.
pub const SLIDE_DIP: f32 = 6.0;

/// Curva ease-out cúbica para un progreso 0..=1.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    1.0 - (1.0 - t).powi(3)
}

/// Curva suave de entrada y salida para un progreso 0..=1.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Respuesta de un resorte crítico normalizada a 0..=1: arranca y frena suave,
/// sin rebote y sin saltos en los extremos.
pub fn ease_out_soft(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    const W: f32 = 7.0;
    let raw = 1.0 - (1.0 + W * t) * (-W * t).exp();
    let end = 1.0 - (1.0 + W) * (-W).exp();
    raw / end
}

/// Progreso 0..=1 de una animación de `duration_ms` iniciada en `start`.
pub fn progress(start: Instant, now: Instant, duration_ms: u32) -> f32 {
    if duration_ms == 0 {
        return 1.0;
    }
    let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
    (elapsed / duration_ms as f32).clamp(0.0, 1.0)
}

/// Interpolación de 0 a 1 con `ease_out_soft` para un tiempo transcurrido.
pub fn soft_progress(start: Instant, now: Instant, duration_ms: u32) -> f32 {
    ease_out_soft(progress(start, now, duration_ms))
}

/// Interpolación exponencial de `current` hacia `target` en `dt_ms`, con constante
/// `tau_ms`. Un `dt_ms` no positivo no mueve el valor.
pub fn approach(current: f32, target: f32, dt_ms: f32, tau_ms: f32) -> f32 {
    if !current.is_finite() || !target.is_finite() || !dt_ms.is_finite() || dt_ms <= 0.0 {
        return current;
    }
    let tau = if tau_ms.is_finite() && tau_ms > 0.0 {
        tau_ms
    } else {
        1.0
    };
    let alpha = 1.0 - (-dt_ms / tau).exp();
    current + (target - current) * alpha
}

/// Transición de un valor escalar acotado entre `from` y `to` con ease-out cúbico.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    duration_ms: u32,
}

impl Anim {
    /// Animación ya terminada en `value`.
    pub fn settled(value: f32) -> Self {
        let value = if value.is_finite() { value } else { 0.0 };
        Self {
            from: value,
            to: value,
            start: Instant::now(),
            duration_ms: 0,
        }
    }

    /// Animación de `from` a `to` que empieza en `now`.
    pub fn new(now: Instant, from: f32, to: f32, duration_ms: u32) -> Self {
        let from = if from.is_finite() {
            from
        } else if to.is_finite() {
            to
        } else {
            0.0
        };
        let to = if to.is_finite() { to } else { from };
        if (to - from).abs() <= f32::EPSILON || duration_ms == 0 {
            return Self::settled(to);
        }
        Self {
            from,
            to,
            start: now,
            duration_ms,
        }
    }

    /// Destino de la animación.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// Valor actual en `now`; fuera de rango del reloj queda en los extremos.
    pub fn value(&self, now: Instant) -> f32 {
        let t = ease_out_cubic(progress(self.start, now, self.duration_ms));
        self.from + (self.to - self.from) * t
    }

    /// `true` cuando la animación ya alcanzó su destino.
    pub fn finished(&self, now: Instant) -> bool {
        progress(self.start, now, self.duration_ms) >= 1.0
    }

    /// Cambia el destino conservando el valor actual como punto de partida.
    /// Si el destino no cambia no reinicia la animación.
    pub fn retarget(&mut self, now: Instant, to: f32, duration_ms: u32) {
        if !to.is_finite() || (to - self.to).abs() <= f32::EPSILON {
            return;
        }
        let current = self.value(now);
        *self = if (to - current).abs() <= 0.001 {
            Self::settled(to)
        } else {
            Self::new(now, current, to, duration_ms)
        };
    }
}

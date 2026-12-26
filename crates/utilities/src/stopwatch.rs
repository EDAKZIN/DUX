//! Cronómetro con vueltas: iniciar, pausar, reanudar y reiniciar sin persistencia.

use std::time::{Duration, Instant};

/// Vuelta registrada: tiempo total acumulado y diferencia con la vuelta anterior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lap {
    pub total_ms: u64,
    pub split_ms: u64,
}

/// Cronómetro monotónico basado en `Instant`.
#[derive(Debug)]
pub struct Stopwatch {
    running: bool,
    started: Option<Instant>,
    accumulated: Duration,
    laps: Vec<Lap>,
}

impl Default for Stopwatch {
    fn default() -> Self {
        Self::new()
    }
}

impl Stopwatch {
    pub fn new() -> Self {
        Self {
            running: false,
            started: None,
            accumulated: Duration::ZERO,
            laps: Vec::new(),
        }
    }

    /// Arranca o reanuda si está detenido.
    pub fn start(&mut self) {
        if !self.running {
            self.running = true;
            self.started = Some(Instant::now());
        }
    }

    /// Pausa y acumula el tiempo transcurrido.
    pub fn pause(&mut self) {
        if self.running {
            if let Some(started) = self.started.take() {
                self.accumulated += started.elapsed();
            }
            self.running = false;
        }
    }

    /// Alterna entre marcha y pausa.
    pub fn toggle(&mut self) {
        if self.running {
            self.pause();
        } else {
            self.start();
        }
    }

    /// Detiene y pone a cero el tiempo y las vueltas.
    pub fn reset(&mut self) {
        self.running = false;
        self.started = None;
        self.accumulated = Duration::ZERO;
        self.laps.clear();
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Tiempo transcurrido en milisegundos.
    pub fn elapsed_ms(&self) -> u64 {
        let mut total = self.accumulated;
        if self.running
            && let Some(started) = self.started
        {
            total += started.elapsed();
        }
        total.as_millis().min(u64::MAX as u128) as u64
    }

    /// Registra una vuelta si hay tiempo transcurrido; devuelve la vuelta creada.
    pub fn lap(&mut self) -> Option<Lap> {
        let total_ms = self.elapsed_ms();
        if total_ms == 0 {
            return None;
        }
        let previous = self.laps.last().map(|lap| lap.total_ms).unwrap_or(0);
        let lap = Lap {
            total_ms,
            split_ms: total_ms.saturating_sub(previous),
        };
        self.laps.push(lap);
        Some(lap)
    }

    pub fn laps(&self) -> &[Lap] {
        &self.laps
    }

    pub fn has_progress(&self) -> bool {
        self.elapsed_ms() > 0 || !self.laps.is_empty()
    }
}

/// Formatea milisegundos como `MM:SS.cc` o `HH:MM:SS.cc` a partir de una hora.
pub fn format_stopwatch(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms / 60_000) % 60;
    let seconds = (ms / 1000) % 60;
    let centis = (ms / 10) % 100;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}.{centis:02}")
    } else {
        format!("{minutes:02}:{seconds:02}.{centis:02}")
    }
}

#[cfg(test)]
#[path = "../tests/unit/stopwatch_tests.rs"]
mod tests;

//! Servicio de seguimiento: hilo ligero que muestrea, acumula y persiste `screentime.json`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate};
use dux_core::storage;

use crate::icons::{AppIcons, icons_cache_path};
use crate::sampler::{Sampler, SystemSampler};
use crate::tracker::{DEFAULT_IDLE_THRESHOLD_SECS, DayUsage, Tracker};

/// Intervalo de muestreo por defecto.
pub const DEFAULT_SAMPLE_INTERVAL: Duration = Duration::from_secs(5);
/// Intervalo de guardado por defecto.
pub const DEFAULT_SAVE_INTERVAL: Duration = Duration::from_secs(60);

struct State {
    tracker: Tracker,
    /// Milisegundos acumulados que aún no llegan a un segundo entero.
    pending_ms: u64,
    /// Fuerza un guardado inmediato en el siguiente ciclo (p. ej. tras `set_enabled`).
    save_now: bool,
}

struct Inner {
    path: PathBuf,
    state: Mutex<State>,
    signal: Mutex<bool>,
    condvar: Condvar,
    stop: AtomicBool,
}

impl Inner {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn notify(&self) {
        let mut flagged = self
            .signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *flagged = true;
        drop(flagged);
        self.condvar.notify_all();
    }

    /// Espera hasta `timeout` o hasta que `notify` despierte al hilo. Consume la señal.
    fn wait(&self, timeout: Duration) {
        let mut flagged = self
            .signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !*flagged && !self.stop.load(Ordering::SeqCst) {
            let (guard, _) = self
                .condvar
                .wait_timeout(flagged, timeout)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            flagged = guard;
        }
        *flagged = false;
    }

    fn snapshot(&self) -> Tracker {
        self.lock_state().tracker.clone()
    }
}

fn save_tracker(path: &Path, tracker: &Tracker) -> bool {
    storage::save(path, tracker).is_ok()
}

fn worker(
    inner: Arc<Inner>,
    sampler: Box<dyn Sampler>,
    sample_interval: Duration,
    save_interval: Duration,
    idle_threshold: u64,
) {
    let mut last_tick = Instant::now();
    let mut next_sample = last_tick + sample_interval;
    let mut next_save = last_tick + save_interval;
    loop {
        if inner.stop.load(Ordering::SeqCst) {
            break;
        }
        let now = Instant::now();
        let (enabled, save_now) = {
            let state = inner.lock_state();
            (state.tracker.enabled(), state.save_now)
        };
        if save_now || (enabled && now >= next_save) {
            let tracker = inner.snapshot();
            save_tracker(&inner.path, &tracker);
            inner.lock_state().save_now = false;
            next_save = now + save_interval;
        }
        if !enabled {
            // Desactivado: duerme sin muestrear hasta que lo activen o lo detengan.
            inner.wait(Duration::from_secs(3600));
            // Al salir (o reactivar) se reinicia el reloj para no contar el tiempo inactivo.
            last_tick = Instant::now();
            next_sample = last_tick + sample_interval;
            continue;
        }
        if now >= next_sample {
            let sample = sampler.sample();
            let elapsed = now.saturating_duration_since(last_tick);
            last_tick = now;
            next_sample = now + sample_interval;
            let mut state = inner.lock_state();
            state.pending_ms = state
                .pending_ms
                .saturating_add(elapsed.as_millis().min(u64::MAX as u128) as u64);
            let whole_secs = state.pending_ms / 1000;
            state.pending_ms %= 1000;
            if whole_secs > 0 {
                let local_now = Local::now().naive_local();
                // Si algo mantiene la pantalla encendida (vídeo, juego, llamada), el
                // intervalo cuenta como presencia aunque no haya entrada reciente.
                let idle_secs = if sample.display_required {
                    0
                } else {
                    sample.idle_secs
                };
                state.tracker.record(
                    local_now,
                    sample.app.as_deref(),
                    &sample.background,
                    whole_secs,
                    idle_secs,
                    idle_threshold,
                );
            }
        }
        let now = Instant::now();
        let next_wake = if enabled {
            next_sample.min(next_save)
        } else {
            now + Duration::from_secs(3600)
        };
        inner.wait(next_wake.saturating_duration_since(now));
    }
    // Guardado final al detenerse.
    let tracker = inner.snapshot();
    save_tracker(&inner.path, &tracker);
}

/// Servicio de tiempo de pantalla. Carga `screentime.json` al crearse, muestrea en un hilo
/// propio cada `sample_interval` y guarda cada `save_interval` y al detenerse.
pub struct ScreenTimeService {
    inner: Arc<Inner>,
    sampler: Mutex<Option<Box<dyn Sampler>>>,
    handle: Mutex<Option<JoinHandle<()>>>,
    /// Caché de rutas e iconos compartida por las consultas de Ajustes.
    icons: Mutex<AppIcons>,
    sample_interval: Duration,
    save_interval: Duration,
    idle_threshold_secs: u64,
}

impl ScreenTimeService {
    /// Crea el servicio con el sampler real de Windows y los intervalos por defecto.
    pub fn new(path: impl Into<PathBuf>, enabled: bool) -> Self {
        Self::with_sampler(
            path,
            enabled,
            Box::new(SystemSampler),
            DEFAULT_SAMPLE_INTERVAL,
            DEFAULT_SAVE_INTERVAL,
        )
    }

    /// Crea el servicio con un sampler y unos intervalos propios (pruebas o configuraciones).
    pub fn with_sampler(
        path: impl Into<PathBuf>,
        enabled: bool,
        sampler: Box<dyn Sampler>,
        sample_interval: Duration,
        save_interval: Duration,
    ) -> Self {
        let path = path.into();
        let loaded = storage::load_or_recover::<Tracker>(&path);
        let mut tracker = loaded.data;
        tracker.roll_to(Local::now().date_naive());
        tracker.set_enabled(enabled);
        let sample_interval = sample_interval.max(Duration::from_millis(1));
        let save_interval = save_interval.max(Duration::from_millis(1));
        Self {
            inner: Arc::new(Inner {
                path,
                state: Mutex::new(State {
                    tracker,
                    pending_ms: 0,
                    save_now: false,
                }),
                signal: Mutex::new(false),
                condvar: Condvar::new(),
                stop: AtomicBool::new(false),
            }),
            sampler: Mutex::new(Some(sampler)),
            handle: Mutex::new(None),
            icons: Mutex::new(AppIcons::default()),
            sample_interval,
            save_interval,
            idle_threshold_secs: DEFAULT_IDLE_THRESHOLD_SECS,
        }
    }

    /// Lanza el hilo de muestreo; si ya está en marcha no hace nada.
    pub fn start(&self) {
        let mut handle = self
            .handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if handle.is_some() {
            return;
        }
        let Some(sampler) = self
            .sampler
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        else {
            return;
        };
        let inner = Arc::clone(&self.inner);
        let sample_interval = self.sample_interval;
        let save_interval = self.save_interval;
        let idle_threshold = self.idle_threshold_secs;
        let spawned = thread::Builder::new()
            .name("dux-screentime".to_string())
            .spawn(move || {
                worker(
                    inner,
                    sampler,
                    sample_interval,
                    save_interval,
                    idle_threshold,
                )
            });
        if let Ok(join) = spawned {
            *handle = Some(join);
        }
    }

    /// Detiene el hilo ordenadamente (con join) y guarda el estado. Idempotente.
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        self.inner.notify();
        let handle = self
            .handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
        let tracker = self.inner.snapshot();
        save_tracker(&self.inner.path, &tracker);
    }

    pub fn is_running(&self) -> bool {
        self.handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    pub fn set_enabled(&self, enabled: bool) {
        {
            let mut state = self.inner.lock_state();
            if state.tracker.enabled() == enabled {
                return;
            }
            state.tracker.set_enabled(enabled);
            state.save_now = true;
        }
        self.inner.notify();
    }

    pub fn is_enabled(&self) -> bool {
        self.inner.lock_state().tracker.enabled()
    }

    /// Reemplaza la lista de apps ocultas; se normaliza (minúsculas, sin ruta ni `.exe`),
    /// se ordena y se deduplica. Una app oculta no suma tiempo (ni en primer plano ni en
    /// segundo plano) y no aparece en resúmenes ni totales, pero sus datos históricos se
    /// conservan y reaparecen si se vuelve a mostrar. Se persiste en `screentime.json`.
    pub fn set_hidden_apps(&self, apps: Vec<String>) {
        let mut state = self.inner.lock_state();
        let before = state.tracker.hidden_apps().to_vec();
        state.tracker.set_hidden_apps(&apps);
        let changed = state.tracker.hidden_apps() != before.as_slice();
        if changed {
            state.save_now = true;
            drop(state);
            self.inner.notify();
        }
    }

    /// Lista normalizada y ordenada de apps ocultas.
    pub fn hidden_apps(&self) -> Vec<String> {
        self.inner.lock_state().tracker.hidden_apps().to_vec()
    }

    /// Apps con tiempo registrado (incluidas las ocultas), ordenadas por uso total
    /// descendente. Sirve para que Ajustes liste y gestione las apps ocultas.
    pub fn known_apps(&self) -> Vec<String> {
        self.inner.lock_state().tracker.known_apps()
    }

    /// Tiempo total acumulado por app en el día en curso y el historial retenido
    /// (incluye apps ocultas), ordenado de mayor a menor uso.
    pub fn app_totals(&self) -> Vec<(String, u64)> {
        self.inner.lock_state().tracker.app_totals()
    }

    /// Iconos PNG (32 px) de las apps del historial y de las ocultas: `(clave normalizada,
    /// bytes PNG)`. Las apps sin icono conocido se omiten.
    ///
    /// Comparte la caché `screentime_icons.json` (junto a `screentime.json`) con el panel:
    /// bloquea el tracker solo para copiar la lista de apps, escanea procesos como mucho
    /// una vez cada 5 s y reutiliza en memoria los PNG ya extraídos. Pensada para que
    /// Ajustes la consulte al repintar o al cambiar el historial.
    pub fn app_icons(&self) -> Vec<(String, Vec<u8>)> {
        let apps = {
            let state = self.inner.lock_state();
            let mut apps = state.tracker.app_totals();
            for hidden in state.tracker.hidden_apps() {
                if !apps.iter().any(|(app, _)| app == hidden) {
                    apps.push((hidden.clone(), 0));
                }
            }
            apps
        };
        if apps.is_empty() {
            return Vec::new();
        }
        let file = icons_cache_path(&self.inner.path);
        let mut icons = self
            .icons
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        icons.scan(&file, apps.iter().map(|(app, _)| app.as_str()));
        let mut out = Vec::new();
        for (app, _) in &apps {
            if let Some(png) = icons.icon(app) {
                out.push((app.clone(), png.to_vec()));
            }
        }
        out
    }

    /// Resumen del día actual.
    pub fn today(&self) -> DayUsage {
        let now = Local::now().naive_local();
        self.inner.lock_state().tracker.today(now)
    }

    /// Resumen de un día concreto (actual o archivado).
    pub fn summary(&self, day: NaiveDate) -> Option<DayUsage> {
        self.inner.lock_state().tracker.summary(day)
    }

    /// Aplicaciones con más uso de un día.
    pub fn top(&self, day: NaiveDate, n: usize) -> Vec<(String, u64)> {
        self.inner.lock_state().tracker.top(day, n)
    }

    /// Guarda el estado actual en disco de forma atómica.
    pub fn flush(&self) -> Result<(), String> {
        let tracker = self.inner.snapshot();
        storage::save(&self.inner.path, &tracker).map_err(|error| error.to_string())
    }

    /// Ruta del archivo de datos (`screentime.json`); el panel guarda junto a él su
    /// caché de rutas de iconos.
    pub fn data_path(&self) -> &Path {
        &self.inner.path
    }
}

impl Drop for ScreenTimeService {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
#[path = "../tests/unit/service_tests.rs"]
mod tests;

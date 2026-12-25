//! Servicio de seguimiento: hilo ligero que muestrea, acumula y persiste `screentime.json`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate};
use dux_core::storage;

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
                state.tracker.record(
                    local_now,
                    sample.app.as_deref(),
                    whole_secs,
                    sample.idle_secs,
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
}

impl Drop for ScreenTimeService {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sampler::Sample;
    use std::sync::atomic::AtomicU64;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct FakeSampler {
        app: Arc<Mutex<Option<String>>>,
        idle_secs: Arc<AtomicU64>,
    }

    impl FakeSampler {
        fn new(app: &str) -> (Self, Arc<Mutex<Option<String>>>, Arc<AtomicU64>) {
            let app = Arc::new(Mutex::new(Some(app.to_string())));
            let idle_secs = Arc::new(AtomicU64::new(0));
            (
                Self {
                    app: Arc::clone(&app),
                    idle_secs: Arc::clone(&idle_secs),
                },
                app,
                idle_secs,
            )
        }
    }

    impl Sampler for FakeSampler {
        fn sample(&self) -> Sample {
            Sample {
                app: self
                    .app
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone(),
                idle_secs: self.idle_secs.load(Ordering::SeqCst),
            }
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-screentime-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait_for(mut condition: impl FnMut() -> bool, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if condition() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        condition()
    }

    #[test]
    fn muestrea_con_sampler_falso_y_persiste_al_parar() {
        let dir = temp_dir("servicio");
        let path = dir.join("screentime.json");
        let (sampler, _app, idle) = FakeSampler::new("Chrome.exe");
        let service = ScreenTimeService::with_sampler(
            &path,
            true,
            Box::new(sampler),
            Duration::from_millis(20),
            Duration::from_millis(60),
        );
        assert!(service.is_enabled());
        service.start();
        assert!(service.is_running());
        // El servicio solo lanza un hilo.
        service.start();

        let reached = wait_for(
            || service.today().usage.get("chrome").copied().unwrap_or(0) >= 1,
            Duration::from_secs(4),
        );
        assert!(reached, "deberia acumular al menos un segundo de uso");
        assert!(wait_for(|| path.exists(), Duration::from_secs(2)));

        // Mientras el usuario está inactivo no suma a la aplicación.
        idle.store(120, Ordering::SeqCst);
        let before_idle = service.today();
        let idle_reached = wait_for(|| service.today().idle_secs >= 1, Duration::from_secs(4));
        assert!(idle_reached, "deberia acumular tiempo inactivo");
        let after_idle = service.today();
        assert_eq!(
            after_idle.usage.get("chrome"),
            before_idle.usage.get("chrome")
        );

        service.stop();
        assert!(!service.is_running());
        // Idempotente y sin dejar archivo temporal.
        service.stop();
        assert!(!dir.join("screentime.json.tmp").exists());

        let saved: Tracker = storage::load(&path).unwrap().expect("json guardado");
        let today = chrono::Local::now().date_naive();
        let summary = saved.summary(today).expect("resumen de hoy");
        assert!(summary.usage.get("chrome").copied().unwrap_or(0) >= 1);
        assert!(summary.idle_secs >= 1);
        drop(service);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn desactivado_no_muestrea_y_set_enabled_lo_activa() {
        let dir = temp_dir("desactivado");
        let path = dir.join("screentime.json");
        let (sampler, _app, _idle) = FakeSampler::new("Notepad.exe");
        let service = ScreenTimeService::with_sampler(
            &path,
            false,
            Box::new(sampler),
            Duration::from_millis(20),
            Duration::from_millis(50),
        );
        assert!(!service.is_enabled());
        service.start();
        // Un rato desactivado (varios segundos) no debe acumular nada.
        thread::sleep(Duration::from_millis(3200));
        assert!(service.today().usage.is_empty());

        service.set_enabled(true);
        assert!(service.is_enabled());
        let reached = wait_for(
            || service.today().usage.get("notepad").copied().unwrap_or(0) >= 1,
            Duration::from_secs(4),
        );
        assert!(reached);
        // El tiempo desactivado no se acredita al reactivar.
        let after_enable = service.today().usage.get("notepad").copied().unwrap_or(0);
        assert!(
            after_enable <= 2,
            "uso inesperado tras reactivar: {after_enable} s"
        );

        service.set_enabled(false);
        assert!(!service.is_enabled());
        thread::sleep(Duration::from_millis(120));
        let saved = service.today();
        assert!(saved.usage.get("notepad").copied().unwrap_or(0) >= 1);
        service.stop();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn archivo_corrupto_se_envia_a_cuarentena_y_se_recupera_vacio() {
        let dir = temp_dir("corrupto");
        let path = dir.join("screentime.json");
        std::fs::write(&path, "{ esto no es json").unwrap();
        let (sampler, _app, _idle) = FakeSampler::new("Chrome.exe");
        let service = ScreenTimeService::with_sampler(
            &path,
            true,
            Box::new(sampler),
            Duration::from_millis(20),
            Duration::from_millis(50),
        );
        assert!(dir.join("screentime.json.bad").exists());
        assert!(service.today().usage.is_empty());
        service.stop();
        assert!(path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

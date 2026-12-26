//! Temporizador de apagado: programa `shutdown /s /t N` de Windows, permite cancelarlo y
//! recuerda el vencimiento en disco para mostrar la cuenta atrás al reabrir la aplicación.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Duración mínima programable (1 minuto).
pub const MIN_SECS: u64 = 60;
/// Duración máxima programable (24 horas).
pub const MAX_SECS: u64 = 24 * 60 * 60;
/// Duración propuesta al abrir el panel (30 minutos).
pub const DEFAULT_SECS: u64 = 30 * 60;
/// Presets en minutos de los chips de la tarjeta.
pub const PRESETS_MIN: [u64; 4] = [15, 30, 60, 120];
/// Paso de los botones de ajuste fino (5 minutos).
pub const ADJUST_STEP_SECS: u64 = 5 * 60;
/// Comentario visible en el aviso de apagado de Windows.
pub const SHUTDOWN_COMMENT: &str = "Apagado programado por DUX";
/// `CREATE_NO_WINDOW` para no abrir consola al llamar a `shutdown`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ejecutor de `shutdown.exe`; las pruebas inyectan uno falso para no apagar el equipo.
pub trait ShutdownRunner: Send + Sync {
    fn run(&self, args: &[&str]) -> Result<(), String>;
}

/// Ejecutor real: `shutdown` sin ventana ni elevación.
pub struct SystemRunner;

impl ShutdownRunner for SystemRunner {
    fn run(&self, args: &[&str]) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        let output = Command::new("shutdown")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| format!("no se pudo ejecutar shutdown: {error}"))?;
        if output.status.success() {
            return Ok(());
        }
        let code = output.status.code().unwrap_or(-1);
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if detail.is_empty() {
            Err(format!("shutdown respondió con código {code}"))
        } else {
            Err(format!("shutdown respondió con código {code}: {detail}"))
        }
    }
}

/// Último fallo al programar o cancelar el apagado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShutdownError {
    Schedule(String),
    Cancel(String),
}

impl ShutdownError {
    /// Clave i18n del título del error.
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Schedule(_) => "extras.shutdown.error",
            Self::Cancel(_) => "extras.shutdown.cancel_error",
        }
    }

    /// Detalle técnico devuelto por `shutdown`.
    pub fn detail(&self) -> &str {
        match self {
            Self::Schedule(detail) | Self::Cancel(detail) => detail,
        }
    }
}

/// Apagado armado: vencimiento en segundos Unix y duración total elegida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveShutdown {
    pub deadline_unix: i64,
    pub total_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ShutdownRecord {
    deadline_unix: i64,
    total_secs: u64,
}

/// Temporizador de apagado con persistencia en `<ruta>/shutdown.json`.
pub struct ShutdownTimer {
    path: PathBuf,
    runner: Arc<dyn ShutdownRunner>,
    active: Option<ActiveShutdown>,
    /// El vencimiento ya llegó y Windows está apagando: se muestra "Apagando…".
    firing: bool,
    /// Duración propuesta en la vista inactiva.
    selected_secs: u64,
    last_error: Option<ShutdownError>,
}

impl ShutdownTimer {
    pub fn new(path: PathBuf) -> Self {
        Self::with_runner(path, Arc::new(SystemRunner))
    }

    /// Crea el temporizador con un ejecutor propio y restaura el apagado pendiente si sigue vigente.
    pub fn with_runner(path: PathBuf, runner: Arc<dyn ShutdownRunner>) -> Self {
        let mut timer = Self {
            path,
            runner,
            active: None,
            firing: false,
            selected_secs: DEFAULT_SECS,
            last_error: None,
        };
        timer.restore(unix_now());
        timer
    }

    /// Sustituye el ejecutor (pruebas o integración).
    pub fn set_runner(&mut self, runner: Arc<dyn ShutdownRunner>) {
        self.runner = runner;
    }

    /// Lee `shutdown.json`: restaura el apagado si aún no venció y limpia el archivo si ya venció.
    pub fn restore(&mut self, now_unix: i64) {
        let Some(record) = load_record(&self.path) else {
            return;
        };
        let remaining = record.deadline_unix.saturating_sub(now_unix);
        if remaining > 0 && record.total_secs > 0 {
            let total_secs = record.total_secs.max(remaining as u64);
            self.active = Some(ActiveShutdown {
                deadline_unix: record.deadline_unix,
                total_secs,
            });
            self.firing = false;
            self.selected_secs = total_secs.clamp(MIN_SECS, MAX_SECS);
        } else {
            self.active = None;
            self.firing = false;
            let _ = fs::remove_file(&self.path);
        }
    }

    /// Duración seleccionada en la vista inactiva.
    pub fn selected_secs(&self) -> u64 {
        self.selected_secs
    }

    /// Fija la duración seleccionada dentro de los límites permitidos.
    pub fn set_selected(&mut self, secs: u64) {
        self.selected_secs = clamp_duration(secs);
        self.last_error = None;
    }

    /// Suma `delta_secs` a la duración seleccionada respetando 1 minuto – 24 horas.
    pub fn adjust(&mut self, delta_secs: i64) {
        let next = (self.selected_secs as i128 + delta_secs as i128)
            .clamp(MIN_SECS as i128, MAX_SECS as i128);
        self.selected_secs = next as u64;
        self.last_error = None;
    }

    pub fn active(&self) -> Option<ActiveShutdown> {
        self.active
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_firing(&self) -> bool {
        self.firing
    }

    pub fn last_error(&self) -> Option<&ShutdownError> {
        self.last_error.as_ref()
    }

    pub fn clear_error(&mut self) {
        self.last_error = None;
    }

    /// Segundos que faltan para el apagado (cero si no hay cuenta atrás activa).
    pub fn remaining_secs(&self, now_unix: i64) -> u64 {
        self.active
            .map(|active| active.deadline_unix.saturating_sub(now_unix).max(0) as u64)
            .unwrap_or(0)
    }

    /// Fracción 0..=1 del tiempo transcurrido respecto a la duración total.
    pub fn progress(&self, now_unix: i64) -> f32 {
        let Some(active) = self.active else {
            return 0.0;
        };
        if active.total_secs == 0 {
            return 1.0;
        }
        let remaining = self.remaining_secs(now_unix);
        let elapsed = active.total_secs.saturating_sub(remaining);
        (elapsed as f64 / active.total_secs as f64).clamp(0.0, 1.0) as f32
    }

    /// Hora local `HH:MM` del vencimiento.
    pub fn deadline_hms(&self) -> String {
        self.active
            .map(|active| format_deadline_hms(active.deadline_unix))
            .unwrap_or_else(|| "--:--".to_string())
    }

    /// Necesita repintado periódico mientras la cuenta atrás está en marcha.
    pub fn wants_ticks(&self) -> bool {
        self.active.is_some() && !self.firing
    }

    /// Programa el apagado con `shutdown /s /t N`: si falla no guarda vencimiento.
    pub fn arm(&mut self, secs: u64, now_unix: i64) -> Result<(), ShutdownError> {
        if !(MIN_SECS..=MAX_SECS).contains(&secs) {
            let error = ShutdownError::Schedule(format!(
                "duración fuera de rango: {secs} s (entre {MIN_SECS} y {MAX_SECS})"
            ));
            self.last_error = Some(error.clone());
            return Err(error);
        }
        if self.active.is_some() || self.firing {
            let error = ShutdownError::Schedule("ya hay un apagado programado".into());
            self.last_error = Some(error.clone());
            return Err(error);
        }
        let secs_text = secs.to_string();
        let args = ["/s", "/t", secs_text.as_str(), "/c", SHUTDOWN_COMMENT];
        match self.runner.run(&args) {
            Ok(()) => {
                let active = ActiveShutdown {
                    deadline_unix: now_unix.saturating_add(secs as i64),
                    total_secs: secs,
                };
                self.active = Some(active);
                self.firing = false;
                self.selected_secs = secs;
                self.last_error = None;
                let _ = save_record(
                    &self.path,
                    &ShutdownRecord {
                        deadline_unix: active.deadline_unix,
                        total_secs: secs,
                    },
                );
                Ok(())
            }
            Err(detail) => {
                let error = ShutdownError::Schedule(detail);
                self.last_error = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Cancela el apagado con `shutdown /a` y limpia el estado y el archivo.
    pub fn cancel(&mut self) -> Result<(), ShutdownError> {
        if self.active.is_none() && !self.firing {
            self.last_error = None;
            return Ok(());
        }
        match self.runner.run(&["/a"]) {
            Ok(()) => {
                self.active = None;
                self.firing = false;
                self.last_error = None;
                let _ = fs::remove_file(&self.path);
                Ok(())
            }
            Err(detail) => {
                let error = ShutdownError::Cancel(detail);
                self.last_error = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Avanza la cuenta atrás: al llegar a cero pasa a "Apagando…" y limpia la persistencia.
    pub fn tick(&mut self, now_unix: i64) {
        if let Some(active) = self.active
            && !self.firing
            && now_unix >= active.deadline_unix
        {
            self.firing = true;
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Segundos Unix actuales.
fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Limita una duración a 1 minuto – 24 horas.
pub fn clamp_duration(secs: u64) -> u64 {
    secs.clamp(MIN_SECS, MAX_SECS)
}

/// Cuenta atrás como `HH:MM:SS` (las horas pueden pasar de 24 si hiciera falta).
pub fn format_countdown(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

/// Duración legible para chips y stepper: "30 min", "1 h", "1 h 30 min".
pub fn format_duration_short(secs: u64) -> String {
    let total_minutes = secs.div_ceil(60);
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours > 0 && minutes > 0 {
        format!("{hours} h {minutes} min")
    } else if hours > 0 {
        format!("{hours} h")
    } else {
        format!("{minutes} min")
    }
}

/// Hora local `HH:MM` de un vencimiento Unix; `--:--` si el reloj no la puede representar.
pub fn format_deadline_hms(deadline_unix: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(deadline_unix, 0).single() {
        Some(datetime) => datetime.format("%H:%M").to_string(),
        None => "--:--".to_string(),
    }
}

fn load_record(path: &Path) -> Option<ShutdownRecord> {
    let text = fs::read_to_string(path).ok()?;
    let record: ShutdownRecord = serde_json::from_str(&text).ok()?;
    (record.deadline_unix > 0 && record.total_secs > 0).then_some(record)
}

fn save_record(path: &Path, record: &ShutdownRecord) -> bool {
    let Ok(body) = serde_json::to_string_pretty(record) else {
        return false;
    };
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    if fs::write(&tmp, body.as_bytes()).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

#[cfg(test)]
#[path = "../tests/unit/shutdown_tests.rs"]
mod tests;

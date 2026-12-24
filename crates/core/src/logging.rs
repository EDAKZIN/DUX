//! Log rotativo a archivo. Nunca debe tumbar la aplicación si falla.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::paths::Paths;

pub const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        };
        f.write_str(text)
    }
}

/// Logger independiente para poder probarlo sin tocar el estado global.
pub struct Logger {
    path: PathBuf,
    max_bytes: u64,
    file: Mutex<Option<File>>,
}

impl Logger {
    pub fn open(path: impl Into<PathBuf>) -> Self {
        Self::with_limit(path, MAX_LOG_BYTES)
    }

    pub fn with_limit(path: impl Into<PathBuf>, max_bytes: u64) -> Self {
        let path = path.into();
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!("dux: no se pudo crear el directorio de logs: {error}");
        }
        rotate_on_open(&path, max_bytes);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        Self {
            path,
            max_bytes,
            file: Mutex::new(file),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn log(&self, level: Level, message: &str) {
        if level == Level::Debug && !debug_enabled() {
            return;
        }
        let mut guard = match self.file.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let Some(file) = guard.as_mut() else {
            return;
        };
        let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "{timestamp} [{level}] {message}");
        let _ = file.flush();
        drop(guard);
        if fs::metadata(&self.path).is_ok_and(|meta| meta.len() >= self.max_bytes) {
            self.reopen_rotated();
        }
    }

    fn reopen_rotated(&self) {
        let mut guard = match self.file.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = None;
        rotate_on_open(&self.path, self.max_bytes);
        *guard = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
    }
}

fn rotate_on_open(path: &Path, max_bytes: u64) {
    let too_big = fs::metadata(path).is_ok_and(|meta| meta.len() >= max_bytes);
    if !too_big {
        return;
    }
    let Some(name) = path.file_name() else {
        return;
    };
    let mut old_name = name.to_os_string();
    old_name.push(".old");
    let old_path = path.with_file_name(old_name);
    let _ = fs::remove_file(&old_path);
    let _ = fs::rename(path, &old_path);
}

fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("DUX_LOG")
            .map(|value| value.eq_ignore_ascii_case("debug"))
            .unwrap_or(false)
    })
}

static GLOBAL: OnceLock<Logger> = OnceLock::new();

/// Inicializa el log global. Se puede llamar más de una vez; solo la primera surte efecto.
pub fn init(paths: &Paths) {
    let _ = GLOBAL.set(Logger::open(paths.log_file()));
}

pub fn log(level: Level, message: &str) {
    if let Some(logger) = GLOBAL.get() {
        logger.log(level, message);
    }
}

pub fn debug(message: &str) {
    log(Level::Debug, message);
}

pub fn info(message: &str) {
    log(Level::Info, message);
}

pub fn warn(message: &str) {
    log(Level::Warn, message);
}

pub fn error(message: &str) {
    log(Level::Error, message);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-log-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir.join("dux.log")
    }

    #[test]
    fn escribe_lineas_con_nivel() {
        let path = temp_file("escribe");
        let logger = Logger::with_limit(&path, 1024 * 1024);
        logger.log(Level::Info, "hola mundo");
        logger.log(Level::Error, "algo fallo");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[INFO] hola mundo"));
        assert!(text.contains("[ERROR] algo fallo"));
    }

    #[test]
    fn rota_al_superar_el_limite() {
        let path = temp_file("rota");
        let logger = Logger::with_limit(&path, 64);
        logger.log(
            Level::Info,
            "primera linea bastante larga para superar el limite",
        );
        let old = path.with_file_name("dux.log.old");
        assert!(old.exists(), "deberia existir el log rotado");
        assert!(path.exists(), "deberia existir un log nuevo");
        logger.log(Level::Info, "segunda");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("segunda"));
        assert!(!text.contains("primera"));
    }
}

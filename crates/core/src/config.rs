//! Configuración en TOML con valores por defecto, validación y recarga segura.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::clock::ClockFormat;

pub const MIN_REFRESH_MS: u32 = 250;
pub const MAX_DOWNLOAD_CONCURRENCY: u8 = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub island: IslandConfig,
    pub screentime: ScreentimeConfig,
    pub tools: ToolsConfig,
    pub downloads: DownloadsConfig,
    pub performance: PerformanceConfig,
    pub extras: ExtrasConfig,
    pub tabs: TabsConfig,
    pub hotkeys: HotkeysConfig,
}

/// Claves de las pestañas que se pueden desactivar desde Ajustes (Inicio queda fija).
pub const TOGGLEABLE_TAB_KEYS: [&str; 11] = [
    "running",
    "tools",
    "notes",
    "calendar",
    "search",
    "music",
    "performance",
    "downloads",
    "screentime",
    "ports",
    "extras",
];

/// Pestañas de la isla desactivadas. Inicio no se desactiva nunca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TabsConfig {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub disabled: Vec<String>,
}

/// Atajos de teclado opcionales; todos desactivados por defecto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HotkeysConfig {
    /// Atajo global Ctrl+Alt+Espacio para abrir o cerrar la isla.
    pub global_open: bool,
    /// Flechas izquierda/derecha para cambiar de apartado visible.
    pub arrow_tabs: bool,
}

/// Normaliza las pestañas desactivadas: minúsculas, solo claves conocidas, sin Inicio,
/// en el orden canónico y sin duplicados.
pub fn normalize_disabled_tabs<I>(tabs: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut keys: Vec<String> = tabs
        .into_iter()
        .map(|tab| tab.trim().to_lowercase())
        .filter(|key| TOGGLEABLE_TAB_KEYS.contains(&key.as_str()))
        .collect();
    keys.sort_by_key(|key| TOGGLEABLE_TAB_KEYS.iter().position(|valid| valid == key));
    keys.dedup();
    keys
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub language: String,
    pub start_with_windows: bool,
    pub show_tray_icon: bool,
    pub clock_format: ClockFormat,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: "es".into(),
            start_with_windows: false,
            show_tray_icon: true,
            clock_format: ClockFormat::H24,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    pub show_clock: bool,
    /// Acompaña a la hora con la fecha corta en la pill cerrada.
    pub show_date: bool,
    pub hide_in_fullscreen: bool,
    /// Un clic en la muesca (ventana maximizada o pantalla completa) abre la isla.
    #[serde(default = "default_true")]
    pub expand_from_notch: bool,
}

/// Valor por defecto de las opciones que nacen activas.
fn default_true() -> bool {
    true
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            show_clock: true,
            show_date: true,
            hide_in_fullscreen: true,
            expand_from_notch: true,
        }
    }
}

/// Normaliza un nombre de aplicación a su clave de registro: sin ruta, en minúsculas
/// y sin `.exe`. Replica la normalización de `dux-screentime` para no depender de él.
pub fn normalize_app_key(name: &str) -> String {
    let trimmed = name.trim();
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    let lowered = base.to_lowercase();
    lowered
        .strip_suffix(".exe")
        .unwrap_or(&lowered)
        .trim()
        .to_string()
}

/// Normaliza una lista de apps ocultas: claves sin ruta ni `.exe`, sin vacías,
/// ordenadas alfabéticamente y sin duplicados.
pub fn normalize_hidden_apps<I>(apps: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut keys: Vec<String> = apps
        .into_iter()
        .map(|app| normalize_app_key(&app))
        .filter(|key| !key.is_empty())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreentimeConfig {
    /// Registra el tiempo de uso por aplicación.
    pub enabled: bool,
    /// Apps excluidas del registro (claves normalizadas: minúsculas, sin ruta ni `.exe`).
    /// Si está vacía no se escribe en el TOML; se omite igual que las opciones con defecto.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_apps: Vec<String>,
}

impl Default for ScreentimeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hidden_apps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ToolsConfig {
    pub favorites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadsConfig {
    pub directory: Option<PathBuf>,
    pub concurrency: u8,
}

impl Default for DownloadsConfig {
    fn default() -> Self {
        Self {
            directory: None,
            concurrency: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceConfig {
    pub refresh_ms: u32,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self { refresh_ms: 1000 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtrasConfig {
    /// Mostrar el widget del clima en la pestaña Varios.
    pub weather_enabled: bool,
    /// Ciudad manual para el clima; vacío = detectar por IP (sin guardar la detectada).
    pub weather_city: String,
    /// Mostrar el cronómetro.
    pub stopwatch_enabled: bool,
    /// Mostrar los accesos directos.
    pub shortcuts_enabled: bool,
    /// Mostrar los recordatorios rápidos.
    pub reminders_enabled: bool,
    /// Mostrar el temporizador de apagado.
    pub shutdown_enabled: bool,
}

impl Default for ExtrasConfig {
    fn default() -> Self {
        Self {
            weather_enabled: true,
            weather_city: String::new(),
            stopwatch_enabled: true,
            shortcuts_enabled: true,
            reminders_enabled: true,
            shutdown_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Io(String),
    Parse(String),
    Invalid(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(message) => {
                write!(f, "no se pudo leer o guardar la configuración: {message}")
            }
            ConfigError::Parse(message) => write!(f, "configuración inválida: {message}"),
            ConfigError::Invalid(message) => write!(f, "valor no permitido: {message}"),
        }
    }
}

impl std::error::Error for ConfigError {}

fn validate(config: &AppConfig) -> Result<(), ConfigError> {
    if !crate::i18n::SUPPORTED_LANGUAGES.contains(&config.general.language.as_str()) {
        return Err(ConfigError::Invalid(format!(
            "general.language debe ser \"es\" o \"en\" (valor actual: \"{}\")",
            config.general.language
        )));
    }
    if config.downloads.concurrency == 0 || config.downloads.concurrency > MAX_DOWNLOAD_CONCURRENCY
    {
        return Err(ConfigError::Invalid(format!(
            "downloads.concurrency debe estar entre 1 y {MAX_DOWNLOAD_CONCURRENCY} (valor actual: {})",
            config.downloads.concurrency
        )));
    }
    if config.performance.refresh_ms < MIN_REFRESH_MS {
        return Err(ConfigError::Invalid(format!(
            "performance.refresh_ms debe ser al menos {MIN_REFRESH_MS} (valor actual: {})",
            config.performance.refresh_ms
        )));
    }
    Ok(())
}

/// Lee la configuración. Si el archivo no existe devuelve los valores por defecto.
pub fn load(path: &Path) -> Result<AppConfig, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let config = AppConfig::default();
            validate(&config)?;
            return Ok(config);
        }
        Err(error) => return Err(ConfigError::Io(error.to_string())),
    };
    let mut config: AppConfig =
        toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
    normalize(&mut config);
    validate(&config)?;
    Ok(config)
}

/// Normaliza los campos derivados: apps ocultas sin ruta ni `.exe` y ciudad sin espacios.
fn normalize(config: &mut AppConfig) {
    let hidden = std::mem::take(&mut config.screentime.hidden_apps);
    config.screentime.hidden_apps = normalize_hidden_apps(hidden);
    config.extras.weather_city = config.extras.weather_city.trim().to_string();
    let disabled = std::mem::take(&mut config.tabs.disabled);
    config.tabs.disabled = normalize_disabled_tabs(disabled);
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Guarda la configuración de forma atómica. Valida antes de escribir.
pub fn save(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    let mut config = config.clone();
    normalize(&mut config);
    validate(&config)?;
    let body = toml::to_string(&config).map_err(|error| ConfigError::Parse(error.to_string()))?;
    let content = format!(
        "# Configuración de DUX.\n\
         # general.clock_format: \"24h\" o \"12h\".\n\
         # island.show_date: mostrar la fecha junto a la hora en la isla.\n\
         # island.hide_in_fullscreen: en pantalla completa, dejar la isla como una muesca en el borde superior.\n\
         # island.expand_from_notch: un clic en la muesca abre la isla.\n\
         # screentime.enabled: registrar el tiempo de uso por aplicación.\n\
         # screentime.hidden_apps: apps excluidas del registro (minúsculas, sin ruta ni .exe).\n\
         # extras.weather_enabled, stopwatch_enabled, shortcuts_enabled, reminders_enabled, shutdown_enabled: widgets visibles en Varios.\n\
         # extras.weather_city: ciudad manual para el clima (vacío = detectar por IP).\n\
         # tabs.disabled: pestañas desactivadas de la isla (running, tools, notes, calendar, search, music, performance, downloads, screentime, ports, extras).\n\
         # hotkeys.global_open: atajo global Ctrl+Alt+Espacio para abrir/cerrar la isla (opcional, desactivado por defecto).\n\
         # hotkeys.arrow_tabs: cambiar de apartado con las flechas izquierda/derecha (opcional).\n\n{body}"
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| ConfigError::Io(error.to_string()))?;
    }
    let tmp = tmp_path(path);
    let result = (|| -> io::Result<()> {
        fs::write(&tmp, content.as_bytes())?;
        fs::rename(&tmp, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        return Err(ConfigError::Io(error.to_string()));
    }
    Ok(())
}

/// Configuración viva: conserva la última versión válida aunque el archivo se edite mal.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
    current: AppConfig,
    last_error: Option<String>,
}

impl ConfigStore {
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut store = Self {
            path,
            current: AppConfig::default(),
            last_error: None,
        };
        let _ = store.reload();
        store
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn current(&self) -> &AppConfig {
        &self.current
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Relee el archivo. Devuelve `true` si cambió la configuración vigente.
    pub fn reload(&mut self) -> Result<bool, ConfigError> {
        match load(&self.path) {
            Ok(config) => {
                let changed = config != self.current;
                self.current = config;
                self.last_error = None;
                Ok(changed)
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    /// Valida, normaliza, guarda y aplica la configuración.
    pub fn set(&mut self, mut config: AppConfig) -> Result<(), ConfigError> {
        normalize(&mut config);
        save(&self.path, &config)?;
        self.current = config;
        self.last_error = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/config_tests.rs"]
mod tests;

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
    pub home: HomeConfig,
}

/// Bloque de Inicio y su ajuste opcional. Todos los bloques nacen activos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeConfig {
    pub show_summary: bool,
    pub show_weather: bool,
    pub show_events: bool,
    pub show_tasks: bool,
    /// Nombre opcional del saludo de Inicio; vacío = saludo sin nombre.
    pub name: String,
}

impl Default for HomeConfig {
    fn default() -> Self {
        Self {
            show_summary: true,
            show_weather: true,
            show_events: true,
            show_tasks: true,
            name: String::new(),
        }
    }
}

/// Longitud máxima (en caracteres) del nombre para el saludo de Inicio.
pub const HOME_NAME_MAX_CHARS: usize = 24;

/// Normaliza el nombre del saludo: espacios colapsados, sin controles, recortado a
/// [`HOME_NAME_MAX_CHARS`] caracteres y sin espacios sobrantes en los extremos.
pub fn normalize_home_name(name: &str) -> String {
    let collapsed = name
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    collapsed
        .chars()
        .take(HOME_NAME_MAX_CHARS)
        .collect::<String>()
        .trim_end()
        .to_string()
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
    /// Atajo global para abrir o cerrar la isla (activado por defecto con Ctrl+Alt+Espacio).
    pub global_open: bool,
    /// Flechas izquierda/derecha para cambiar de apartado visible.
    pub arrow_tabs: bool,
    /// Combinación del atajo global; `None` usa Ctrl+Alt+Espacio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_open_shortcut: Option<HotkeyShortcut>,
}

/// Modificadores Win32 de un atajo global (los mismos valores que `MOD_*`).
pub const HOTKEY_MOD_ALT: u32 = 0x0001;
pub const HOTKEY_MOD_CONTROL: u32 = 0x0002;
pub const HOTKEY_MOD_SHIFT: u32 = 0x0004;
pub const HOTKEY_MOD_WIN: u32 = 0x0008;
/// Máscara de los modificadores que se guardan en la configuración.
pub const HOTKEY_MODIFIERS_MASK: u32 =
    HOTKEY_MOD_ALT | HOTKEY_MOD_CONTROL | HOTKEY_MOD_SHIFT | HOTKEY_MOD_WIN;
/// `MOD_NOREPEAT` de Win32: se añade siempre al registrar y no se guarda en la config.
pub const HOTKEY_MOD_NOREPEAT: u32 = 0x4000;
/// Tecla virtual Win32 de Espacio.
pub const HOTKEY_VK_SPACE: u32 = 0x20;

/// Combinación de teclas global: modificadores (Ctrl/Alt/Mayús/Win) y tecla virtual Win32.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyShortcut {
    pub modifiers: u32,
    pub vk: u32,
}

impl HotkeyShortcut {
    /// Modificadores listos para `RegisterHotKey`: los guardados más `MOD_NOREPEAT`.
    pub const fn register_modifiers(self) -> u32 {
        self.modifiers | HOTKEY_MOD_NOREPEAT
    }
}

/// Atajo global por defecto: Ctrl+Alt+Espacio.
pub const DEFAULT_OPEN_SHORTCUT: HotkeyShortcut = HotkeyShortcut {
    modifiers: HOTKEY_MOD_CONTROL | HOTKEY_MOD_ALT,
    vk: HOTKEY_VK_SPACE,
};

/// `true` si `vk` es por sí sola una tecla modificadora (Ctrl, Alt, Mayús o Win).
pub fn is_modifier_key(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// Normaliza un atajo: deja solo modificadores válidos (sin `MOD_NOREPEAT`) y rechaza
/// teclas vacías, modificadores puros, códigos fuera de rango o combinaciones sin modificador.
pub fn normalize_shortcut(shortcut: HotkeyShortcut) -> Option<HotkeyShortcut> {
    let modifiers = shortcut.modifiers & HOTKEY_MODIFIERS_MASK;
    if modifiers == 0 || shortcut.vk == 0 || shortcut.vk > 0xFE || is_modifier_key(shortcut.vk) {
        return None;
    }
    Some(HotkeyShortcut {
        modifiers,
        vk: shortcut.vk,
    })
}

/// Combinación efectiva del atajo global: la configurada o la predeterminada.
pub fn effective_open_shortcut(hotkeys: &HotkeysConfig) -> HotkeyShortcut {
    hotkeys
        .global_open_shortcut
        .and_then(normalize_shortcut)
        .unwrap_or(DEFAULT_OPEN_SHORTCUT)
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
    config.home.name = normalize_home_name(&config.home.name);
    config.hotkeys.global_open_shortcut = config
        .hotkeys
        .global_open_shortcut
        .and_then(normalize_shortcut);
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
         # hotkeys.global_open: atajo global para abrir/cerrar la isla (opcional, desactivado por defecto).\n\
         # hotkeys.global_open_shortcut: combinación opcional ([hotkeys.global_open_shortcut] modifiers = 3, vk = 32); si falta, Ctrl+Alt+Espacio.\n\
         #   modifiers: Alt=1, Ctrl=2, Mayús=4, Win=8 (combinables); vk: código de tecla virtual Win32.\n\
         # hotkeys.arrow_tabs: cambiar de apartado con las flechas izquierda/derecha (opcional).\n\
         # home.show_summary, show_weather, show_events, show_tasks: bloques visibles en Inicio (todos activos por defecto).\n\
         # home.name: nombre opcional para el saludo de Inicio (vacío = sin nombre).\n\n{body}"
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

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreentimeConfig {
    /// Registra el tiempo de uso por aplicación.
    pub enabled: bool,
}

impl Default for ScreentimeConfig {
    fn default() -> Self {
        Self { enabled: true }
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
    let config: AppConfig =
        toml::from_str(&text).map_err(|error| ConfigError::Parse(error.to_string()))?;
    validate(&config)?;
    Ok(config)
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Guarda la configuración de forma atómica. Valida antes de escribir.
pub fn save(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    validate(config)?;
    let body = toml::to_string(config).map_err(|error| ConfigError::Parse(error.to_string()))?;
    let content = format!(
        "# Configuración de DUX.\n\
         # general.clock_format: \"24h\" o \"12h\".\n\
         # island.show_date: mostrar la fecha junto a la hora en la isla.\n\
         # island.hide_in_fullscreen: en pantalla completa, dejar la isla como una muesca en el borde superior.\n\
         # island.expand_from_notch: un clic en la muesca abre la isla.\n\
         # screentime.enabled: registrar el tiempo de uso por aplicación.\n\n{body}"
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

    /// Valida, guarda y aplica la configuración.
    pub fn set(&mut self, config: AppConfig) -> Result<(), ConfigError> {
        save(&self.path, &config)?;
        self.current = config;
        self.last_error = None;
        Ok(())
    }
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
        let dir = std::env::temp_dir().join(format!("dux-config-{name}-{nanos}"));
        dir.join("config.toml")
    }

    #[test]
    fn sin_archivo_devuelve_defaults() {
        let path = temp_file("sin-archivo");
        let config = load(&path).unwrap();
        assert_eq!(config, AppConfig::default());
        assert_eq!(config.general.language, "es");
        assert_eq!(config.general.clock_format, ClockFormat::H24);
        assert!(config.island.hide_in_fullscreen);
        assert!(config.island.show_date);
        assert!(config.island.expand_from_notch);
        assert!(config.screentime.enabled);
        assert_eq!(config.downloads.concurrency, 2);
    }

    #[test]
    fn muesca_clicable_se_lee_guarda_y_por_defecto_es_activa() {
        let path = temp_file("muesca");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Sin la clave se usa el valor por defecto (activo).
        fs::write(&path, "[island]\nshow_date = true\n").unwrap();
        assert!(load(&path).unwrap().island.expand_from_notch);

        fs::write(&path, "[island]\nexpand_from_notch = false\n").unwrap();
        let disabled = load(&path).unwrap();
        assert!(!disabled.island.expand_from_notch);
        // El resto de la sección conserva sus valores por defecto.
        assert!(disabled.island.show_clock);
        assert!(disabled.island.hide_in_fullscreen);

        fs::write(&path, "[island]\nexpand_from_notch = true\n").unwrap();
        assert!(load(&path).unwrap().island.expand_from_notch);

        let mut store = ConfigStore::open(&path);
        store.set(disabled.clone()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("island.expand_from_notch"));
        assert!(text.contains("[island]"));
        assert!(text.contains("expand_from_notch = false"));
        assert_eq!(load(&path).unwrap(), disabled);
    }

    #[test]
    fn screentime_se_lee_y_guarda_en_toml() {
        let path = temp_file("screentime");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Sin la sección se usa el valor por defecto (activo).
        fs::write(&path, "[general]\nlanguage = \"es\"\n").unwrap();
        assert!(load(&path).unwrap().screentime.enabled);

        fs::write(&path, "[screentime]\nenabled = false\n").unwrap();
        let disabled = load(&path).unwrap();
        assert!(!disabled.screentime.enabled);

        let mut store = ConfigStore::open(&path);
        store.set(disabled.clone()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[screentime]\nenabled = false"));
        assert_eq!(load(&path).unwrap(), disabled);
    }

    #[test]
    fn carga_toml_parcial_con_defaults() {
        let path = temp_file("parcial");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "[general]\nlanguage = \"en\"\n[downloads]\nconcurrency = 4\n",
        )
        .unwrap();
        let config = load(&path).unwrap();
        assert_eq!(config.general.language, "en");
        assert!(config.general.show_tray_icon);
        assert_eq!(config.general.clock_format, ClockFormat::H24);
        assert_eq!(config.downloads.concurrency, 4);
        assert_eq!(config.performance.refresh_ms, 1000);
        assert!(config.island.hide_in_fullscreen);
    }

    #[test]
    fn nuevas_opciones_de_isla_y_reloj() {
        let path = temp_file("opciones");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // La clave antigua shrink_on_maximized se ignora sin fallar.
        fs::write(
            &path,
            "[general]\nclock_format = \"12h\"\n[island]\nhide_in_fullscreen = false\nshow_date = false\nshrink_on_maximized = false\n",
        )
        .unwrap();
        let config = load(&path).unwrap();
        assert_eq!(config.general.clock_format, ClockFormat::H12);
        assert!(!config.island.hide_in_fullscreen);
        assert!(!config.island.show_date);

        fs::write(&path, "[general]\nclock_format = \"36h\"\n").unwrap();
        assert!(matches!(load(&path), Err(ConfigError::Parse(_))));
    }

    #[test]
    fn rechaza_valores_fuera_de_rango() {
        let mut config = AppConfig::default();
        config.general.language = "fr".into();
        assert!(matches!(validate(&config), Err(ConfigError::Invalid(_))));

        let mut config = AppConfig::default();
        config.downloads.concurrency = 0;
        assert!(matches!(validate(&config), Err(ConfigError::Invalid(_))));

        let mut config = AppConfig::default();
        config.performance.refresh_ms = 10;
        assert!(matches!(validate(&config), Err(ConfigError::Invalid(_))));
    }

    #[test]
    fn store_conserva_ultima_config_valida() {
        let path = temp_file("reload");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[general]\nlanguage = \"en\"\n").unwrap();
        let mut store = ConfigStore::open(&path);
        assert_eq!(store.current().general.language, "en");

        fs::write(&path, "[general]\nlanguage = \"fr\"\n").unwrap();
        assert!(store.reload().is_err());
        assert_eq!(store.current().general.language, "en");
        assert!(store.last_error().is_some());
    }

    #[test]
    fn set_guarda_y_se_puede_releer() {
        let path = temp_file("set");
        let mut store = ConfigStore::open(&path);
        let mut config = store.current().clone();
        config.general.language = "en".into();
        config.general.clock_format = ClockFormat::H12;
        config.island.show_clock = false;
        store.set(config.clone()).unwrap();
        let reopened = ConfigStore::open(&path);
        assert_eq!(reopened.current(), &config);
    }
}

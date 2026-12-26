//! Panel embebido de la pestaña Varios: clima, red, apagado, cronómetro, recordatorios y
//! accesos directos en una columna con scroll vertical.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;

use dux_core::config::ExtrasConfig;
use dux_ui::input::{Key, TextField};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::widgets;
use dux_ui::{Result, Theme};

use crate::network::{NetworkInfo, probe_network};
use crate::shutdown::{
    ADJUST_STEP_SECS, ActiveShutdown, PRESETS_MIN, ShutdownError, ShutdownRunner, ShutdownTimer,
    format_countdown, format_deadline_hms, format_duration_short,
};
use crate::stopwatch::{Stopwatch, format_stopwatch};
use crate::store::{ExtrasStore, Reminder, Shortcut, load_store, save_store};
use crate::tr;
use crate::weather::{
    DailyForecast, WeatherCondition, WeatherData, cache_age_minutes, cache_is_fresh, load_cache,
    load_weather, now_unix, save_cache,
};

// Regiones de interacción del panel.
/// Botón "Actualizar"/"Reintentar" del clima.
pub const WEATHER_REFRESH: &str = "extras.weather.refresh";
/// Abre el campo para cambiar la ciudad manual del clima.
pub const WEATHER_CITY_EDIT: &str = "extras.weather.city_edit";
/// Campo editable de la ciudad del clima.
pub const WEATHER_CITY_FIELD: &str = "extras.weather.city_field";
/// Guarda la ciudad manual escrita en el campo.
pub const WEATHER_CITY_SAVE: &str = "extras.weather.city_save";
/// Cancela la edición de la ciudad.
pub const WEATHER_CITY_CANCEL: &str = "extras.weather.city_cancel";
/// Vuelve a la detección automática por IP (limpia la ciudad manual).
pub const WEATHER_CITY_AUTO: &str = "extras.weather.city_auto";
/// Botón "Actualizar" de la tarjeta de red.
pub const NETWORK_REFRESH: &str = "extras.network.refresh";
/// Chip de duración del apagado; `extra` = minutos del preset.
pub const SHUTDOWN_PRESET: &str = "extras.shutdown.preset";
/// Botón "−5 min" / "+5 min" del apagado; `extra` = delta de segundos (`i64` como `u64`).
pub const SHUTDOWN_ADJUST: &str = "extras.shutdown.adjust";
/// Botón primario "Programar apagado".
pub const SHUTDOWN_START: &str = "extras.shutdown.start";
/// Botón "Cancelar apagado".
pub const SHUTDOWN_CANCEL: &str = "extras.shutdown.cancel";
/// Botón iniciar/pausar del cronómetro.
pub const STOPWATCH_TOGGLE: &str = "extras.stopwatch.toggle";
/// Botón "Vuelta" del cronómetro.
pub const STOPWATCH_LAP: &str = "extras.stopwatch.lap";
/// Botón "Reiniciar" del cronómetro.
pub const STOPWATCH_RESET: &str = "extras.stopwatch.reset";
/// Zona de la lista de vueltas (hover y rueda propios).
pub const STOPWATCH_LAPS: &str = "extras.stopwatch.laps";
/// Chip de preset de recordatorio; `extra` = minutos.
pub const REMINDERS_PRESET: &str = "extras.reminders.preset";
/// Botón "−5 min" / "+5 min" del recordatorio; `extra` = delta de segundos.
pub const REMINDERS_ADJUST: &str = "extras.reminders.adjust";
/// Campo de texto opcional del recordatorio.
pub const REMINDERS_TEXT_FIELD: &str = "extras.reminders.text";
/// Botón "Crear recordatorio".
pub const REMINDERS_ADD: &str = "extras.reminders.add";
/// Botón "Cancelar" de un recordatorio activo; `extra` = índice en la lista activa.
pub const REMINDERS_CANCEL: &str = "extras.reminders.cancel";
/// Botón "Descartar" de la tarjeta de aviso de recordatorio vencido.
pub const REMINDERS_DISMISS: &str = "extras.reminders.dismiss";
/// Botón "Añadir" acceso directo (cabecera de la tarjeta).
pub const SHORTCUTS_ADD: &str = "extras.shortcuts.add";
/// Botón "Abrir" de un acceso directo; `extra` = índice.
pub const SHORTCUTS_OPEN: &str = "extras.shortcuts.open";
/// Botón "Editar" de un acceso directo; `extra` = índice.
pub const SHORTCUTS_EDIT: &str = "extras.shortcuts.edit";
/// Botón "Eliminar" de un acceso directo; `extra` = índice.
pub const SHORTCUTS_DELETE: &str = "extras.shortcuts.delete";
/// Fila de un acceso directo; `extra` = índice.
pub const SHORTCUTS_ROW: &str = "extras.shortcuts.row";
/// Campo "Nombre" del formulario de acceso directo.
pub const SHORTCUTS_NAME_FIELD: &str = "extras.shortcuts.name";
/// Campo "Destino" del formulario de acceso directo.
pub const SHORTCUTS_TARGET_FIELD: &str = "extras.shortcuts.target";
/// Botón "Guardar" del formulario de acceso directo.
pub const SHORTCUTS_SAVE: &str = "extras.shortcuts.save";
/// Botón "Cancelar" del formulario de acceso directo.
pub const SHORTCUTS_CANCEL: &str = "extras.shortcuts.cancel";

/// Radio de las tarjetas de vidrio.
const CARD_RADIUS: f32 = 14.0;
/// Separación vertical entre tarjetas.
const CARD_GAP: f32 = 10.0;
/// Margen interior de cada tarjeta.
const PAD_X: f32 = 14.0;
const PAD_TOP: f32 = 12.0;
/// Ancho reservado a la barra de scroll del panel.
const SCROLL_RESERVE: f32 = 10.0;
/// Paso de rueda del panel (Win32: delta 120 = una muesca).
const SCROLL_STEP: f32 = 64.0;
/// Filas visibles y alto de fila de la lista de vueltas.
const LAP_ROW_H: f32 = 26.0;
const LAP_VIEW_H: f32 = 104.0;
/// Recordatorios: presets y límites.
pub const REMINDER_PRESETS_MIN: [u64; 5] = [5, 10, 15, 30, 60];
pub const REMINDER_DEFAULT_SECS: u64 = 15 * 60;
const REMINDER_STEP_SECS: u64 = 5 * 60;
const REMINDER_MIN_SECS: u64 = 60;
const REMINDER_MAX_SECS: u64 = 24 * 60 * 60;
/// Tiempo que la caché de red se considera fresca para no consultar al abrir.
const NETWORK_FRESH_SECS: i64 = 60;
/// Glifo de encendido en la cabecera del apagado.
const ICON_POWER: &str = "\u{E7E8}";

/// Acciones que el panel delega en la aplicación (Varios no usa ninguna; se conserva el
/// mismo contrato que los demás paneles para integrarlo igual en `main.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

type WeatherFetcher = Arc<dyn Fn(&str) -> std::result::Result<WeatherData, String> + Send + Sync>;
type NetworkFetcher = Arc<dyn Fn() -> NetworkInfo + Send + Sync>;
type Launcher = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type Waker = Arc<dyn Fn() + Send + Sync>;

/// Widgets de la pestaña Varios, en el orden de la columna.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Widget {
    Weather,
    Network,
    Shutdown,
    Stopwatch,
    Reminders,
    Shortcuts,
}

/// Qué campo tiene el foco de teclado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    City,
    ShortcutName,
    ShortcutTarget,
    ReminderText,
}

#[derive(Default)]
struct WeatherState {
    data: Option<WeatherData>,
    loading: bool,
    offline: bool,
    error: Option<String>,
    phase: f32,
    rx: Option<mpsc::Receiver<std::result::Result<WeatherData, String>>>,
}

#[derive(Default)]
struct NetworkState {
    data: Option<NetworkInfo>,
    loading: bool,
    error: Option<String>,
    rx: Option<mpsc::Receiver<NetworkInfo>>,
}

/// Formulario abierto de alta/edición de acceso directo.
struct ShortcutForm {
    name: TextField,
    target: TextField,
    editing: Option<usize>,
}

/// Panel de la pestaña Varios.
pub struct ExtrasPanel {
    config: ExtrasConfig,
    pending_config: Option<ExtrasConfig>,
    weather_path: PathBuf,
    extras_path: PathBuf,
    weather: WeatherState,
    weather_fetcher: WeatherFetcher,
    network: NetworkState,
    network_fetcher: NetworkFetcher,
    waker: Option<Waker>,
    shutdown: ShutdownTimer,
    stopwatch: Stopwatch,
    stopwatch_scroll: f32,
    shortcuts: Vec<Shortcut>,
    reminders: Vec<Reminder>,
    reminder_selected_secs: u64,
    reminder_text: TextField,
    pending_alerts: Vec<String>,
    alert_banner: Option<String>,
    launcher: Launcher,
    focus: Focus,
    city_field: Option<TextField>,
    shortcut_form: Option<ShortcutForm>,
    scroll: f32,
    content_height: f32,
    last_height: f32,
    hover: Option<(&'static str, u64)>,
    hits: Vec<Region>,
}

/// Resuelve las rutas de `weather.json`, `shutdown.json` y `extras.json`. `data_path`
/// es el archivo del clima (`paths.module_file("weather")`) o la carpeta de datos.
fn resolve_paths(data_path: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let is_file = data_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
    let weather_path = if is_file {
        data_path.to_path_buf()
    } else {
        data_path.join("weather.json")
    };
    let dir = weather_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let join = |name: &str| {
        if dir.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            dir.join(name)
        }
    };
    (weather_path, join("shutdown.json"), join("extras.json"))
}

fn clamp_reminder_secs(secs: u64) -> u64 {
    secs.clamp(REMINDER_MIN_SECS, REMINDER_MAX_SECS)
}

/// Texto efectivo de un recordatorio (si está vacío usa el texto por defecto).
fn reminder_text_of(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        tr("extras.reminders.default_text", "Recordatorio rápido")
    } else {
        trimmed.to_string()
    }
}

impl ExtrasPanel {
    /// Crea el panel con la configuración de Varios. `data_path` es
    /// `paths.module_file("weather")`; `shutdown.json` y `extras.json` van en la misma carpeta.
    pub fn new(data_path: PathBuf, config: ExtrasConfig) -> Self {
        let (weather_path, shutdown_path, extras_path) = resolve_paths(&data_path);
        let store = load_store(&extras_path);
        let config = ExtrasConfig {
            weather_city: config.weather_city.trim().to_string(),
            ..config
        };
        let mut panel = Self {
            // Se parte de todo desactivado para que los setters arranquen solo lo activo.
            config: ExtrasConfig {
                weather_enabled: false,
                weather_city: config.weather_city.clone(),
                network_enabled: false,
                stopwatch_enabled: false,
                shortcuts_enabled: false,
                reminders_enabled: false,
                shutdown_enabled: false,
            },
            pending_config: None,
            weather_path,
            extras_path,
            weather: WeatherState::default(),
            weather_fetcher: Arc::new(load_weather),
            network: NetworkState {
                data: store.network,
                ..NetworkState::default()
            },
            network_fetcher: Arc::new(probe_network),
            waker: None,
            shutdown: ShutdownTimer::new(shutdown_path),
            stopwatch: Stopwatch::new(),
            stopwatch_scroll: 0.0,
            shortcuts: store.shortcuts,
            reminders: store.reminders,
            reminder_selected_secs: REMINDER_DEFAULT_SECS,
            reminder_text: TextField::new(true),
            pending_alerts: Vec::new(),
            alert_banner: None,
            launcher: Arc::new(dux_platform::shell::open),
            focus: Focus::None,
            city_field: None,
            shortcut_form: None,
            scroll: 0.0,
            content_height: 0.0,
            last_height: 0.0,
            hover: None,
            hits: Vec::new(),
        };
        panel.set_weather_city(config.weather_city.clone());
        panel.set_weather_enabled(config.weather_enabled);
        panel.set_network_enabled(config.network_enabled);
        panel.set_stopwatch_enabled(config.stopwatch_enabled);
        panel.set_shortcuts_enabled(config.shortcuts_enabled);
        panel.set_reminders_enabled(config.reminders_enabled);
        panel.set_shutdown_enabled(config.shutdown_enabled);
        panel
    }

    /// Configuración vigente del panel (copia).
    pub fn config(&self) -> ExtrasConfig {
        self.config.clone()
    }

    /// Aplica una configuración completa (por ejemplo tras recargar `config.toml`).
    pub fn apply_config(&mut self, config: &ExtrasConfig) {
        let city = config.weather_city.trim().to_string();
        self.set_weather_city(city);
        self.set_weather_enabled(config.weather_enabled);
        self.set_network_enabled(config.network_enabled);
        self.set_stopwatch_enabled(config.stopwatch_enabled);
        self.set_shortcuts_enabled(config.shortcuts_enabled);
        self.set_reminders_enabled(config.reminders_enabled);
        self.set_shutdown_enabled(config.shutdown_enabled);
    }

    /// Cambio de `ExtrasConfig` hecho desde el panel (ciudad manual/automática) que el
    /// host debe guardar en `config.toml` y aplicar con `ConfigStore::set`.
    pub fn take_config_change(&mut self) -> Option<ExtrasConfig> {
        self.pending_config.take()
    }

    pub fn set_weather_enabled(&mut self, enabled: bool) {
        if enabled == self.config.weather_enabled {
            if enabled
                && self.weather.data.is_none()
                && !self.weather.loading
                && self.weather.error.is_none()
            {
                self.ensure_weather(false);
            }
            return;
        }
        self.config.weather_enabled = enabled;
        if !enabled {
            self.stop_weather();
            if self.city_field.is_some() {
                self.city_field = None;
                if self.focus == Focus::City {
                    self.focus = Focus::None;
                }
            }
            self.clear_hover_id(WEATHER_REFRESH);
        } else {
            self.weather.error = None;
            self.weather.offline = false;
            self.ensure_weather(false);
        }
    }

    pub fn weather_enabled(&self) -> bool {
        self.config.weather_enabled
    }

    pub fn set_network_enabled(&mut self, enabled: bool) {
        if enabled == self.config.network_enabled {
            if enabled
                && self.network.data.is_none()
                && !self.network.loading
                && self.network.error.is_none()
            {
                self.ensure_network(false);
            }
            return;
        }
        self.config.network_enabled = enabled;
        if !enabled {
            self.network.rx = None;
            self.network.loading = false;
            self.network.error = None;
            self.clear_hover_id(NETWORK_REFRESH);
        } else {
            self.network.error = None;
            self.ensure_network(false);
        }
    }

    pub fn network_enabled(&self) -> bool {
        self.config.network_enabled
    }

    pub fn set_stopwatch_enabled(&mut self, enabled: bool) {
        if enabled == self.config.stopwatch_enabled {
            return;
        }
        self.config.stopwatch_enabled = enabled;
        if !enabled {
            self.stopwatch.pause();
            self.clear_hover_id(STOPWATCH_TOGGLE);
            self.clear_hover_id(STOPWATCH_LAPS);
        }
    }

    pub fn stopwatch_enabled(&self) -> bool {
        self.config.stopwatch_enabled
    }

    pub fn set_shortcuts_enabled(&mut self, enabled: bool) {
        if enabled == self.config.shortcuts_enabled {
            return;
        }
        self.config.shortcuts_enabled = enabled;
        if !enabled {
            self.shortcut_form = None;
            if matches!(self.focus, Focus::ShortcutName | Focus::ShortcutTarget) {
                self.focus = Focus::None;
            }
            self.clear_hover_prefix("extras.shortcuts.");
        }
    }

    pub fn shortcuts_enabled(&self) -> bool {
        self.config.shortcuts_enabled
    }

    pub fn set_reminders_enabled(&mut self, enabled: bool) {
        if enabled == self.config.reminders_enabled {
            return;
        }
        self.config.reminders_enabled = enabled;
        if !enabled {
            if self.focus == Focus::ReminderText {
                self.focus = Focus::None;
            }
            self.clear_hover_prefix("extras.reminders.");
        }
    }

    pub fn reminders_enabled(&self) -> bool {
        self.config.reminders_enabled
    }

    pub fn set_shutdown_enabled(&mut self, enabled: bool) {
        if enabled == self.config.shutdown_enabled {
            return;
        }
        self.config.shutdown_enabled = enabled;
        if !enabled {
            self.clear_hover_prefix("extras.shutdown.");
        }
    }

    pub fn shutdown_enabled(&self) -> bool {
        self.config.shutdown_enabled
    }

    /// Cambia la ciudad del clima desde fuera (config). Vacío = automática por IP.
    pub fn set_weather_city(&mut self, city: String) {
        let city = city.trim().to_string();
        if city == self.config.weather_city {
            return;
        }
        self.config.weather_city = city;
        if !self.config.weather_enabled {
            return;
        }
        self.reset_weather_after_city_change();
    }

    pub fn weather_city(&self) -> &str {
        &self.config.weather_city
    }

    /// Callback que despierta el hilo de UI al terminar una descarga.
    pub fn set_waker(&mut self, waker: impl Fn() + Send + Sync + 'static) {
        self.waker = Some(Arc::new(waker));
    }

    /// Sustituye la descarga del clima (pruebas).
    pub fn set_weather_fetcher(
        &mut self,
        fetcher: impl Fn(&str) -> std::result::Result<WeatherData, String> + Send + Sync + 'static,
    ) {
        self.weather_fetcher = Arc::new(fetcher);
    }

    /// Sustituye el sondeo de red (pruebas).
    pub fn set_network_fetcher(
        &mut self,
        fetcher: impl Fn() -> NetworkInfo + Send + Sync + 'static,
    ) {
        self.network_fetcher = Arc::new(fetcher);
    }

    /// Sustituye el lanzador de accesos directos (pruebas); por defecto `shell::open`.
    pub fn set_shortcut_launcher(
        &mut self,
        launcher: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) {
        self.launcher = Arc::new(launcher);
    }

    /// Sustituye el ejecutor de `shutdown.exe` (pruebas); por defecto usa el real.
    pub fn set_shutdown_runner(&mut self, runner: Arc<dyn ShutdownRunner>) {
        self.shutdown.set_runner(runner);
    }

    pub fn weather_data(&self) -> Option<&WeatherData> {
        self.weather.data.as_ref()
    }

    pub fn network_data(&self) -> Option<&NetworkInfo> {
        self.network.data.as_ref()
    }

    pub fn shutdown(&self) -> &ShutdownTimer {
        &self.shutdown
    }

    pub fn shutdown_mut(&mut self) -> &mut ShutdownTimer {
        &mut self.shutdown
    }

    pub fn stopwatch(&self) -> &Stopwatch {
        &self.stopwatch
    }

    pub fn stopwatch_mut(&mut self) -> &mut Stopwatch {
        &mut self.stopwatch
    }

    pub fn shortcuts(&self) -> &[Shortcut] {
        &self.shortcuts
    }

    pub fn reminders(&self) -> &[Reminder] {
        &self.reminders
    }

    /// Avisos de recordatorios vencidos pendientes de mostrar como toast en la isla.
    pub fn take_alerts(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_alerts)
    }

    /// Recordatorio visible en la tarjeta de aviso destacada, si hay alguno.
    pub fn alert_banner(&self) -> Option<&str> {
        self.alert_banner.as_deref()
    }

    /// Texto seleccionado en la vista (útil para pruebas).
    pub fn weather_path(&self) -> &Path {
        &self.weather_path
    }

    pub fn extras_path(&self) -> &Path {
        &self.extras_path
    }

    /// Fuerza una descarga del clima (ignora la frescura de la caché).
    pub fn refresh_weather(&mut self) {
        if !self.config.weather_enabled {
            return;
        }
        self.ensure_weather(true);
    }

    /// Fuerza un sondeo de red.
    pub fn refresh_network(&mut self) {
        if !self.config.network_enabled {
            return;
        }
        self.start_network_fetch();
    }

    fn clear_hover_id(&mut self, target: &str) {
        if self.hover.is_some_and(|(id, _)| id == target) {
            self.hover = None;
        }
    }

    fn clear_hover_prefix(&mut self, prefix: &str) {
        if self.hover.is_some_and(|(id, _)| id.starts_with(prefix)) {
            self.hover = None;
        }
    }

    fn stop_weather(&mut self) {
        self.weather.rx = None;
        self.weather.loading = false;
        self.weather.offline = false;
        self.weather.error = None;
        self.weather.phase = 0.0;
    }

    fn reset_weather_after_city_change(&mut self) {
        self.stop_weather();
        self.weather.data = None;
        let _ = std::fs::remove_file(&self.weather_path);
        self.ensure_weather(false);
    }

    fn city_matches(&self, data: &WeatherData) -> bool {
        let wanted = self.config.weather_city.trim();
        if wanted.is_empty() {
            // La caché generada con una ciudad manual no sirve para el modo automático.
            return data.manual != Some(true);
        }
        data.city.trim().to_lowercase() == wanted.to_lowercase()
    }

    fn ensure_weather(&mut self, force: bool) {
        if !self.config.weather_enabled {
            return;
        }
        if !force {
            if self.weather.loading {
                return;
            }
            let now = now_unix();
            if let Some(data) = &self.weather.data
                && cache_is_fresh(data, now)
                && self.city_matches(data)
            {
                return;
            }
            if let Some(cached) =
                load_cache(&self.weather_path).filter(|data| self.city_matches(data))
            {
                if cache_is_fresh(&cached, now) {
                    self.weather.data = Some(cached);
                    self.weather.error = None;
                    self.weather.offline = false;
                    return;
                }
                if self.weather.data.is_none() {
                    self.weather.data = Some(cached);
                }
            }
        }
        self.start_weather_fetch();
    }

    fn start_weather_fetch(&mut self) {
        if !self.config.weather_enabled || self.weather.loading {
            return;
        }
        let city = self.config.weather_city.trim().to_string();
        let fetcher = Arc::clone(&self.weather_fetcher);
        let cache_path = self.weather_path.clone();
        let waker = self.waker.clone();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("dux-weather".into())
            .spawn(move || {
                let result = fetcher(&city).map(|mut data| {
                    if data.fetched_at <= 0 {
                        data.fetched_at = now_unix();
                    }
                    if data.manual.is_none() {
                        data.manual = Some(!city.is_empty());
                    }
                    if data.city.trim().is_empty() && !city.is_empty() {
                        data.city = city.clone();
                    }
                    save_cache(&cache_path, &data);
                    data
                });
                let _ = tx.send(result);
                if let Some(waker) = waker {
                    waker();
                }
            });
        match spawned {
            Ok(_) => {
                self.weather.rx = Some(rx);
                self.weather.loading = true;
                self.weather.error = None;
                self.weather.offline = false;
                self.weather.phase = 0.0;
            }
            Err(error) => {
                self.weather.rx = None;
                self.weather.loading = false;
                if self.weather.data.is_some() {
                    self.weather.offline = true;
                } else {
                    self.weather.error = Some(format!("no se pudo iniciar la descarga: {error}"));
                }
            }
        }
    }

    fn poll_weather(&mut self) {
        enum Received {
            Pending,
            Disconnected,
            Done(std::result::Result<WeatherData, String>),
        }
        let received = match &self.weather.rx {
            None => return,
            Some(rx) => match rx.try_recv() {
                Ok(result) => Received::Done(result),
                Err(mpsc::TryRecvError::Empty) => Received::Pending,
                Err(mpsc::TryRecvError::Disconnected) => Received::Disconnected,
            },
        };
        match received {
            Received::Pending => {}
            Received::Done(result) => {
                self.weather.rx = None;
                self.weather.loading = false;
                self.weather.phase = 0.0;
                match result {
                    Ok(data) => {
                        self.weather.data = Some(data);
                        self.weather.offline = false;
                        self.weather.error = None;
                    }
                    Err(error) => {
                        if self.weather.data.is_some() {
                            self.weather.offline = true;
                            self.weather.error = None;
                        } else {
                            self.weather.error = Some(error);
                        }
                    }
                }
            }
            Received::Disconnected => {
                self.weather.rx = None;
                self.weather.loading = false;
                self.weather.phase = 0.0;
                if self.weather.data.is_some() {
                    self.weather.offline = true;
                } else if self.weather.error.is_none() {
                    self.weather.error = Some("la descarga terminó sin respuesta".into());
                }
            }
        }
    }

    fn network_cache_fresh(data: &NetworkInfo, now: i64) -> bool {
        now.saturating_sub(data.fetched_at) < NETWORK_FRESH_SECS
    }

    fn ensure_network(&mut self, force: bool) {
        if !self.config.network_enabled {
            return;
        }
        if !force {
            if self.network.loading {
                return;
            }
            if let Some(data) = &self.network.data
                && Self::network_cache_fresh(data, now_unix())
            {
                return;
            }
        }
        self.start_network_fetch();
    }

    fn start_network_fetch(&mut self) {
        if !self.config.network_enabled || self.network.loading {
            return;
        }
        let fetcher = Arc::clone(&self.network_fetcher);
        let waker = self.waker.clone();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("dux-network".into())
            .spawn(move || {
                let info = fetcher();
                let _ = tx.send(info);
                if let Some(waker) = waker {
                    waker();
                }
            });
        match spawned {
            Ok(_) => {
                self.network.rx = Some(rx);
                self.network.loading = true;
                self.network.error = None;
            }
            Err(error) => {
                self.network.rx = None;
                self.network.loading = false;
                self.network.error = Some(format!("no se pudo iniciar el sondeo: {error}"));
            }
        }
    }

    fn poll_network(&mut self) {
        let received = match &self.network.rx {
            None => return,
            Some(rx) => match rx.try_recv() {
                Ok(info) => Some(Some(info)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
            },
        };
        let Some(received) = received else {
            return;
        };
        self.network.rx = None;
        self.network.loading = false;
        match received {
            Some(info) => {
                self.network.data = Some(info.clone());
                self.network.error = None;
                self.save_extras_with_network(Some(info));
            }
            None => {
                if self.network.data.is_none() {
                    self.network.error = Some("el sondeo de red terminó sin respuesta".into());
                }
            }
        }
    }

    fn save_extras_with_network(&mut self, network: Option<NetworkInfo>) {
        let store = ExtrasStore {
            shortcuts: self.shortcuts.clone(),
            reminders: self.reminders.clone(),
            network: network.or_else(|| self.network.data.clone()),
        };
        let _ = save_store(&self.extras_path, &store);
    }

    fn save_extras(&mut self) {
        let network = self.network.data.clone();
        self.save_extras_with_network(network);
    }

    /// Recoge resultados de red y de clima, avanza cuentas atrás y vence recordatorios.
    pub fn tick(&mut self) {
        let now = now_unix();
        self.poll_weather();
        self.poll_network();
        self.shutdown.tick(now);
        if self.config.reminders_enabled {
            self.expire_reminders(now);
        }
        if self.weather.loading {
            self.weather.phase = (self.weather.phase + 0.07).rem_euclid(1.0);
        }
    }

    fn expire_reminders(&mut self, now: i64) {
        let mut expired = Vec::new();
        self.reminders.retain(|reminder| {
            if reminder.deadline_unix <= now {
                expired.push(reminder.clone());
                false
            } else {
                true
            }
        });
        if expired.is_empty() {
            return;
        }
        // Los más antiguos primero para que el último aviso sea el más reciente.
        expired.sort_by_key(|reminder| reminder.deadline_unix);
        for reminder in expired {
            let text = reminder_text_of(&reminder.text);
            let message =
                tr("extras.reminders.alert", "Recordatorio: {text}").replace("{text}", &text);
            self.pending_alerts.push(message.clone());
            self.alert_banner = Some(message);
        }
        self.save_extras();
    }

    /// Pide repintado periódico mientras hay cronómetro, descargas, cuenta atrás o recordatorios.
    pub fn wants_ticks(&self) -> bool {
        (self.config.stopwatch_enabled && self.stopwatch.is_running())
            || (self.config.weather_enabled && self.weather.loading)
            || (self.config.network_enabled && self.network.loading)
            || (self.config.shutdown_enabled && self.shutdown.wants_ticks())
            || (self.config.reminders_enabled && !self.reminders.is_empty())
    }

    /// Cadencia recomendada del timer del módulo: rápida con el cronómetro en marcha.
    pub fn tick_interval_ms(&self) -> Option<u32> {
        if self.config.stopwatch_enabled && self.stopwatch.is_running() {
            Some(40)
        } else if (self.config.weather_enabled && self.weather.loading)
            || (self.config.network_enabled && self.network.loading)
        {
            Some(80)
        } else if self.wants_ticks() {
            Some(1000)
        } else {
            None
        }
    }

    /// Verdadero si algún campo de texto tiene el foco.
    pub fn is_typing(&self) -> bool {
        self.focus != Focus::None
    }

    pub fn set_blink(&mut self, on: bool) {
        if let Some(field) = &mut self.city_field {
            field.blink_on = on;
        }
        if let Some(form) = &mut self.shortcut_form {
            form.name.blink_on = on;
            form.target.blink_on = on;
        }
        self.reminder_text.blink_on = on;
    }

    /// Foco visible de un campo de texto (pruebas).
    pub fn focus_is_typing(&self) -> bool {
        self.is_typing()
    }

    fn hit(&self, x: f32, y: f32) -> Option<Region> {
        self.hits
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied()
    }

    fn is_hoverable(id: &str) -> bool {
        matches!(
            id,
            WEATHER_REFRESH
                | WEATHER_CITY_EDIT
                | WEATHER_CITY_AUTO
                | WEATHER_CITY_SAVE
                | WEATHER_CITY_CANCEL
                | NETWORK_REFRESH
                | SHUTDOWN_PRESET
                | SHUTDOWN_ADJUST
                | SHUTDOWN_START
                | SHUTDOWN_CANCEL
                | STOPWATCH_TOGGLE
                | STOPWATCH_LAP
                | STOPWATCH_RESET
                | STOPWATCH_LAPS
                | REMINDERS_PRESET
                | REMINDERS_ADJUST
                | REMINDERS_ADD
                | REMINDERS_CANCEL
                | REMINDERS_DISMISS
                | SHORTCUTS_ADD
                | SHORTCUTS_OPEN
                | SHORTCUTS_EDIT
                | SHORTCUTS_DELETE
                | SHORTCUTS_SAVE
                | SHORTCUTS_CANCEL
        )
    }

    /// Resalta el control bajo el puntero; devuelve si cambió el hover.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let next = self
            .hit(x, y)
            .filter(|region| Self::is_hoverable(region.id))
            .map(|region| (region.id, region.extra));
        if next == self.hover {
            return false;
        }
        self.hover = next;
        true
    }

    fn max_scroll(&self) -> f32 {
        (self.content_height - self.viewport_height()).max(0.0)
    }

    fn viewport_height(&self) -> f32 {
        self.last_height
    }

    fn scroll_to(&mut self, target: f32) -> bool {
        let max = self.max_scroll();
        let target = if target.is_finite() {
            target.clamp(0.0, max)
        } else {
            0.0
        };
        if (target - self.scroll).abs() <= f32::EPSILON {
            return false;
        }
        self.scroll = target;
        true
    }

    /// Rueda del ratón: desplaza la lista de vueltas si el puntero está sobre ella y
    /// tiene overflow; si no, la columna del panel. `delta` positivo (rueda arriba) sube.
    pub fn wheel(&mut self, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        if self.hover.is_some_and(|(id, _)| id == STOPWATCH_LAPS)
            && self.config.stopwatch_enabled
            && self.stopwatch.laps().len() as f32 * LAP_ROW_H > LAP_VIEW_H
        {
            let max = self.stopwatch.laps().len() as f32 * LAP_ROW_H - LAP_VIEW_H;
            let step = delta as f32 / 120.0 * LAP_ROW_H * 2.0;
            let next = (self.stopwatch_scroll - step).clamp(0.0, max);
            if (next - self.stopwatch_scroll).abs() > f32::EPSILON {
                self.stopwatch_scroll = next;
                return true;
            }
            return false;
        }
        let step = delta as f32 / 120.0 * SCROLL_STEP;
        self.scroll_to(self.scroll - step)
    }

    fn editing_field_mut(&mut self) -> Option<&mut TextField> {
        match self.focus {
            Focus::City => self.city_field.as_mut(),
            Focus::ShortcutName => self.shortcut_form.as_mut().map(|form| &mut form.name),
            Focus::ShortcutTarget => self.shortcut_form.as_mut().map(|form| &mut form.target),
            Focus::ReminderText => Some(&mut self.reminder_text),
            Focus::None => None,
        }
    }

    fn begin_city_edit(&mut self) {
        let current = if !self.config.weather_city.trim().is_empty() {
            self.config.weather_city.clone()
        } else {
            self.weather
                .data
                .as_ref()
                .map(|data| data.city.clone())
                .unwrap_or_default()
        };
        self.city_field = Some(TextField::with_text(true, &current));
        self.focus = Focus::City;
    }

    fn cancel_city_edit(&mut self) {
        self.city_field = None;
        if self.focus == Focus::City {
            self.focus = Focus::None;
        }
    }

    fn save_city_edit(&mut self) {
        let Some(field) = self.city_field.take() else {
            return;
        };
        let city = field.edit.text().trim().to_string();
        if self.focus == Focus::City {
            self.focus = Focus::None;
        }
        self.apply_weather_city(city, true);
    }

    /// Aplica una ciudad nueva: actualiza la config, emite el cambio si corresponde y recarga.
    fn apply_weather_city(&mut self, city: String, emit_change: bool) {
        let city = city.trim().to_string();
        let changed = city != self.config.weather_city;
        self.config.weather_city = city;
        if changed && emit_change {
            self.pending_config = Some(self.config.clone());
        }
        self.clear_hover_prefix("extras.weather.city");
        if !self.config.weather_enabled {
            return;
        }
        self.reset_weather_after_city_change();
    }

    fn save_shortcut_form(&mut self) {
        let Some(form) = self.shortcut_form.take() else {
            return;
        };
        let name = form.name.edit.text().trim().to_string();
        let target = form.target.edit.text().trim().to_string();
        if name.is_empty() || target.is_empty() {
            // Entrada incompleta: se conserva el formulario abierto.
            self.shortcut_form = Some(form);
            return;
        }
        let shortcut = Shortcut { name, target };
        match form.editing {
            Some(index) if index < self.shortcuts.len() => self.shortcuts[index] = shortcut,
            _ => self.shortcuts.push(shortcut),
        }
        self.focus = Focus::None;
        self.save_extras();
    }

    fn cancel_shortcut_form(&mut self) {
        self.shortcut_form = None;
        if matches!(self.focus, Focus::ShortcutName | Focus::ShortcutTarget) {
            self.focus = Focus::None;
        }
    }

    fn open_shortcut_form(&mut self, index: Option<usize>) {
        let (name, target) = match index.and_then(|index| self.shortcuts.get(index)) {
            Some(shortcut) => (shortcut.name.as_str(), shortcut.target.as_str()),
            None => ("", ""),
        };
        self.shortcut_form = Some(ShortcutForm {
            name: TextField::with_text(true, name),
            target: TextField::with_text(true, target),
            editing: index,
        });
        self.focus = Focus::ShortcutName;
    }

    fn add_reminder(&mut self, now: i64) {
        let text = reminder_text_of(self.reminder_text.edit.text());
        let deadline_unix = now.saturating_add(self.reminder_selected_secs as i64);
        self.reminders.push(Reminder {
            text,
            deadline_unix,
        });
        self.reminders
            .sort_by_key(|reminder| reminder.deadline_unix);
        self.reminder_text.edit.clear();
        self.save_extras();
    }

    fn adjust_reminder(&mut self, delta_secs: i64) {
        let next = (self.reminder_selected_secs as i128 + delta_secs as i128)
            .clamp(REMINDER_MIN_SECS as i128, REMINDER_MAX_SECS as i128);
        self.reminder_selected_secs = next as u64;
    }

    /// Aplica un clic en coordenadas locales del panel.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let Some(region) = self.hit(x, y) else {
            self.focus = Focus::None;
            return None;
        };
        let id = region.id;
        let extra = region.extra;
        // Los campos de texto cambian el foco sin desenfocarse.
        match id {
            WEATHER_CITY_FIELD => {
                self.focus = Focus::City;
                return None;
            }
            SHORTCUTS_NAME_FIELD => {
                self.focus = Focus::ShortcutName;
                return None;
            }
            SHORTCUTS_TARGET_FIELD => {
                self.focus = Focus::ShortcutTarget;
                return None;
            }
            REMINDERS_TEXT_FIELD => {
                self.focus = Focus::ReminderText;
                return None;
            }
            _ => {}
        }
        self.focus = Focus::None;
        let now = now_unix();
        match id {
            WEATHER_REFRESH => {
                if self.config.weather_enabled {
                    self.refresh_weather();
                }
            }
            WEATHER_CITY_EDIT => {
                if self.config.weather_enabled {
                    self.begin_city_edit();
                }
            }
            WEATHER_CITY_SAVE => self.save_city_edit(),
            WEATHER_CITY_CANCEL => self.cancel_city_edit(),
            WEATHER_CITY_AUTO => {
                if self.config.weather_enabled {
                    self.apply_weather_city(String::new(), true);
                }
            }
            NETWORK_REFRESH => self.refresh_network(),
            SHUTDOWN_PRESET => self.shutdown.set_selected(extra.saturating_mul(60)),
            SHUTDOWN_ADJUST => self.shutdown.adjust(extra as i64),
            SHUTDOWN_START => {
                let _ = self.shutdown.arm(self.shutdown.selected_secs(), now);
            }
            SHUTDOWN_CANCEL => {
                let _ = self.shutdown.cancel();
            }
            STOPWATCH_TOGGLE => self.stopwatch.toggle(),
            STOPWATCH_LAP => {
                if self.stopwatch.is_running() {
                    self.stopwatch.lap();
                    self.stopwatch_scroll = 0.0;
                }
            }
            STOPWATCH_RESET => {
                self.stopwatch.reset();
                self.stopwatch_scroll = 0.0;
            }
            REMINDERS_PRESET => {
                self.reminder_selected_secs = clamp_reminder_secs(extra.saturating_mul(60));
            }
            REMINDERS_ADJUST => self.adjust_reminder(extra as i64),
            REMINDERS_ADD => self.add_reminder(now),
            REMINDERS_CANCEL => {
                let index = extra as usize;
                if index < self.reminders.len() {
                    self.reminders.remove(index);
                    self.save_extras();
                }
            }
            REMINDERS_DISMISS => self.alert_banner = None,
            SHORTCUTS_ADD => {
                if self.shortcut_form.is_none() {
                    self.open_shortcut_form(None);
                }
            }
            SHORTCUTS_OPEN => {
                if let Some(shortcut) = self.shortcuts.get(extra as usize) {
                    let target = shortcut.target.clone();
                    let _ = (self.launcher)(&target);
                }
            }
            SHORTCUTS_EDIT => {
                let index = extra as usize;
                if index < self.shortcuts.len() {
                    self.open_shortcut_form(Some(index));
                }
            }
            SHORTCUTS_DELETE => {
                let index = extra as usize;
                if index < self.shortcuts.len() {
                    self.shortcuts.remove(index);
                    if self
                        .shortcut_form
                        .as_ref()
                        .and_then(|form| form.editing)
                        .is_some_and(|editing| editing == index)
                    {
                        self.cancel_shortcut_form();
                    }
                    self.save_extras();
                }
            }
            SHORTCUTS_SAVE => self.save_shortcut_form(),
            SHORTCUTS_CANCEL => self.cancel_shortcut_form(),
            _ => {}
        }
        self.hover = None;
        None
    }

    fn map_edit_key(vk: u32) -> Option<Key> {
        match vk {
            0x08 => Some(Key::Backspace),
            0x2E => Some(Key::Delete),
            0x25 => Some(Key::Left),
            0x27 => Some(Key::Right),
            0x24 => Some(Key::Home),
            0x23 => Some(Key::End),
            _ => None,
        }
    }

    /// Teclado: edición en el campo con foco, atajos y scroll con flechas/RePág/AvPág/Inicio/Fin.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match self.focus {
            Focus::City => {
                if vk == 0x1B {
                    self.cancel_city_edit();
                    return true;
                }
                if vk == 0x0D {
                    self.save_city_edit();
                    return true;
                }
                return self.edit_key(vk, ctrl, shift);
            }
            Focus::ShortcutName | Focus::ShortcutTarget => {
                if vk == 0x1B {
                    self.cancel_shortcut_form();
                    return true;
                }
                if vk == 0x09 {
                    self.focus = if self.focus == Focus::ShortcutName {
                        Focus::ShortcutTarget
                    } else {
                        Focus::ShortcutName
                    };
                    return true;
                }
                if vk == 0x0D {
                    if self.focus == Focus::ShortcutName {
                        self.focus = Focus::ShortcutTarget;
                    } else {
                        self.save_shortcut_form();
                    }
                    return true;
                }
                return self.edit_key(vk, ctrl, shift);
            }
            Focus::ReminderText => {
                if vk == 0x1B || vk == 0x0D {
                    self.focus = Focus::None;
                    return true;
                }
                return self.edit_key(vk, ctrl, shift);
            }
            Focus::None => {}
        }
        if ctrl || shift {
            return false;
        }
        let page = (self.last_height - 40.0).max(60.0);
        match vk {
            0x26 => self.scroll_to(self.scroll - 60.0),
            0x28 => self.scroll_to(self.scroll + 60.0),
            0x21 => self.scroll_to(self.scroll - page),
            0x22 => self.scroll_to(self.scroll + page),
            0x24 => self.scroll_to(0.0),
            0x23 => self.scroll_to(self.max_scroll()),
            _ => false,
        }
    }

    fn edit_key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if ctrl && !shift {
            match vk {
                0x41 => {
                    return self
                        .editing_field_mut()
                        .is_some_and(|field| field.edit.select_all());
                }
                0x5A => {
                    return self
                        .editing_field_mut()
                        .is_some_and(|field| field.edit.undo());
                }
                0x59 => {
                    return self
                        .editing_field_mut()
                        .is_some_and(|field| field.edit.redo());
                }
                // Copiar, cortar y pegar los coordina la aplicación con copy()/paste().
                0x43 | 0x58 | 0x56 => return false,
                _ => {}
            }
        }
        let Some(key) = Self::map_edit_key(vk) else {
            return false;
        };
        self.editing_field_mut()
            .is_some_and(|field| field.edit.key(key, ctrl, shift))
    }

    /// Inserta un carácter en el campo con foco.
    pub fn char_input(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        self.editing_field_mut()
            .is_some_and(|field| field.edit.insert_char(ch))
    }

    /// Pega texto en el campo con foco.
    pub fn paste(&mut self, text: &str) -> bool {
        self.editing_field_mut()
            .is_some_and(|field| field.edit.paste(text))
    }

    /// Texto seleccionado en el campo con foco.
    pub fn copy(&self) -> Option<String> {
        match self.focus {
            Focus::City => self.city_field.as_ref().and_then(|field| field.edit.copy()),
            Focus::ShortcutName => self
                .shortcut_form
                .as_ref()
                .and_then(|form| form.name.edit.copy()),
            Focus::ShortcutTarget => self
                .shortcut_form
                .as_ref()
                .and_then(|form| form.target.edit.copy()),
            Focus::ReminderText => self.reminder_text.edit.copy(),
            Focus::None => None,
        }
    }

    // --- Dibujo ---

    /// Dibuja el panel como ventana independiente (limpia con el fondo de ventana).
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_view(painter, theme, size)
    }

    /// Dibuja la vista embebida en la isla, sin limpiar el fondo de vidrio.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        self.draw_view(painter, theme, size)
    }

    fn draw_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        let (width, height) = size;
        self.hits.clear();
        self.last_height = height.max(0.0);
        if !width.is_finite() || !height.is_finite() || width < 120.0 || height < 100.0 {
            return Ok(());
        }
        let now = now_unix();
        self.shutdown.tick(now);
        if self.config.reminders_enabled {
            self.expire_reminders(now);
        }

        let cards = self.card_heights();
        if cards.is_empty() {
            self.content_height = 0.0;
            self.scroll = 0.0;
            return self.draw_empty_state(painter, theme, width, height);
        }
        let gap = CARD_GAP;
        let total: f32 = cards.iter().map(|(_, h)| *h).sum::<f32>()
            + gap * (cards.len().saturating_sub(1)) as f32;
        self.content_height = total;
        let max_scroll = (total - height).max(0.0);
        if self.scroll > max_scroll || !self.scroll.is_finite() {
            self.scroll = max_scroll;
        }
        if self.scroll < 0.0 {
            self.scroll = 0.0;
        }
        let scroll = self.scroll;
        let viewport = Rect::new(0.0, 0.0, width, height);
        let card_w = (width
            - if total > height + 0.5 {
                SCROLL_RESERVE
            } else {
                0.0
            })
        .max(0.0);

        painter.push_clip(viewport);
        let mut y = -scroll;
        for (widget, h) in cards {
            let rect = Rect::new(0.0, y, card_w, h);
            if y + h > 0.0 && y < height {
                match widget {
                    Widget::Weather => {
                        self.draw_weather_card(painter, theme, rect, viewport, now)?
                    }
                    Widget::Network => self.draw_network_card(painter, theme, rect, viewport)?,
                    Widget::Shutdown => {
                        self.draw_shutdown_card(painter, theme, rect, viewport, now)?
                    }
                    Widget::Stopwatch => {
                        self.draw_stopwatch_card(painter, theme, rect, viewport)?
                    }
                    Widget::Reminders => {
                        self.draw_reminders_card(painter, theme, rect, viewport, now)?
                    }
                    Widget::Shortcuts => {
                        self.draw_shortcuts_card(painter, theme, rect, viewport)?
                    }
                }
            }
            y += h + gap;
        }
        painter.pop_clip();

        if total > height + 0.5 {
            self.draw_scrollbar(painter, theme, width, height, scroll, max_scroll, total)?;
        }
        Ok(())
    }

    fn draw_empty_state(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Result<()> {
        let card_w = width.min(440.0);
        let rect = Rect::new(
            (width - card_w) / 2.0,
            (height - 140.0).max(0.0) / 2.0,
            card_w,
            140.0,
        );
        widgets::glass_card(painter, theme, rect, CARD_RADIUS, None)?;
        let cx = rect.x + rect.w / 2.0;
        let cy = rect.y + 44.0;
        // Icono sencillo de cuadrícula (cuatro cuadraditos) como emblema de Varios.
        for (dx, dy) in [
            (-15.0_f32, -15.0_f32),
            (3.0, -15.0),
            (-15.0, 3.0),
            (3.0, 3.0),
        ] {
            painter.rounded_rect(Rect::new(cx + dx, cy + dy, 12.0, 12.0), 3.5, theme.muted)?;
        }
        let text = tr(
            "extras.empty",
            "No hay widgets activos en Varios. Actívalos en Ajustes.",
        );
        painter.text(
            &text,
            Rect::new(rect.x + 20.0, rect.y + 80.0, (rect.w - 40.0).max(0.0), 22.0),
            TextStyle::new(12.5, 500, theme.muted, Align::Center),
        )?;
        painter.text(
            &tr("extras.empty_hint", "Ajustes → Varios"),
            Rect::new(
                rect.x + 20.0,
                rect.y + 102.0,
                (rect.w - 40.0).max(0.0),
                18.0,
            ),
            TextStyle::new(11.0, 400, theme.muted_faint, Align::Center),
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scrollbar(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
        scroll: f32,
        max_scroll: f32,
        total: f32,
    ) -> Result<()> {
        let track = Rect::new(width - 5.0, 2.0, 3.0, (height - 4.0).max(0.0));
        painter.rounded_rect(track, 1.5, theme.glass)?;
        if total <= 0.0 {
            return Ok(());
        }
        let thumb_h = (track.h * height / total).clamp(24.0, track.h);
        let travel = (track.h - thumb_h).max(0.0);
        let fraction = if max_scroll > 0.0 {
            (scroll / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb = Rect::new(track.x, track.y + travel * fraction, track.w, thumb_h);
        painter.rounded_rect(thumb, 1.5, theme.muted)
    }

    fn weather_height(&self) -> f32 {
        let editor = if self.city_field.is_some() { 38.0 } else { 0.0 };
        if self.weather.data.is_some() {
            let status = if self.weather.loading || self.weather.offline {
                22.0
            } else {
                0.0
            };
            154.0 + status + editor
        } else {
            208.0 + editor
        }
    }

    fn shutdown_height(&self) -> f32 {
        if self.shutdown.last_error().is_some() {
            248.0
        } else {
            208.0
        }
    }

    fn stopwatch_height(&self) -> f32 {
        if self.stopwatch.laps().is_empty() {
            100.0
        } else {
            208.0
        }
    }

    fn reminders_height(&self) -> f32 {
        let banner = if self.alert_banner.is_some() {
            48.0
        } else {
            0.0
        };
        let list = if self.reminders.is_empty() {
            18.0
        } else {
            self.reminders.len() as f32 * 32.0
        };
        170.0 + banner + list
    }

    fn shortcuts_height(&self) -> f32 {
        let form = if self.shortcut_form.is_some() {
            78.0
        } else {
            0.0
        };
        let list = if self.shortcuts.is_empty() {
            32.0
        } else {
            self.shortcuts.len() as f32 * 40.0
        };
        54.0 + form + list
    }

    fn card_heights(&self) -> Vec<(Widget, f32)> {
        let mut cards = Vec::new();
        if self.config.weather_enabled {
            cards.push((Widget::Weather, self.weather_height()));
        }
        if self.config.network_enabled {
            cards.push((Widget::Network, 106.0));
        }
        if self.config.shutdown_enabled {
            cards.push((Widget::Shutdown, self.shutdown_height()));
        }
        if self.config.stopwatch_enabled {
            cards.push((Widget::Stopwatch, self.stopwatch_height()));
        }
        if self.config.reminders_enabled {
            cards.push((Widget::Reminders, self.reminders_height()));
        }
        if self.config.shortcuts_enabled {
            cards.push((Widget::Shortcuts, self.shortcuts_height()));
        }
        cards
    }

    fn record(
        &mut self,
        painter: &mut Painter<'_>,
        id: &'static str,
        rect: Rect,
        extra: u64,
        viewport: Rect,
    ) {
        let left = rect.x.max(viewport.x);
        let right = (rect.x + rect.w).min(viewport.x + viewport.w);
        let top = rect.y.max(viewport.y);
        let bottom = (rect.y + rect.h).min(viewport.y + viewport.h);
        if right <= left || bottom <= top {
            return;
        }
        let clipped = Rect::new(left, top, right - left, bottom - top);
        painter.region_with(id, clipped, extra);
        self.hits.push(Region {
            id,
            rect: clipped,
            extra,
        });
    }

    fn card_frame(&mut self, painter: &mut Painter<'_>, theme: &Theme, rect: Rect) -> Result<()> {
        widgets::glass_card(painter, theme, rect, CARD_RADIUS, None)
    }

    fn draw_weather_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
        now: i64,
    ) -> Result<()> {
        self.card_frame(painter, theme, rect)?;
        let x = rect.x + PAD_X;
        let w = (rect.w - PAD_X * 2.0).max(0.0);
        if w < 120.0 {
            return Ok(());
        }
        let top = rect.y + PAD_TOP;
        let data = self.weather.data.clone();
        let loading = self.weather.loading;
        let offline = self.weather.offline;
        let error = self.weather.error.clone();
        let phase = self.weather.phase;
        let hover = self.hover;
        let editing = self.city_field.is_some();
        let manual = !self.config.weather_city.trim().is_empty();

        // Cabecera: título, ciudad y botones (Actualizar, Cambiar ciudad, Automática).
        let auto_w = 84.0;
        let edit_w = 108.0;
        let refresh_w = 86.0;
        let btn_gap = 6.0;
        let refresh_rect = Rect::new(x + w - refresh_w, top, refresh_w, 26.0);
        let edit_rect = Rect::new(refresh_rect.x - btn_gap - edit_w, top, edit_w, 26.0);
        let auto_rect = Rect::new(edit_rect.x - btn_gap - auto_w, top, auto_w, 26.0);
        let buttons_left = if manual { auto_rect.x } else { edit_rect.x };
        let title_w = (buttons_left - btn_gap - x).max(0.0);
        painter.text(
            &tr("extras.weather.title", "Clima"),
            Rect::new(x, top, title_w.min(120.0), 26.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        let title_w_measured =
            painter.measure_text(&tr("extras.weather.title", "Clima"), 13.5, 600);
        let city_x = x + title_w_measured + 8.0;
        let city_w = (x + title_w - city_x).max(0.0);
        let city_text = data
            .as_ref()
            .map(|value| value.city.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                if manual {
                    self.config.weather_city.clone()
                } else if loading {
                    tr("extras.weather.detect_city", "Detectando ubicación…")
                } else {
                    tr("extras.weather.auto_location", "Ubicación automática")
                }
            });
        let city = ellipsize(painter, &city_text, 11.5, 500, city_w);
        painter.text(
            &city,
            Rect::new(city_x, top, city_w, 26.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
        let refresh_hover = hover == Some((WEATHER_REFRESH, 0));
        draw_pill(
            painter,
            theme,
            refresh_rect,
            &tr("extras.weather.refresh", "Actualizar"),
            ButtonStyle::Secondary,
            refresh_hover,
            11.0,
        )?;
        self.record(painter, WEATHER_REFRESH, refresh_rect, 0, viewport);
        let edit_hover = hover == Some((WEATHER_CITY_EDIT, 0));
        draw_pill(
            painter,
            theme,
            edit_rect,
            &tr("extras.weather.city_edit", "Cambiar ciudad"),
            ButtonStyle::Secondary,
            edit_hover,
            11.0,
        )?;
        self.record(painter, WEATHER_CITY_EDIT, edit_rect, 0, viewport);
        if manual {
            let auto_hover = hover == Some((WEATHER_CITY_AUTO, 0));
            draw_pill(
                painter,
                theme,
                auto_rect,
                &tr("extras.weather.city_auto", "Automática"),
                ButtonStyle::Chip,
                auto_hover,
                11.0,
            )?;
            self.record(painter, WEATHER_CITY_AUTO, auto_rect, 0, viewport);
        }

        let mut content_top = top + 26.0 + 8.0;
        if editing {
            let save_w = 78.0;
            let cancel_w = 82.0;
            let field_rect = Rect::new(
                x,
                content_top,
                (w - save_w - cancel_w - 12.0).max(0.0),
                32.0,
            );
            let focused = self.focus == Focus::City;
            let placeholder = tr(
                "extras.weather.city_placeholder",
                "Ciudad (vacío = automática)",
            );
            if let Some(field) = &mut self.city_field {
                field.draw(
                    painter,
                    theme,
                    WEATHER_CITY_FIELD,
                    field_rect,
                    focused,
                    Some(&placeholder),
                )?;
            }
            self.hits.push(Region {
                id: WEATHER_CITY_FIELD,
                rect: field_rect,
                extra: 0,
            });
            let save_rect = Rect::new(field_rect.x + field_rect.w + 6.0, content_top, save_w, 32.0);
            let cancel_rect =
                Rect::new(save_rect.x + save_rect.w + 6.0, content_top, cancel_w, 32.0);
            draw_pill(
                painter,
                theme,
                save_rect,
                &tr("common.save", "Guardar"),
                ButtonStyle::Primary,
                hover == Some((WEATHER_CITY_SAVE, 0)),
                11.5,
            )?;
            self.record(painter, WEATHER_CITY_SAVE, save_rect, 0, viewport);
            draw_pill(
                painter,
                theme,
                cancel_rect,
                &tr("common.cancel", "Cancelar"),
                ButtonStyle::Secondary,
                hover == Some((WEATHER_CITY_CANCEL, 0)),
                11.5,
            )?;
            self.record(painter, WEATHER_CITY_CANCEL, cancel_rect, 0, viewport);
            content_top += 38.0;
        }

        let has_data = data.is_some();
        let content_h = if has_data { 96.0 } else { 150.0 };
        let content_bottom = content_top + content_h;
        match (data, loading, error) {
            (Some(data), _, _) => {
                self.draw_weather_data(
                    painter,
                    theme,
                    x,
                    w,
                    content_top,
                    content_bottom,
                    &data,
                    loading,
                    offline,
                    phase,
                    now,
                )?;
            }
            (None, true, _) => {
                let cx = x + w / 2.0;
                let cy = content_top + content_h / 2.0 - 12.0;
                draw_spinner(painter, (cx, cy), 12.0, phase, 2.4, theme.load)?;
                painter.text(
                    &tr("extras.weather.updating", "Actualizando…"),
                    Rect::new(x, cy + 20.0, w, 20.0),
                    TextStyle::new(12.5, 500, theme.muted, Align::Center),
                )?;
            }
            (None, false, Some(_)) => {
                let cx = x + w / 2.0;
                let mut y = content_top + 7.0;
                draw_weather_icon(
                    painter,
                    theme,
                    Rect::new(cx - 24.0, y, 48.0, 48.0),
                    WeatherCondition::Unknown,
                )?;
                y += 54.0;
                let title = ellipsize(
                    painter,
                    &tr("extras.weather.error_title", "No se pudo obtener el clima"),
                    13.0,
                    600,
                    w,
                );
                painter.text(
                    &title,
                    Rect::new(x, y, w, 20.0),
                    TextStyle::new(13.0, 600, theme.text, Align::Center),
                )?;
                y += 21.0;
                let hint = ellipsize(
                    painter,
                    &tr(
                        "extras.weather.error_hint",
                        "Comprueba la conexión o cambia la ciudad.",
                    ),
                    11.5,
                    400,
                    w,
                );
                painter.text(
                    &hint,
                    Rect::new(x, y, w, 17.0),
                    TextStyle::new(11.5, 400, theme.muted, Align::Center),
                )?;
                y += 26.0;
                let retry_w = 112.0_f32.min(w);
                let retry = Rect::new(cx - retry_w / 2.0, y, retry_w, 30.0);
                draw_pill(
                    painter,
                    theme,
                    retry,
                    &tr("extras.weather.retry", "Reintentar"),
                    ButtonStyle::Primary,
                    hover == Some((WEATHER_REFRESH, 0)),
                    12.0,
                )?;
                self.record(painter, WEATHER_REFRESH, retry, 0, viewport);
            }
            (None, false, None) => {
                painter.text(
                    &tr("extras.weather.empty", "Sin datos del clima"),
                    Rect::new(x, content_top + content_h / 2.0 - 10.0, w, 20.0),
                    TextStyle::new(12.5, 400, theme.muted, Align::Center),
                )?;
            }
        }

        if has_data && (loading || offline) {
            let status_y = content_bottom + 6.0;
            if loading {
                let center = (x + 6.0, status_y + 8.0);
                draw_spinner(painter, center, 5.0, phase, 1.8, theme.load)?;
                painter.text(
                    &tr("extras.weather.updating", "Actualizando…"),
                    Rect::new(x + 16.0, status_y, (w - 16.0).max(0.0), 16.0),
                    TextStyle::new(11.0, 500, theme.muted, Align::Left),
                )?;
            } else if let Some(data) = &self.weather.data {
                let dot = Rect::new(x + 2.0, status_y + 5.0, 6.0, 6.0);
                painter.rounded_rect(dot, 3.0, theme.warning())?;
                let minutes = cache_age_minutes(data, now).max(0);
                let text = tr(
                    "extras.weather.offline",
                    "Datos de hace {min} min · sin conexión",
                )
                .replace("{min}", &minutes.to_string());
                let text = ellipsize(painter, &text, 11.0, 500, (w - 16.0).max(0.0));
                painter.text(
                    &text,
                    Rect::new(x + 15.0, status_y, (w - 15.0).max(0.0), 16.0),
                    TextStyle::new(11.0, 500, theme.muted, Align::Left),
                )?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_weather_data(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        w: f32,
        top: f32,
        bottom: f32,
        data: &WeatherData,
        loading: bool,
        offline: bool,
        phase: f32,
        now: i64,
    ) -> Result<()> {
        let _ = (loading, offline, phase, now);
        let left_w = (w * 0.54).max(0.0);
        let gap = 16.0;
        let right_x = x + left_w + gap;
        let right_w = (w - left_w - gap).max(0.0);
        let height = bottom - top;

        // Columna izquierda: héroe + métricas.
        let icon_side = 56.0_f32.min(height);
        draw_weather_icon(
            painter,
            theme,
            Rect::new(x, top, icon_side, icon_side),
            WeatherCondition::from_code(data.code),
        )?;
        let text_x = x + icon_side + 8.0;
        let text_w = (x + left_w - text_x).max(0.0);
        painter.text(
            &format_temp(data.temp_c),
            Rect::new(text_x, top, text_w, 38.0),
            TextStyle::new(34.0, 700, theme.text, Align::Left),
        )?;
        let condition = ellipsize(
            painter,
            &WeatherCondition::from_code(data.code).label(),
            11.5,
            500,
            text_w,
        );
        painter.text(
            &condition,
            Rect::new(text_x + 1.0, top + 37.0, text_w, 16.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
        let metrics_y = top + 62.0;
        let cols = [
            (
                tr("extras.weather.feels", "Sensación"),
                format_temp(data.feels_like_c),
            ),
            (
                tr("extras.weather.humidity", "Humedad"),
                format_humidity(data.humidity),
            ),
            (
                tr("extras.weather.wind", "Viento"),
                format_wind(data.wind_kmh),
            ),
        ];
        let col_w = left_w / 3.0;
        for (index, (label, value)) in cols.iter().enumerate() {
            let cx = x + col_w * index as f32;
            painter.text(
                &label.to_uppercase(),
                Rect::new(cx, metrics_y, (col_w - 4.0).max(0.0), 12.0),
                TextStyle::new(8.5, 600, theme.muted, Align::Left),
            )?;
            painter.text(
                value,
                Rect::new(cx, metrics_y + 12.0, (col_w - 4.0).max(0.0), 17.0),
                TextStyle::new(11.5, 600, theme.text, Align::Left),
            )?;
        }

        // Separador vertical y pronóstico a la derecha.
        if right_w > 80.0 {
            painter.rounded_rect(
                Rect::new(
                    x + left_w + gap / 2.0 - 0.5,
                    top + 4.0,
                    1.0,
                    (height - 8.0).max(0.0),
                ),
                0.5,
                theme.line,
            )?;
            let days: Vec<&DailyForecast> = data.daily.iter().take(4).collect();
            if days.is_empty() {
                painter.text(
                    &tr("extras.weather.no_forecast", "Sin pronóstico"),
                    Rect::new(right_x, top, right_w, height),
                    TextStyle::new(11.0, 400, theme.muted, Align::Center),
                )?;
            } else {
                let slot_w = right_w / 4.0;
                let start_x = right_x + (right_w - slot_w * days.len() as f32) / 2.0;
                let row_y = top + ((height - 56.0) / 2.0).max(0.0);
                for (index, day) in days.iter().enumerate() {
                    let sx = start_x + slot_w * index as f32;
                    let label = ellipsize(
                        painter,
                        &forecast_day_label(&day.date, index),
                        10.0,
                        600,
                        (slot_w - 2.0).max(0.0),
                    );
                    painter.text(
                        &label,
                        Rect::new(sx, row_y, slot_w, 13.0),
                        TextStyle::new(10.0, 600, theme.muted, Align::Center),
                    )?;
                    let mini = 24.0_f32.min((slot_w - 2.0).max(12.0));
                    draw_weather_icon(
                        painter,
                        theme,
                        Rect::new(sx + (slot_w - mini) / 2.0, row_y + 15.0, mini, mini),
                        WeatherCondition::from_code(day.code),
                    )?;
                    let temps = format!("{} / {}", format_temp(day.max_c), format_temp(day.min_c));
                    let temps = ellipsize(painter, &temps, 10.5, 500, (slot_w - 2.0).max(0.0));
                    painter.text(
                        &temps,
                        Rect::new(sx, row_y + 41.0, slot_w, 15.0),
                        TextStyle::new(10.5, 500, theme.text, Align::Center),
                    )?;
                }
            }
        }
        Ok(())
    }

    fn draw_network_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
    ) -> Result<()> {
        self.card_frame(painter, theme, rect)?;
        let x = rect.x + PAD_X;
        let w = (rect.w - PAD_X * 2.0).max(0.0);
        if w < 120.0 {
            return Ok(());
        }
        let top = rect.y + PAD_TOP;
        let data = self.network.data.clone();
        let loading = self.network.loading;
        let hover = self.hover;

        let refresh_w = 86.0;
        let refresh_rect = Rect::new(x + w - refresh_w, top, refresh_w, 26.0);
        let title_w = 52.0;
        painter.text(
            &tr("extras.network.title", "Red"),
            Rect::new(x, top, title_w, 26.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;

        // Indicador de estado de conexión junto al título.
        let (status_text, status_color) = match (&data, loading) {
            (Some(info), _) if info.online => {
                (tr("extras.network.online", "Conectado"), theme.success())
            }
            (Some(_), _) => (tr("extras.network.offline", "Sin conexión"), theme.danger),
            (None, true) => (tr("extras.network.checking", "Comprobando…"), theme.muted),
            (None, false) => (tr("extras.network.offline", "Sin conexión"), theme.danger),
        };
        let status_x = x + title_w + 8.0;
        let status_w = (refresh_rect.x - 8.0 - status_x).max(0.0);
        let dot = Rect::new(status_x + 2.0, top + 10.0, 6.0, 6.0);
        painter.rounded_rect(dot, 3.0, status_color)?;
        let status = ellipsize(painter, &status_text, 11.0, 600, (status_w - 14.0).max(0.0));
        painter.text(
            &status,
            Rect::new(status_x + 13.0, top, (status_w - 13.0).max(0.0), 26.0),
            TextStyle::new(11.0, 600, status_color, Align::Left),
        )?;

        let hovered = hover == Some((NETWORK_REFRESH, 0));
        draw_pill(
            painter,
            theme,
            refresh_rect,
            &tr("extras.network.refresh", "Actualizar"),
            ButtonStyle::Secondary,
            hovered,
            11.0,
        )?;
        self.record(painter, NETWORK_REFRESH, refresh_rect, 0, viewport);

        let body_y = top + 26.0 + 10.0;
        let body_h = 46.0;
        if data.is_none() && loading {
            let cx = x + w / 2.0;
            let cy = body_y + body_h / 2.0;
            draw_spinner(painter, (cx - 50.0, cy), 6.0, 0.2, 1.8, theme.load)?;
            painter.text(
                &tr("extras.network.updating", "Consultando la red…"),
                Rect::new(cx - 38.0, cy - 10.0, 200.0, 20.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
            return Ok(());
        }
        let dash = "—".to_string();
        let local = data
            .as_ref()
            .map(|info| info.local_ip.clone())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| dash.clone());
        let public = data
            .as_ref()
            .map(|info| info.public_ip.clone())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| dash.clone());
        let (adapter, kind) = match &data {
            Some(info) => {
                let adapter = if info.adapter.trim().is_empty() {
                    dash.clone()
                } else {
                    info.adapter.clone()
                };
                let kind = info.adapter_kind.label();
                (adapter, kind)
            }
            None => (dash.clone(), String::new()),
        };
        let col_gap = 18.0;
        let col_w = ((w - col_gap * 2.0) / 3.0).max(0.0);
        let entries = [
            (
                tr("extras.network.local_ip", "IP local"),
                local,
                String::new(),
            ),
            (
                tr("extras.network.public_ip", "IP pública"),
                public,
                String::new(),
            ),
            (tr("extras.network.adapter", "Adaptador"), adapter, kind),
        ];
        for (index, (label, value, extra)) in entries.iter().enumerate() {
            let cx = x + (col_w + col_gap) * index as f32;
            painter.text(
                &label.to_uppercase(),
                Rect::new(cx, body_y, col_w, 12.0),
                TextStyle::new(8.5, 600, theme.muted, Align::Left),
            )?;
            let value = ellipsize(painter, value, 13.0, 600, col_w);
            painter.text(
                &value,
                Rect::new(cx, body_y + 13.0, col_w, 18.0),
                TextStyle::new(13.0, 600, theme.text, Align::Left),
            )?;
            if !extra.is_empty() {
                let extra_text = ellipsize(painter, extra, 10.5, 400, col_w);
                painter.text(
                    &extra_text,
                    Rect::new(cx, body_y + 31.0, col_w, 14.0),
                    TextStyle::new(10.5, 400, theme.muted, Align::Left),
                )?;
            }
        }
        if data.is_none() && !loading {
            let msg = tr("extras.network.unavailable", "No se pudo consultar la red.");
            painter.text(
                &msg,
                Rect::new(x, body_y, w, 20.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
        }
        Ok(())
    }

    fn draw_shutdown_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
        now: i64,
    ) -> Result<()> {
        self.card_frame(painter, theme, rect)?;
        let x = rect.x + PAD_X + 2.0;
        let w = (rect.w - (PAD_X + 2.0) * 2.0).max(0.0);
        if w < 140.0 {
            return Ok(());
        }
        let top = rect.y + 14.0;
        let bottom = rect.y + rect.h - 14.0;
        let hover = self.hover;
        let active = self.shutdown.active();
        let firing = self.shutdown.is_firing();
        let selected = self.shutdown.selected_secs();
        let error = self.shutdown.last_error().cloned();

        painter.text(
            &tr("extras.shutdown.title", "Apagar el equipo"),
            Rect::new(x, top, (w - 24.0).max(0.0), 22.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        painter.icon(
            ICON_POWER,
            Rect::new(x + w - 20.0, top, 20.0, 22.0),
            13.0,
            theme.muted,
            Align::Center,
        )?;

        match active {
            Some(_active) if firing => {
                let middle = (top + 22.0 + bottom) / 2.0;
                painter.text(
                    &tr("extras.shutdown.firing", "Apagando…"),
                    Rect::new(x, middle - 30.0, w, 40.0),
                    TextStyle::new(26.0, 700, theme.danger, Align::Center),
                )?;
                painter.text(
                    &tr("extras.shutdown.firing_hint", "El equipo se está apagando…"),
                    Rect::new(x, middle + 12.0, w, 18.0),
                    TextStyle::new(11.5, 400, theme.muted, Align::Center),
                )?;
                widgets::progress_colored(
                    painter,
                    Rect::new(x, middle + 38.0, w, 5.0),
                    Some(1.0),
                    0.0,
                    theme.glass_strong,
                    theme.danger,
                )?;
            }
            Some(active) => {
                self.draw_shutdown_active(
                    painter, theme, x, w, top, bottom, active, now, error, hover, viewport,
                )?;
            }
            None => {
                self.draw_shutdown_idle(
                    painter, theme, x, w, top, bottom, selected, error, hover, viewport,
                )?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shutdown_idle(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        w: f32,
        top: f32,
        bottom: f32,
        selected: u64,
        error: Option<ShutdownError>,
        hover: Option<(&'static str, u64)>,
        viewport: Rect,
    ) -> Result<()> {
        let subtitle = ellipsize(
            painter,
            &tr(
                "extras.shutdown.subtitle",
                "Programa el apagado automático del equipo.",
            ),
            11.0,
            400,
            w,
        );
        painter.text(
            &subtitle,
            Rect::new(x, top + 25.0, w, 15.0),
            TextStyle::new(11.0, 400, theme.muted, Align::Left),
        )?;

        let button_h = 36.0;
        let button_rect = Rect::new(x, bottom - button_h, w, button_h);
        let error_h = if error.is_some() { 32.0 } else { 0.0 };
        let error_y = button_rect.y - 8.0 - error_h;
        let block_top = top + 48.0;
        let block_bottom = if error.is_some() {
            error_y - 10.0
        } else {
            button_rect.y - 10.0
        };
        let block_h = 30.0 + 14.0 + 32.0;
        let start_y = block_top + ((block_bottom - block_top - block_h) / 2.0).max(0.0);

        // Chips de presets (15 min, 30 min, 1 h, 2 h).
        let count = PRESETS_MIN.len();
        let gap = 6.0;
        let chip_w = ((w - gap * (count - 1) as f32) / count as f32).max(0.0);
        for (index, minutes) in PRESETS_MIN.iter().enumerate() {
            let chip = Rect::new(x + (chip_w + gap) * index as f32, start_y, chip_w, 30.0);
            let value = minutes * 60;
            let is_selected = selected == value;
            let is_hovered = hover == Some((SHUTDOWN_PRESET, *minutes));
            let style = if is_selected {
                ButtonStyle::ChipOn
            } else {
                ButtonStyle::Chip
            };
            draw_pill(
                painter,
                theme,
                chip,
                &format_duration_short(value),
                style,
                is_hovered,
                11.0,
            )?;
            self.record(painter, SHUTDOWN_PRESET, chip, *minutes, viewport);
        }

        // Stepper: -5 min, duración elegida, +5 min.
        let step_y = start_y + 30.0 + 14.0;
        let step_w = 86.0_f32.min((w - 120.0) / 2.0).max(0.0);
        let minus = Rect::new(x, step_y, step_w, 32.0);
        let plus = Rect::new(x + w - step_w, step_y, step_w, 32.0);
        let can_minus = selected > crate::shutdown::MIN_SECS;
        let can_plus = selected < crate::shutdown::MAX_SECS;
        for (rect, delta, label, enabled) in [
            (minus, -(ADJUST_STEP_SECS as i64), "-5 min", can_minus),
            (plus, ADJUST_STEP_SECS as i64, "+5 min", can_plus),
        ] {
            let hovered = hover == Some((SHUTDOWN_ADJUST, delta as u64));
            draw_pill(
                painter,
                theme,
                rect,
                label,
                ButtonStyle::Secondary,
                hovered && enabled,
                10.5,
            )?;
            if enabled {
                self.record(painter, SHUTDOWN_ADJUST, rect, delta as u64, viewport);
            } else {
                // Sin región si está en el límite; se atenúa el texto.
                let dim = ellipsize(painter, label, 10.5, 600, (rect.w - 8.0).max(0.0));
                painter.text(
                    &dim,
                    rect,
                    TextStyle::new(10.5, 600, theme.muted_faint, Align::Center),
                )?;
            }
        }
        let value_w = (w - step_w * 2.0 - 8.0).max(0.0);
        let value_label = ellipsize(
            painter,
            &format_duration_short(selected),
            14.0,
            600,
            value_w,
        );
        painter.text(
            &value_label,
            Rect::new(x + step_w + 4.0, step_y, value_w, 32.0),
            TextStyle::new(14.0, 600, theme.text, Align::Center),
        )?;

        if let Some(error) = &error {
            draw_shutdown_error(painter, theme, Rect::new(x, error_y, w, error_h), error)?;
        }
        let label = tr("extras.shutdown.schedule", "Programar apagado");
        draw_pill(
            painter,
            theme,
            button_rect,
            &label,
            ButtonStyle::Primary,
            hover == Some((SHUTDOWN_START, 0)),
            12.5,
        )?;
        self.record(painter, SHUTDOWN_START, button_rect, 0, viewport);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shutdown_active(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        w: f32,
        top: f32,
        bottom: f32,
        active: ActiveShutdown,
        now: i64,
        error: Option<ShutdownError>,
        hover: Option<(&'static str, u64)>,
        viewport: Rect,
    ) -> Result<()> {
        let remaining = self.shutdown.remaining_secs(now);
        let fraction = self.shutdown.progress(now);
        let countdown_y = top + 26.0;
        painter.text(
            &format_countdown(remaining),
            Rect::new(x, countdown_y, w, 46.0),
            TextStyle::mono(34.0, 700, theme.text, Align::Center),
        )?;
        let at_text = tr("extras.shutdown.at", "El equipo se apagará a las {time}")
            .replace("{time}", &format_deadline_hms(active.deadline_unix));
        let at_text = ellipsize(painter, &at_text, 11.5, 400, w);
        painter.text(
            &at_text,
            Rect::new(x, countdown_y + 48.0, w, 18.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Center),
        )?;
        widgets::progress_colored(
            painter,
            Rect::new(x, countdown_y + 78.0, w, 6.0),
            Some(fraction),
            0.0,
            theme.glass_strong,
            theme.load,
        )?;

        let button_h = 34.0;
        let cancel = Rect::new(x, bottom - button_h, w, button_h);
        if let Some(error) = &error {
            let error_rect = Rect::new(x, cancel.y - 8.0 - 32.0, w, 32.0);
            draw_shutdown_error(painter, theme, error_rect, error)?;
        }
        draw_pill(
            painter,
            theme,
            cancel,
            &tr("extras.shutdown.cancel", "Cancelar apagado"),
            ButtonStyle::Danger,
            hover == Some((SHUTDOWN_CANCEL, 0)),
            12.5,
        )?;
        self.record(painter, SHUTDOWN_CANCEL, cancel, 0, viewport);
        Ok(())
    }

    fn draw_stopwatch_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
    ) -> Result<()> {
        self.card_frame(painter, theme, rect)?;
        let x = rect.x + PAD_X;
        let w = (rect.w - PAD_X * 2.0).max(0.0);
        if w < 140.0 {
            return Ok(());
        }
        let top = rect.y + PAD_TOP;
        let hover = self.hover;

        painter.text(
            &tr("extras.stopwatch.title", "Cronómetro"),
            Rect::new(x, top, w, 22.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;

        let elapsed = self.stopwatch.elapsed_ms();
        let running = self.stopwatch.is_running();
        let time_text = format_stopwatch(elapsed);
        let time_y = top + 28.0;
        let time_w = (w - 348.0).max(120.0);
        painter.text(
            &time_text,
            Rect::new(x, time_y, time_w, 40.0),
            TextStyle::mono(34.0, 700, theme.text, Align::Left),
        )?;

        // Botones: Iniciar/Pausar, Vuelta, Reiniciar.
        let btn_w = 104.0_f32.min((w - time_w - 16.0) / 3.0).max(56.0);
        let btn_h = 32.0;
        let btn_y = time_y + 4.0;
        let buttons_right = x + w;
        let reset_rect = Rect::new(buttons_right - btn_w, btn_y, btn_w, btn_h);
        let lap_rect = Rect::new(reset_rect.x - 8.0 - btn_w, btn_y, btn_w, btn_h);
        let toggle_rect = Rect::new(lap_rect.x - 8.0 - btn_w, btn_y, btn_w, btn_h);
        let toggle_label = if running {
            tr("extras.stopwatch.pause", "Pausar")
        } else if elapsed > 0 {
            tr("extras.stopwatch.resume", "Reanudar")
        } else {
            tr("extras.stopwatch.start", "Iniciar")
        };
        draw_pill(
            painter,
            theme,
            toggle_rect,
            &toggle_label,
            if running {
                ButtonStyle::Secondary
            } else {
                ButtonStyle::Primary
            },
            hover == Some((STOPWATCH_TOGGLE, 0)),
            12.0,
        )?;
        self.record(painter, STOPWATCH_TOGGLE, toggle_rect, 0, viewport);
        let can_lap = running && elapsed > 0;
        draw_pill(
            painter,
            theme,
            lap_rect,
            &tr("extras.stopwatch.lap", "Vuelta"),
            ButtonStyle::Secondary,
            hover == Some((STOPWATCH_LAP, 0)) && can_lap,
            12.0,
        )?;
        if !can_lap {
            let label = ellipsize(
                painter,
                &tr("extras.stopwatch.lap", "Vuelta"),
                12.0,
                600,
                btn_w - 8.0,
            );
            painter.text(
                &label,
                lap_rect,
                TextStyle::new(12.0, 600, theme.muted_faint, Align::Center),
            )?;
        } else {
            self.record(painter, STOPWATCH_LAP, lap_rect, 0, viewport);
        }
        let can_reset = elapsed > 0 || !self.stopwatch.laps().is_empty();
        draw_pill(
            painter,
            theme,
            reset_rect,
            &tr("extras.stopwatch.reset", "Reiniciar"),
            ButtonStyle::Secondary,
            hover == Some((STOPWATCH_RESET, 0)) && can_reset,
            12.0,
        )?;
        if can_reset {
            self.record(painter, STOPWATCH_RESET, reset_rect, 0, viewport);
        } else {
            let label = ellipsize(
                painter,
                &tr("extras.stopwatch.reset", "Reiniciar"),
                12.0,
                600,
                btn_w - 8.0,
            );
            painter.text(
                &label,
                reset_rect,
                TextStyle::new(12.0, 600, theme.muted_faint, Align::Center),
            )?;
        }

        // Lista de vueltas con scroll propio si hay más de las visibles.
        let laps = self.stopwatch.laps();
        if laps.is_empty() {
            return Ok(());
        }
        let area = Rect::new(x, top + 78.0, w, LAP_VIEW_H);
        let total_laps_h = laps.len() as f32 * LAP_ROW_H;
        let max_scroll = (total_laps_h - LAP_VIEW_H).max(0.0);
        if self.stopwatch_scroll > max_scroll {
            self.stopwatch_scroll = max_scroll;
        }
        let lap_scroll = self.stopwatch_scroll;
        painter.rounded_rect(area, 10.0, theme.glass)?;
        painter.push_clip(Rect::new(
            area.x + 1.0,
            area.y + 1.0,
            area.w - 2.0,
            area.h - 2.0,
        ));
        let count = laps.len();
        let first = (lap_scroll / LAP_ROW_H).floor() as usize;
        let visible = (LAP_VIEW_H / LAP_ROW_H).ceil() as usize + 1;
        for row in 0..visible {
            let ordinal = first + row;
            if ordinal >= count {
                break;
            }
            // La vuelta más reciente se muestra arriba.
            let lap = laps[count - 1 - ordinal];
            let row_y = area.y + ordinal as f32 * LAP_ROW_H - lap_scroll;
            if row_y + LAP_ROW_H < area.y || row_y > area.y + area.h {
                continue;
            }
            let number = tr("extras.stopwatch.lap_n", "Vuelta {n}")
                .replace("{n}", &(count - ordinal).to_string());
            painter.text(
                &number,
                Rect::new(area.x + 12.0, row_y, 120.0, LAP_ROW_H),
                TextStyle::new(11.5, 600, theme.text, Align::Left),
            )?;
            painter.text(
                &format_stopwatch(lap.total_ms),
                Rect::new(area.x + area.w * 0.40, row_y, area.w * 0.30, LAP_ROW_H),
                TextStyle::mono(12.0, 500, theme.text, Align::Right),
            )?;
            let split = format!("+{}", format_stopwatch(lap.split_ms));
            painter.text(
                &split,
                Rect::new(area.x + area.w * 0.72, row_y, area.w * 0.24, LAP_ROW_H),
                TextStyle::mono(11.0, 400, theme.muted, Align::Right),
            )?;
        }
        painter.pop_clip();
        if max_scroll > 0.0 {
            let track = Rect::new(area.x + area.w - 6.0, area.y + 4.0, 3.0, area.h - 8.0);
            painter.rounded_rect(track, 1.5, theme.glass)?;
            let thumb_h = (track.h * area.h / total_laps_h).clamp(18.0, track.h);
            let travel = (track.h - thumb_h).max(0.0);
            let frac = if max_scroll > 0.0 {
                (lap_scroll / max_scroll).clamp(0.0, 1.0)
            } else {
                0.0
            };
            painter.rounded_rect(
                Rect::new(track.x, track.y + travel * frac, track.w, thumb_h),
                1.5,
                theme.muted,
            )?;
        }
        self.record(painter, STOPWATCH_LAPS, area, 0, viewport);
        Ok(())
    }

    fn draw_reminders_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
        now: i64,
    ) -> Result<()> {
        self.card_frame(painter, theme, rect)?;
        let x = rect.x + PAD_X;
        let w = (rect.w - PAD_X * 2.0).max(0.0);
        if w < 140.0 {
            return Ok(());
        }
        let top = rect.y + PAD_TOP;
        let hover = self.hover;
        painter.text(
            &tr("extras.reminders.title", "Recordatorio rápido"),
            Rect::new(x, top, w, 22.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        let mut y = top + 22.0 + 8.0;

        // Tarjeta de aviso destacada cuando vence un recordatorio.
        if let Some(banner) = self.alert_banner.clone() {
            let banner_rect = Rect::new(x, y, w, 40.0);
            let warning = theme.warning();
            painter.rounded_rect(
                banner_rect,
                10.0,
                warning.with_alpha(if theme.is_light { 34 } else { 30 }),
            )?;
            painter.round_rect_stroke(banner_rect, 10.0, 1.0, warning.with_alpha(120))?;
            let text_w = (w - 120.0).max(0.0);
            let text = ellipsize(painter, &banner, 12.0, 600, text_w);
            painter.text(
                &text,
                Rect::new(x + 12.0, y, text_w, 40.0),
                TextStyle::new(12.0, 600, theme.text, Align::Left),
            )?;
            let dismiss = Rect::new(x + w - 100.0, y + 8.0, 88.0, 24.0);
            draw_pill(
                painter,
                theme,
                dismiss,
                &tr("extras.reminders.dismiss", "Descartar"),
                ButtonStyle::Secondary,
                hover == Some((REMINDERS_DISMISS, 0)),
                10.5,
            )?;
            self.record(painter, REMINDERS_DISMISS, dismiss, 0, viewport);
            y += 48.0;
        }

        // Campo de texto opcional del recordatorio.
        let field_rect = Rect::new(x, y, w, 32.0);
        let focused = self.focus == Focus::ReminderText;
        let placeholder = tr(
            "extras.reminders.text_placeholder",
            "Texto del recordatorio (opcional)",
        );
        draw_field(
            painter,
            theme,
            &mut self.hits,
            REMINDERS_TEXT_FIELD,
            field_rect,
            &mut self.reminder_text,
            focused,
            &placeholder,
        )?;
        y += 40.0;

        // Chips de presets (5, 10, 15, 30, 60 min).
        let count = REMINDER_PRESETS_MIN.len();
        let gap = 6.0;
        let chip_w = ((w - gap * (count - 1) as f32) / count as f32).max(0.0);
        for (index, minutes) in REMINDER_PRESETS_MIN.iter().enumerate() {
            let chip = Rect::new(x + (chip_w + gap) * index as f32, y, chip_w, 28.0);
            let value = minutes * 60;
            let selected = self.reminder_selected_secs == value;
            let style = if selected {
                ButtonStyle::ChipOn
            } else {
                ButtonStyle::Chip
            };
            draw_pill(
                painter,
                theme,
                chip,
                &format_duration_short(value),
                style,
                hover == Some((REMINDERS_PRESET, *minutes)),
                10.5,
            )?;
            self.record(painter, REMINDERS_PRESET, chip, *minutes, viewport);
        }
        y += 36.0;

        // Stepper ±5 min y botón Crear.
        let add_w = 164.0_f32.min(w * 0.42);
        let step_w = 78.0_f32.min(((w - add_w - 16.0 - 104.0) / 2.0).max(0.0));
        let minus = Rect::new(x, y, step_w, 32.0);
        let plus = Rect::new(x + step_w + 4.0 + 92.0, y, step_w, 32.0);
        let can_minus = self.reminder_selected_secs > REMINDER_MIN_SECS;
        let can_plus = self.reminder_selected_secs < REMINDER_MAX_SECS;
        for (rect, delta, label, enabled) in [
            (minus, -(REMINDER_STEP_SECS as i64), "-5 min", can_minus),
            (plus, REMINDER_STEP_SECS as i64, "+5 min", can_plus),
        ] {
            draw_pill(
                painter,
                theme,
                rect,
                label,
                ButtonStyle::Secondary,
                enabled && hover == Some((REMINDERS_ADJUST, delta as u64)),
                10.5,
            )?;
            if enabled {
                self.record(painter, REMINDERS_ADJUST, rect, delta as u64, viewport);
            } else {
                let dim = ellipsize(painter, label, 10.5, 600, (rect.w - 8.0).max(0.0));
                painter.text(
                    &dim,
                    rect,
                    TextStyle::new(10.5, 600, theme.muted_faint, Align::Center),
                )?;
            }
        }
        let value_label = ellipsize(
            painter,
            &format_duration_short(self.reminder_selected_secs),
            13.5,
            600,
            92.0,
        );
        painter.text(
            &value_label,
            Rect::new(x + step_w + 4.0, y, 92.0, 32.0),
            TextStyle::new(13.5, 600, theme.text, Align::Center),
        )?;
        let add_rect = Rect::new(x + w - add_w, y, add_w, 32.0);
        draw_pill(
            painter,
            theme,
            add_rect,
            &tr("extras.reminders.add", "Crear recordatorio"),
            ButtonStyle::Primary,
            hover == Some((REMINDERS_ADD, 0)),
            12.0,
        )?;
        self.record(painter, REMINDERS_ADD, add_rect, 0, viewport);
        y += 32.0 + 8.0;

        // Lista de recordatorios activos con cuenta atrás y botón Cancelar.
        if self.reminders.is_empty() {
            painter.text(
                &tr("extras.reminders.empty", "No hay recordatorios activos."),
                Rect::new(x, y, w, 18.0),
                TextStyle::new(11.0, 400, theme.muted, Align::Left),
            )?;
        } else {
            let reminders = self.reminders.clone();
            for (index, reminder) in reminders.iter().enumerate() {
                let row_y = y + index as f32 * 32.0;
                let cancel = Rect::new(x + w - 86.0, row_y + 3.0, 86.0, 24.0);
                let time_text =
                    format_countdown(reminder.deadline_unix.saturating_sub(now).max(0) as u64);
                let time_w = painter.measure_text(&time_text, 12.5, 600).min(90.0);
                let time_x = cancel.x - 10.0 - time_w;
                let text_w = (time_x - 8.0 - x).max(0.0);
                let text = ellipsize(
                    painter,
                    &reminder_text_of(&reminder.text),
                    12.5,
                    500,
                    text_w,
                );
                painter.text(
                    &text,
                    Rect::new(x, row_y, text_w, 30.0),
                    TextStyle::new(12.5, 500, theme.text, Align::Left),
                )?;
                painter.text(
                    &time_text,
                    Rect::new(time_x, row_y, time_w, 30.0),
                    TextStyle::new(12.5, 600, theme.load, Align::Right),
                )?;
                draw_pill(
                    painter,
                    theme,
                    cancel,
                    &tr("extras.reminders.cancel", "Cancelar"),
                    ButtonStyle::Danger,
                    hover == Some((REMINDERS_CANCEL, index as u64)),
                    10.5,
                )?;
                self.record(painter, REMINDERS_CANCEL, cancel, index as u64, viewport);
            }
        }
        Ok(())
    }

    fn draw_shortcuts_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
    ) -> Result<()> {
        self.card_frame(painter, theme, rect)?;
        let x = rect.x + PAD_X;
        let w = (rect.w - PAD_X * 2.0).max(0.0);
        if w < 140.0 {
            return Ok(());
        }
        let top = rect.y + PAD_TOP;
        let hover = self.hover;
        let form_open = self.shortcut_form.is_some();

        let add_w = 128.0;
        let title_w = if form_open {
            w
        } else {
            (w - add_w - 8.0).max(0.0)
        };
        painter.text(
            &tr("extras.shortcuts.title", "Accesos directos"),
            Rect::new(x, top, title_w, 22.0),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        if !form_open {
            let add = Rect::new(x + w - add_w, top - 2.0, add_w, 26.0);
            draw_pill(
                painter,
                theme,
                add,
                &tr("extras.shortcuts.add", "Añadir acceso"),
                ButtonStyle::Secondary,
                hover == Some((SHORTCUTS_ADD, 0)),
                11.0,
            )?;
            self.record(painter, SHORTCUTS_ADD, add, 0, viewport);
        }
        let mut y = top + 22.0 + 8.0;

        // Formulario de alta/edición con dos campos y Guardar/Cancelar.
        if self.shortcut_form.is_some() {
            let name_w = (w * 0.36).max(0.0);
            let target_w = (w - name_w - 8.0).max(0.0);
            let name_rect = Rect::new(x, y, name_w, 32.0);
            let target_rect = Rect::new(x + name_w + 8.0, y, target_w, 32.0);
            let name_focused = self.focus == Focus::ShortcutName;
            let target_focused = self.focus == Focus::ShortcutTarget;
            let name_ph = tr("extras.shortcuts.name_placeholder", "Nombre");
            let target_ph = tr(
                "extras.shortcuts.target_placeholder",
                "Destino (ruta, URL o app)",
            );
            if let Some(form) = &mut self.shortcut_form {
                draw_field(
                    painter,
                    theme,
                    &mut self.hits,
                    SHORTCUTS_NAME_FIELD,
                    name_rect,
                    &mut form.name,
                    name_focused,
                    &name_ph,
                )?;
                draw_field(
                    painter,
                    theme,
                    &mut self.hits,
                    SHORTCUTS_TARGET_FIELD,
                    target_rect,
                    &mut form.target,
                    target_focused,
                    &target_ph,
                )?;
            }
            let btn_y = y + 32.0 + 8.0;
            let save = Rect::new(x + w - 180.0, btn_y, 86.0, 28.0);
            let cancel = Rect::new(x + w - 88.0, btn_y, 88.0, 28.0);
            draw_pill(
                painter,
                theme,
                save,
                &tr("extras.shortcuts.save", "Guardar"),
                ButtonStyle::Primary,
                hover == Some((SHORTCUTS_SAVE, 0)),
                11.5,
            )?;
            self.record(painter, SHORTCUTS_SAVE, save, 0, viewport);
            draw_pill(
                painter,
                theme,
                cancel,
                &tr("extras.shortcuts.cancel", "Cancelar"),
                ButtonStyle::Secondary,
                hover == Some((SHORTCUTS_CANCEL, 0)),
                11.5,
            )?;
            self.record(painter, SHORTCUTS_CANCEL, cancel, 0, viewport);
            y += 78.0;
        }

        // Lista de accesos directos con Abrir, Editar y Eliminar.
        if self.shortcuts.is_empty() {
            if !form_open {
                painter.text(
                    &tr(
                        "extras.shortcuts.empty",
                        "No tienes accesos directos. Añade una ruta, URL o aplicación.",
                    ),
                    Rect::new(x, y, w, 32.0),
                    TextStyle::new(11.5, 400, theme.muted, Align::Left),
                )?;
            }
            return Ok(());
        }
        let shortcuts = self.shortcuts.clone();
        let btn_h = 26.0;
        let open_w = 62.0;
        let edit_w = 64.0;
        let del_w = 70.0;
        let row_gap = 6.0;
        let actions_w = open_w + edit_w + del_w + row_gap * 2.0;
        for (index, shortcut) in shortcuts.iter().enumerate() {
            let row_y = y + index as f32 * 40.0;
            let text_w = (w - actions_w - 14.0).max(0.0);
            let name = ellipsize(painter, &shortcut.name, 12.5, 600, text_w);
            painter.text(
                &name,
                Rect::new(x, row_y + 2.0, text_w, 18.0),
                TextStyle::new(12.5, 600, theme.text, Align::Left),
            )?;
            let target = ellipsize(painter, &shortcut.target, 10.5, 400, text_w);
            painter.text(
                &target,
                Rect::new(x, row_y + 19.0, text_w, 15.0),
                TextStyle::new(10.5, 400, theme.muted, Align::Left),
            )?;
            let del = Rect::new(x + w - del_w, row_y + 6.0, del_w, btn_h);
            let edit = Rect::new(del.x - row_gap - edit_w, row_y + 6.0, edit_w, btn_h);
            let open = Rect::new(edit.x - row_gap - open_w, row_y + 6.0, open_w, btn_h);
            // La fila se registra antes que sus botones para que ganen los botones.
            let row_rect = Rect::new(x - 6.0, row_y, w + 12.0, 40.0);
            self.record(painter, SHORTCUTS_ROW, row_rect, index as u64, viewport);
            draw_pill(
                painter,
                theme,
                open,
                &tr("extras.shortcuts.open", "Abrir"),
                ButtonStyle::Primary,
                hover == Some((SHORTCUTS_OPEN, index as u64)),
                10.5,
            )?;
            self.record(painter, SHORTCUTS_OPEN, open, index as u64, viewport);
            draw_pill(
                painter,
                theme,
                edit,
                &tr("extras.shortcuts.edit", "Editar"),
                ButtonStyle::Secondary,
                hover == Some((SHORTCUTS_EDIT, index as u64)),
                10.5,
            )?;
            self.record(painter, SHORTCUTS_EDIT, edit, index as u64, viewport);
            draw_pill(
                painter,
                theme,
                del,
                &tr("extras.shortcuts.delete", "Eliminar"),
                ButtonStyle::Danger,
                hover == Some((SHORTCUTS_DELETE, index as u64)),
                10.5,
            )?;
            self.record(painter, SHORTCUTS_DELETE, del, index as u64, viewport);
        }
        Ok(())
    }
}

/// Estilo visual de un botón tipo pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonStyle {
    Primary,
    Secondary,
    Danger,
    Chip,
    ChipOn,
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    style: ButtonStyle,
    hovered: bool,
    size: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let (fill, stroke, color) = match style {
        ButtonStyle::Primary => (theme.accent, None, theme.on_accent),
        ButtonStyle::Secondary => (
            if hovered {
                theme.glass_hover
            } else {
                theme.glass_strong
            },
            Some(theme.border),
            theme.text,
        ),
        ButtonStyle::Danger => (
            if hovered {
                theme.danger.with_alpha(52)
            } else {
                theme.danger.with_alpha(28)
            },
            Some(theme.danger.with_alpha(96)),
            theme.danger,
        ),
        ButtonStyle::Chip => (
            if hovered {
                theme.glass_hover
            } else {
                theme.glass_strong
            },
            Some(theme.border),
            theme.text,
        ),
        ButtonStyle::ChipOn => (theme.accent, None, theme.on_accent),
    };
    painter.rounded_rect(rect, radius, fill)?;
    if let Some(stroke) = stroke {
        painter.round_rect_stroke(rect, radius, 1.0, stroke)?;
    }
    let fitted = ellipsize(painter, label, size, 600, (rect.w - 8.0).max(0.0));
    painter.text(
        &fitted,
        rect,
        TextStyle::new(size, 600, color, Align::Center),
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_field(
    painter: &mut Painter<'_>,
    theme: &Theme,
    hits: &mut Vec<Region>,
    id: &'static str,
    rect: Rect,
    field: &mut TextField,
    focused: bool,
    placeholder: &str,
) -> Result<()> {
    field.draw(painter, theme, id, rect, focused, Some(placeholder))?;
    hits.push(Region { id, rect, extra: 0 });
    Ok(())
}

fn draw_shutdown_error(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    error: &ShutdownError,
) -> Result<()> {
    let fallback = match error {
        ShutdownError::Schedule(_) => "No se pudo programar el apagado",
        ShutdownError::Cancel(_) => "No se pudo cancelar el apagado",
    };
    let title = ellipsize(painter, &tr(error.key(), fallback), 11.5, 600, rect.w);
    painter.text(
        &title,
        Rect::new(rect.x, rect.y, rect.w, 16.0),
        TextStyle::new(11.5, 600, theme.danger, Align::Center),
    )?;
    if !error.detail().trim().is_empty() && rect.h >= 30.0 {
        let detail = ellipsize(painter, error.detail(), 10.5, 400, rect.w);
        painter.text(
            &detail,
            Rect::new(rect.x, rect.y + 16.0, rect.w, 14.0),
            TextStyle::new(10.5, 400, theme.muted, Align::Center),
        )?;
    }
    Ok(())
}

/// Recorta `text` con «…» si no cabe en `max_width`.
fn ellipsize(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let budget = (max_width - painter.measure_text("…", size, weight)).max(0.0);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let byte = chars.get(mid).map_or(text.len(), |(index, _)| *index);
        if painter.measure_text(&text[..byte], size, weight) <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let byte = chars.get(lo).map_or(text.len(), |(index, _)| *index);
    let mut out = text[..byte].trim_end().to_string();
    out.push('…');
    out
}

/// Temperatura redondeada con símbolo de grado ("23°"); no finitos como "--°".
pub fn format_temp(celsius: f64) -> String {
    if celsius.is_finite() {
        format!("{}°", celsius.round() as i64)
    } else {
        "--°".to_string()
    }
}

/// Humedad redondeada ("62%").
pub fn format_humidity(percent: f64) -> String {
    if percent.is_finite() {
        format!("{}%", percent.round().clamp(0.0, 100.0) as i64)
    } else {
        "--%".to_string()
    }
}

/// Viento redondeado en km/h ("14 km/h").
pub fn format_wind(kmh: f64) -> String {
    if kmh.is_finite() {
        format!("{} km/h", kmh.round().max(0.0) as i64)
    } else {
        "-- km/h".to_string()
    }
}

/// Etiqueta corta del día de pronóstico: "Hoy" en el primero y el día de la semana después.
pub fn forecast_day_label(date: &str, index: usize) -> String {
    if index == 0 {
        return tr("extras.weather.today", "Hoy");
    }
    match chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") {
        Ok(parsed) => dux_core::i18n::t(&format!(
            "date.weekday.{}",
            chrono::Datelike::weekday(&parsed).num_days_from_monday()
        )),
        Err(_) => "—".to_string(),
    }
}

/// Paleta de los iconos vectoriales del clima, legible en oscuro y claro.
struct IconPalette {
    sun: Rgba,
    cloud: Rgba,
    cloud_back: Rgba,
    rain: Rgba,
    snow: Rgba,
    thunder: Rgba,
}

fn icon_palette(theme: &Theme) -> IconPalette {
    if theme.is_light {
        IconPalette {
            sun: Rgba(0xC4, 0x86, 0x00, 255),
            cloud: Rgba(0x3E, 0x46, 0x55, 255),
            cloud_back: Rgba(0x5C, 0x62, 0x6E, 150),
            rain: Rgba(0x1D, 0x4E, 0xD8, 255),
            snow: Rgba(0x2F, 0x6F, 0xB5, 255),
            thunder: Rgba(0xC2, 0x7A, 0x00, 255),
        }
    } else {
        IconPalette {
            sun: Rgba(0xFC, 0xD3, 0x4D, 255),
            cloud: Rgba(0xE5, 0xE7, 0xEB, 255),
            cloud_back: Rgba(0x9A, 0xA3, 0xB2, 160),
            rain: Rgba(0x7D, 0xD3, 0xFC, 255),
            snow: Rgba(0xE0, 0xF2, 0xFE, 255),
            thunder: Rgba(0xFC, 0xD3, 0x4D, 255),
        }
    }
}

fn circle(painter: &mut Painter<'_>, cx: f32, cy: f32, radius: f32, color: Rgba) -> Result<()> {
    if radius <= 0.0 || !radius.is_finite() {
        return Ok(());
    }
    painter.rounded_rect(
        Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
        radius,
        color,
    )
}

fn draw_sun(painter: &mut Painter<'_>, cx: f32, cy: f32, radius: f32, color: Rgba) -> Result<()> {
    circle(painter, cx, cy, radius, color)?;
    let thickness = (radius * 0.22).max(1.2);
    for index in 0..8 {
        let angle = (index as f32 * 45.0).to_radians();
        let (sin, cos) = angle.sin_cos();
        let from = radius * 1.35;
        let to = radius * 1.75;
        painter.polyline(
            &[
                (cx + cos * from, cy + sin * from),
                (cx + cos * to, cy + sin * to),
            ],
            thickness,
            color,
        )?;
    }
    Ok(())
}

fn draw_cloud(painter: &mut Painter<'_>, cx: f32, cy: f32, unit: f32, color: Rgba) -> Result<()> {
    let base = Rect::new(cx - unit * 0.32, cy - unit * 0.02, unit * 0.64, unit * 0.22);
    painter.rounded_rect(base, unit * 0.11, color)?;
    circle(
        painter,
        cx - unit * 0.16,
        cy - unit * 0.01,
        unit * 0.14,
        color,
    )?;
    circle(
        painter,
        cx - unit * 0.01,
        cy - unit * 0.13,
        unit * 0.18,
        color,
    )?;
    circle(painter, cx + unit * 0.16, cy, unit * 0.13, color)?;
    Ok(())
}

/// Dibuja el icono vectorial del clima dentro de `rect` (sol, nubes, lluvia, nieve, niebla
/// o tormenta) sin depender de glifos externos.
pub fn draw_weather_icon(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    condition: WeatherCondition,
) -> Result<()> {
    if rect.w <= 2.0 || rect.h <= 2.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let s = rect.w.min(rect.h);
    let cx = rect.x + rect.w / 2.0;
    let cy = rect.y + rect.h / 2.0;
    let p = icon_palette(theme);
    match condition {
        WeatherCondition::Clear => {
            draw_sun(painter, cx, cy, s * 0.20, p.sun)?;
        }
        WeatherCondition::MostlyClear => {
            draw_sun(painter, cx + s * 0.13, cy - s * 0.12, s * 0.15, p.sun)?;
            draw_cloud(painter, cx - s * 0.08, cy + s * 0.10, s * 0.86, p.cloud)?;
        }
        WeatherCondition::Cloudy => {
            draw_cloud(
                painter,
                cx + s * 0.12,
                cy - s * 0.10,
                s * 0.72,
                p.cloud_back,
            )?;
            draw_cloud(painter, cx - s * 0.06, cy + s * 0.08, s * 0.95, p.cloud)?;
        }
        WeatherCondition::Fog => {
            draw_cloud(painter, cx, cy - s * 0.12, s * 0.86, p.cloud)?;
            let thickness = (s * 0.055).max(1.4);
            for (index, (half, dy)) in [(0.30_f32, 0.16_f32), (0.24, 0.26), (0.32, 0.36)]
                .into_iter()
                .enumerate()
            {
                let lx = cx - s * half + if index == 1 { s * 0.04 } else { 0.0 };
                painter.polyline(
                    &[
                        (lx, cy + s * dy),
                        (lx + s * half * 2.0 - s * 0.04, cy + s * dy),
                    ],
                    thickness,
                    p.cloud_back,
                )?;
            }
        }
        WeatherCondition::Drizzle => {
            draw_cloud(painter, cx, cy - s * 0.12, s * 0.88, p.cloud)?;
            let thickness = (s * 0.05).max(1.2);
            for dx in [-0.20_f32, 0.0, 0.20] {
                let lx = cx + s * dx;
                painter.polyline(
                    &[(lx, cy + s * 0.16), (lx - s * 0.025, cy + s * 0.25)],
                    thickness,
                    p.rain,
                )?;
            }
        }
        WeatherCondition::Rain | WeatherCondition::Showers => {
            draw_cloud(painter, cx, cy - s * 0.14, s * 0.88, p.cloud)?;
            let thickness = (s * 0.055).max(1.4);
            let offsets: &[f32] = if condition == WeatherCondition::Showers {
                &[-0.24, -0.08, 0.08, 0.24]
            } else {
                &[-0.20, 0.0, 0.20]
            };
            for dx in offsets {
                let lx = cx + s * dx;
                painter.polyline(
                    &[(lx, cy + s * 0.14), (lx - s * 0.05, cy + s * 0.32)],
                    thickness,
                    p.rain,
                )?;
            }
        }
        WeatherCondition::Snow => {
            draw_cloud(painter, cx, cy - s * 0.14, s * 0.88, p.cloud)?;
            let thickness = (s * 0.04).max(1.1);
            for dx in [-0.19_f32, 0.0, 0.19] {
                let lx = cx + s * dx;
                let ly = cy + s * 0.24;
                let r = s * 0.065;
                for angle in [0.0_f32, 60.0, 120.0] {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    painter.polyline(
                        &[(lx - cos * r, ly - sin * r), (lx + cos * r, ly + sin * r)],
                        thickness,
                        p.snow,
                    )?;
                }
            }
        }
        WeatherCondition::Thunderstorm => {
            draw_cloud(painter, cx, cy - s * 0.16, s * 0.88, p.cloud)?;
            let thickness = (s * 0.065).max(1.6);
            painter.polyline(
                &[
                    (cx + s * 0.06, cy + s * 0.02),
                    (cx - s * 0.05, cy + s * 0.19),
                    (cx + s * 0.04, cy + s * 0.19),
                    (cx - s * 0.03, cy + s * 0.38),
                ],
                thickness,
                p.thunder,
            )?;
        }
        WeatherCondition::Unknown => {
            draw_cloud(painter, cx, cy, s * 0.9, p.cloud)?;
        }
    }
    Ok(())
}

fn draw_spinner(
    painter: &mut Painter<'_>,
    center: (f32, f32),
    radius: f32,
    phase: f32,
    thickness: f32,
    color: Rgba,
) -> Result<()> {
    let phase = if phase.is_finite() { phase } else { 0.0 };
    painter.arc(center, radius, phase * 360.0, 250.0, thickness, color)
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

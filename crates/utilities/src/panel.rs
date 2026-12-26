//! Panel embebido de la pestaña Varios: clima, apagado, cronómetro, recordatorios y
//! accesos directos en una columna con scroll vertical.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;

use dux_core::config::ExtrasConfig;
use dux_ui::input::{Key, TextField};
use dux_ui::kit::{self, EmptyState};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::widgets;
use dux_ui::{Result, Theme};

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
/// Botón "Abrir ajustes" del estado vacío; abre Ajustes en la sección Varios.
pub const OPEN_SETTINGS: &str = "extras.open_settings";
/// Destino que devuelve el botón "Abrir ajustes" para que el host abra Ajustes → Varios.
pub const OPEN_SETTINGS_TARGET: &str = "settings:extras";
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
/// Botón "Añadir acceso directo" (cabecera de la tarjeta o estado vacío).
pub const SHORTCUTS_ADD: &str = "extras.shortcuts.add";
/// Fila completa de un acceso directo: hover y clic para abrirlo; `extra` = índice.
pub const SHORTCUTS_ROW: &str = "extras.shortcuts.row";
/// Nombre histórico del botón "Abrir"; ahora toda la fila abre, así que comparte región
/// con [`SHORTCUTS_ROW`] y se conserva para no romper a quien lo consulte.
pub const SHORTCUTS_OPEN: &str = SHORTCUTS_ROW;
/// Botón-icono "Editar" de un acceso directo; `extra` = índice.
pub const SHORTCUTS_EDIT: &str = "extras.shortcuts.edit";
/// Botón-icono "Eliminar" (primer clic pide confirmación); `extra` = índice.
pub const SHORTCUTS_DELETE: &str = "extras.shortcuts.delete";
/// "Cancelar" de la confirmación en línea de borrado; `extra` = índice.
pub const SHORTCUTS_DELETE_CANCEL: &str = "extras.shortcuts.delete_cancel";
/// Botón "Examinar…" del formulario para elegir un archivo o carpeta.
pub const SHORTCUTS_BROWSE: &str = "extras.shortcuts.browse";
/// Campo "Nombre" del formulario de acceso directo.
pub const SHORTCUTS_NAME_FIELD: &str = "extras.shortcuts.name";
/// Campo "Destino (ruta o URL)" del formulario de acceso directo.
pub const SHORTCUTS_TARGET_FIELD: &str = "extras.shortcuts.target";
/// Botón "Guardar" del formulario de acceso directo.
pub const SHORTCUTS_SAVE: &str = "extras.shortcuts.save";
/// Botón "Cancelar" del formulario de acceso directo.
pub const SHORTCUTS_CANCEL: &str = "extras.shortcuts.cancel";

/// Segundos que la confirmación en línea espera el segundo clic antes de caducar.
pub const SHORTCUT_DELETE_CONFIRM_SECS: i64 = 3;
/// Segundos que un aviso temporal de la tarjeta permanece visible.
pub const SHORTCUT_NOTICE_SECS: i64 = 4;
/// Alto de la fila de un acceso directo en DIP.
const SHORTCUT_ROW_H: f32 = 44.0;
/// Lado del icono real y del PNG que se pide a Windows.
const SHORTCUT_ICON_DIP: f32 = 30.0;
const SHORTCUT_ICON_PIXELS: u32 = 32;
/// Lado del botón-icono fantasma de editar/eliminar.
const SHORTCUT_ACTION_DIP: f32 = 28.0;
/// Margen de la fila respecto al borde interior de la tarjeta y ancho del fondo de hover.
const SHORTCUT_ROW_INSET: f32 = 6.0;
/// Alto del bloque vacío de la tarjeta.
const SHORTCUTS_EMPTY_H: f32 = 140.0;
/// Margen interior del formulario en línea y alto de sus piezas.
const FORM_PAD: f32 = 10.0;
const FORM_TITLE_H: f32 = 18.0;
const FORM_LABEL_H: f32 = 14.0;
const FORM_INPUT_H: f32 = 32.0;
const FORM_BUTTON_H: f32 = 28.0;
const FORM_ERROR_H: f32 = 19.0;
/// Glifos MDL2/Fluent de la tarjeta.
const SHORTCUT_GLYPH_ADD: &str = "\u{E710}";
const SHORTCUT_GLYPH_LINK: &str = "\u{E71B}";
const SHORTCUT_GLYPH_GLOBE: &str = "\u{E774}";
const SHORTCUT_GLYPH_EDIT: &str = "\u{E70F}";
const SHORTCUT_GLYPH_DELETE: &str = "\u{E74D}";
const SHORTCUT_GLYPH_ERROR: &str = "\u{E783}";
/// Margen inferior de la tarjeta de accesos directos.
const SHORTCUTS_PAD_BOTTOM: f32 = 12.0;
const SHORTCUTS_HEADER_H: f32 = 26.0;
const SHORTCUTS_HEADER_GAP: f32 = 8.0;
const SHORTCUTS_SECTION_GAP: f32 = 8.0;
const SHORTCUT_NOTICE_H: f32 = 26.0;
/// Margen interior de las píldoras con icono + texto.
const PILL_PAD_X: f32 = 11.0;
const PILL_ICON_DIP: f32 = 12.0;
const PILL_ICON_GAP: f32 = 5.0;
/// Paleta pastel de las fichas de enlace (color base; el tema deriva fondo y tinta).
const SHORTCUT_PASTELS: [Rgba; 8] = [
    Rgba(0x7D, 0xD3, 0xFC, 255),
    Rgba(0x86, 0xEF, 0xAC, 255),
    Rgba(0xFC, 0xD3, 0x4D, 255),
    Rgba(0xF9, 0xA8, 0xD4, 255),
    Rgba(0xC4, 0xB5, 0xFD, 255),
    Rgba(0xFD, 0xBA, 0x74, 255),
    Rgba(0x5E, 0xEA, 0xD4, 255),
    Rgba(0x93, 0xC5, 0xFD, 255),
];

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
/// Glifo de encendido en la cabecera del apagado.
const ICON_POWER: &str = "\u{E7E8}";

/// Acciones que el panel delega en la aplicación. El estado vacío devuelve
/// `Open("settings:extras")` para abrir Ajustes en la sección Varios.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

type WeatherFetcher = Arc<dyn Fn(&str) -> std::result::Result<WeatherData, String> + Send + Sync>;
type Launcher = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type Waker = Arc<dyn Fn() + Send + Sync>;
type ShortcutPicker = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

/// Aviso temporal de la tarjeta de accesos directos (error al abrir o guardar).
struct ShortcutNotice {
    text: String,
    until: i64,
}

/// Widgets de la pestaña Varios, en el orden de la columna.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Widget {
    Weather,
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
    waker: Option<Waker>,
    shutdown: ShutdownTimer,
    stopwatch: Stopwatch,
    stopwatch_scroll: f32,
    shortcuts: Vec<Shortcut>,
    reminders: Vec<Reminder>,
    reminder_selected_secs: u64,
    reminder_text: TextField,
    pending_alerts: Vec<String>,
    alert_sound: bool,
    alert_banner: Option<String>,
    launcher: Launcher,
    shortcut_picker: ShortcutPicker,
    focus: Focus,
    city_field: Option<TextField>,
    shortcut_form: Option<ShortcutForm>,
    /// Error de validación en línea del formulario de acceso directo.
    shortcut_error: Option<String>,
    /// Iconos reales ya consultados (clave = destino); `None` = se usa la ficha pastel.
    shortcut_icons: HashMap<String, Option<Vec<u8>>>,
    /// Índice de la fila que espera el segundo clic de borrado y cuándo se pidió.
    shortcut_delete_confirm: Option<u64>,
    shortcut_delete_at: i64,
    /// Aviso temporal de la tarjeta (error de apertura o de guardado).
    shortcut_notice: Option<ShortcutNotice>,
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
            waker: None,
            shutdown: ShutdownTimer::new(shutdown_path),
            stopwatch: Stopwatch::new(),
            stopwatch_scroll: 0.0,
            shortcuts: store.shortcuts,
            reminders: store.reminders,
            reminder_selected_secs: REMINDER_DEFAULT_SECS,
            reminder_text: TextField::new(true),
            pending_alerts: Vec::new(),
            alert_sound: false,
            alert_banner: None,
            launcher: Arc::new(dux_platform::shell::open),
            shortcut_picker: Arc::new(|| {
                dux_platform::dialog::open_file(
                    None,
                    &tr("extras.shortcuts.browse_title", "Elegir archivo"),
                    &[],
                )
            }),
            focus: Focus::None,
            city_field: None,
            shortcut_form: None,
            shortcut_error: None,
            shortcut_icons: HashMap::new(),
            shortcut_delete_confirm: None,
            shortcut_delete_at: 0,
            shortcut_notice: None,
            scroll: 0.0,
            content_height: 0.0,
            last_height: 0.0,
            hover: None,
            hits: Vec::new(),
        };
        panel.set_weather_city(config.weather_city.clone());
        panel.set_weather_enabled(config.weather_enabled);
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
            self.shortcut_error = None;
            self.shortcut_delete_confirm = None;
            self.shortcut_notice = None;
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

    /// Sustituye el lanzador de accesos directos (pruebas); por defecto `shell::open`.
    pub fn set_shortcut_launcher(
        &mut self,
        launcher: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) {
        self.launcher = Arc::new(launcher);
    }

    /// Sustituye el diálogo de "Examinar…" (pruebas); por defecto el diálogo nativo de
    /// archivo de `dux_platform::dialog`.
    pub fn set_shortcut_picker(
        &mut self,
        picker: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
    ) {
        self.shortcut_picker = Arc::new(picker);
    }

    /// Sustituye el ejecutor de `shutdown.exe` (pruebas); por defecto usa el real.
    pub fn set_shutdown_runner(&mut self, runner: Arc<dyn ShutdownRunner>) {
        self.shutdown.set_runner(runner);
    }

    pub fn weather_data(&self) -> Option<&WeatherData> {
        self.weather.data.as_ref()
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

    /// Verdadero una sola vez si venció algún recordatorio desde la última consulta;
    /// el host puede hacer sonar un aviso (por ejemplo `MessageBeep`) al recibirlo.
    pub fn take_alert_sound(&mut self) -> bool {
        std::mem::take(&mut self.alert_sound)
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

    fn save_extras(&self) -> bool {
        let store = ExtrasStore {
            shortcuts: self.shortcuts.clone(),
            reminders: self.reminders.clone(),
        };
        save_store(&self.extras_path, &store)
    }

    /// Recoge resultados del clima, avanza cuentas atrás (apagado y cronómetro) y vence
    /// recordatorios. No depende de que el panel esté dibujado, visible ni con el puntero.
    pub fn tick(&mut self) {
        self.tick_at(now_unix());
    }

    fn tick_at(&mut self, now: i64) {
        self.poll_weather();
        self.expire_shortcut_transients(now);
        self.shutdown.tick(now);
        if self.config.reminders_enabled {
            self.expire_reminders(now);
        }
        if self.weather.loading {
            self.weather.phase = (self.weather.phase + 0.07).rem_euclid(1.0);
        }
        // El cronómetro se calcula con `Instant` al consultar `elapsed_ms`; leerlo aquí
        // mantiene la cuenta atrás al día aunque no se dibuje.
        if self.config.stopwatch_enabled && self.stopwatch.is_running() {
            let _ = self.stopwatch.elapsed_ms();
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
        self.alert_sound = true;
        let _ = self.save_extras();
    }

    /// Caduca la confirmación de borrado y el aviso temporal de accesos directos.
    fn expire_shortcut_transients(&mut self, now: i64) {
        if self.shortcut_delete_confirm.is_some()
            && now.saturating_sub(self.shortcut_delete_at) >= SHORTCUT_DELETE_CONFIRM_SECS
        {
            self.shortcut_delete_confirm = None;
        }
        if self
            .shortcut_notice
            .as_ref()
            .is_some_and(|notice| now >= notice.until)
        {
            self.shortcut_notice = None;
        }
    }

    fn set_shortcut_notice(&mut self, text: String, now: i64) {
        self.shortcut_notice = Some(ShortcutNotice {
            text,
            until: now + SHORTCUT_NOTICE_SECS,
        });
    }

    /// Cadencia del tick en segundo plano (con la isla cerrada o en otra pestaña):
    /// 40 ms con el cronómetro en marcha, 250 ms mientras carga el clima o caduca una
    /// confirmación/aviso de accesos directos, 1000 ms si hay recordatorios activos o una
    /// cuenta atrás de apagado, y `None` si no hay nada.
    pub fn background_tick_interval_ms(&self) -> Option<u32> {
        if self.config.stopwatch_enabled && self.stopwatch.is_running() {
            Some(40)
        } else if (self.config.weather_enabled && self.weather.loading)
            || self.shortcut_delete_confirm.is_some()
            || self.shortcut_notice.is_some()
        {
            Some(250)
        } else if (self.config.reminders_enabled && !self.reminders.is_empty())
            || (self.config.shutdown_enabled && self.shutdown.wants_ticks())
        {
            Some(1000)
        } else {
            None
        }
    }

    /// Pide repintado periódico mientras hay trabajo pendiente (misma cadencia que el tick).
    pub fn wants_ticks(&self) -> bool {
        self.background_tick_interval_ms().is_some()
    }

    /// Cadencia recomendada del timer del módulo visible (alias de [`Self::background_tick_interval_ms`]).
    pub fn tick_interval_ms(&self) -> Option<u32> {
        self.background_tick_interval_ms()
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
                | OPEN_SETTINGS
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
                | SHORTCUTS_ROW
                | SHORTCUTS_EDIT
                | SHORTCUTS_DELETE
                | SHORTCUTS_DELETE_CANCEL
                | SHORTCUTS_BROWSE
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

    /// Guarda el formulario de acceso directo: valida el destino, normaliza URLs sin
    /// esquema a `https://`, completa el nombre si falta y persiste `extras.json`.
    fn save_shortcut_form(&mut self, now: i64) {
        let Some(form) = self.shortcut_form.as_ref() else {
            return;
        };
        let raw_name = form.name.edit.text().trim().to_string();
        let raw_target = form.target.edit.text().trim().to_string();
        let editing = form.editing;
        if raw_target.is_empty() {
            self.shortcut_error = Some(tr(
                "extras.shortcuts.error_target_empty",
                "Escribe una ruta o una URL.",
            ));
            self.focus = Focus::ShortcutTarget;
            return;
        }
        let target = normalize_shortcut_target(&raw_target);
        let name = if raw_name.is_empty() {
            default_shortcut_name(&target).unwrap_or_else(|| target.clone())
        } else {
            raw_name
        };
        let previous_target = editing
            .and_then(|index| self.shortcuts.get(index))
            .map(|shortcut| shortcut.target.clone());
        let target_changed = previous_target.as_deref() != Some(target.as_str());
        if target_changed {
            // El icono pudo quedar en caché como inexistente o ser otro archivo.
            self.shortcut_icons.remove(&raw_target);
            self.shortcut_icons.remove(&target);
        }
        let shortcut = Shortcut { name, target };
        match editing {
            Some(index) if index < self.shortcuts.len() => self.shortcuts[index] = shortcut,
            _ => self.shortcuts.push(shortcut),
        }
        self.shortcut_form = None;
        self.shortcut_error = None;
        self.focus = Focus::None;
        self.shortcut_delete_confirm = None;
        if !self.save_extras() {
            self.set_shortcut_notice(
                tr(
                    "extras.shortcuts.error_save",
                    "No se pudo guardar el acceso directo.",
                ),
                now,
            );
        }
    }

    fn cancel_shortcut_form(&mut self) {
        self.shortcut_form = None;
        self.shortcut_error = None;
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
        self.shortcut_error = None;
        self.shortcut_delete_confirm = None;
        self.shortcut_notice = None;
        self.focus = Focus::ShortcutName;
    }

    /// Rellena el destino con el archivo o carpeta elegido y, si el nombre está vacío,
    /// propone el nombre del archivo. Si se cancela el diálogo, el foco vuelve a Destino.
    fn browse_shortcut_target(&mut self) {
        if let Some(path) = (self.shortcut_picker)() {
            let text = path.to_string_lossy().trim().to_string();
            if !text.is_empty()
                && let Some(form) = self.shortcut_form.as_mut()
            {
                form.target.edit.set_text(&text);
                if form.name.edit.text().trim().is_empty()
                    && let Some(name) = suggested_shortcut_name(&text)
                {
                    form.name.edit.set_text(&name);
                }
                self.shortcut_error = None;
            }
        }
        if self.shortcut_form.is_some() {
            self.focus = Focus::ShortcutTarget;
        }
    }

    /// Abre un acceso directo con el lanzador inyectable; si falla deja un aviso temporal.
    fn open_shortcut(&mut self, index: usize) {
        let Some(shortcut) = self.shortcuts.get(index) else {
            return;
        };
        let target = shortcut.target.clone();
        let name = if shortcut.name.trim().is_empty() {
            target.clone()
        } else {
            shortcut.name.clone()
        };
        self.shortcut_delete_confirm = None;
        if (self.launcher)(&target) {
            self.shortcut_notice = None;
            return;
        }
        dux_core::logging::warn(&format!(
            "Varios: no se pudo abrir el acceso directo «{name}» ({target})"
        ));
        let text = tr("extras.shortcuts.error_open", "No se pudo abrir «{name}».")
            .replace("{name}", &name);
        let now = now_unix();
        self.set_shortcut_notice(text, now);
    }

    /// Primer clic en la papelera: pide confirmación en la fila; segundo clic dentro de
    /// [`SHORTCUT_DELETE_CONFIRM_SECS`]: elimina el acceso y persiste.
    fn click_shortcut_delete(&mut self, extra: u64, pending: Option<u64>, now: i64) {
        let index = extra as usize;
        if index >= self.shortcuts.len() {
            return;
        }
        if pending == Some(extra) {
            self.remove_shortcut(index, now);
            return;
        }
        self.shortcut_delete_confirm = Some(extra);
        self.shortcut_delete_at = now;
    }

    fn remove_shortcut(&mut self, index: usize, now: i64) {
        if index >= self.shortcuts.len() {
            return;
        }
        self.shortcuts.remove(index);
        let editing = self.shortcut_form.as_ref().and_then(|form| form.editing);
        match editing {
            Some(editing) if editing == index => self.cancel_shortcut_form(),
            Some(editing) if editing > index => {
                if let Some(form) = &mut self.shortcut_form {
                    form.editing = Some(editing - 1);
                }
            }
            _ => {}
        }
        if !self.save_extras() {
            self.set_shortcut_notice(
                tr(
                    "extras.shortcuts.error_save",
                    "No se pudo guardar el acceso directo.",
                ),
                now,
            );
        }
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
        let now = now_unix();
        self.expire_shortcut_transients(now);
        let Some(region) = self.hit(x, y) else {
            self.focus = Focus::None;
            self.shortcut_delete_confirm = None;
            self.shortcut_notice = None;
            self.hover = None;
            return None;
        };
        let id = region.id;
        let extra = region.extra;
        // Cualquier clic (también en un campo) cancela la confirmación de borrado pendiente y
        // descarta el aviso temporal; si la acción falla se vuelve a poner.
        let pending_delete = self.shortcut_delete_confirm.take();
        self.shortcut_notice = None;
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
            OPEN_SETTINGS => {
                self.hover = None;
                return Some(PanelAction::Open(OPEN_SETTINGS_TARGET.to_string()));
            }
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
            SHORTCUTS_ROW => self.open_shortcut(extra as usize),
            SHORTCUTS_EDIT => {
                let index = extra as usize;
                if index < self.shortcuts.len() {
                    if self.shortcut_form.as_ref().and_then(|form| form.editing) == Some(index) {
                        self.focus = Focus::ShortcutName;
                    } else {
                        self.open_shortcut_form(Some(index));
                    }
                }
            }
            SHORTCUTS_DELETE => self.click_shortcut_delete(extra, pending_delete, now),
            SHORTCUTS_DELETE_CANCEL => {}
            SHORTCUTS_BROWSE => self.browse_shortcut_target(),
            SHORTCUTS_SAVE => self.save_shortcut_form(now),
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
                    // Tab avanza Nombre → Destino y Shift+Tab vuelve; desde Destino
                    // Tab vuelve a Nombre.
                    self.focus = if self.focus == Focus::ShortcutName && !shift {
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
                        let now = now_unix();
                        self.save_shortcut_form(now);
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
        // Escape descarta primero la confirmación de borrado o el aviso temporal sin
        // cerrar la isla.
        if vk == 0x1B {
            let confirm = self.shortcut_delete_confirm.take().is_some();
            let notice = self.shortcut_notice.take().is_some();
            if confirm || notice {
                return true;
            }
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
        let changed = self
            .editing_field_mut()
            .is_some_and(|field| field.edit.insert_char(ch));
        if changed && self.focus == Focus::ShortcutTarget {
            self.shortcut_error = None;
        }
        changed
    }

    /// Pega texto en el campo con foco.
    pub fn paste(&mut self, text: &str) -> bool {
        let changed = self
            .editing_field_mut()
            .is_some_and(|field| field.edit.paste(text));
        if changed && self.focus == Focus::ShortcutTarget {
            self.shortcut_error = None;
        }
        changed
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
        let card_h = 168.0;
        let rect = Rect::new(
            (width - card_w) / 2.0,
            (height - card_h).max(0.0) / 2.0,
            card_w,
            card_h,
        );
        widgets::glass_card(painter, theme, rect, CARD_RADIUS, None)?;
        let cx = rect.x + rect.w / 2.0;
        let cy = rect.y + 42.0;
        // Icono sencillo de cuadrícula (cuatro cuadraditos) como emblema de Varios.
        for (dx, dy) in [
            (-15.0_f32, -15.0_f32),
            (3.0, -15.0),
            (-15.0, 3.0),
            (3.0, 3.0),
        ] {
            painter.rounded_rect(Rect::new(cx + dx, cy + dy, 12.0, 12.0), 3.5, theme.muted)?;
        }
        let text = tr("extras.empty", "No hay widgets activos.");
        painter.text(
            &text,
            Rect::new(rect.x + 20.0, rect.y + 74.0, (rect.w - 40.0).max(0.0), 22.0),
            TextStyle::new(12.5, 500, theme.muted, Align::Center),
        )?;
        let btn_w = 152.0_f32.min((rect.w - 40.0).max(0.0));
        let btn = Rect::new(cx - btn_w / 2.0, rect.y + 108.0, btn_w, 34.0);
        draw_pill(
            painter,
            theme,
            btn,
            &tr("extras.open_settings", "Abrir ajustes"),
            ButtonStyle::Primary,
            self.hover == Some((OPEN_SETTINGS, 0)),
            12.0,
        )?;
        painter.region_with(OPEN_SETTINGS, btn, 0);
        self.hits.push(Region {
            id: OPEN_SETTINGS,
            rect: btn,
            extra: 0,
        });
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
        // La lista crece sin scroll interno: el panel ya tiene scroll vertical y así no
        // se compiten dos ruedas; con muchos accesos la tarjeta se desplaza con el resto.
        let form_open = self.shortcut_form.is_some();
        let header = SHORTCUTS_HEADER_H + SHORTCUTS_HEADER_GAP;
        let notice = if self.shortcut_notice.is_some() {
            SHORTCUT_NOTICE_H + SHORTCUTS_SECTION_GAP
        } else {
            0.0
        };
        let form = if form_open {
            shortcut_form_height(self.shortcut_error.is_some()) + SHORTCUTS_SECTION_GAP
        } else {
            0.0
        };
        let body = if self.shortcuts.is_empty() {
            if form_open { 0.0 } else { SHORTCUTS_EMPTY_H }
        } else {
            self.shortcuts.len() as f32 * SHORTCUT_ROW_H
        };
        PAD_TOP + header + notice + form + body + SHORTCUTS_PAD_BOTTOM
    }

    fn card_heights(&self) -> Vec<(Widget, f32)> {
        let mut cards = Vec::new();
        if self.config.weather_enabled {
            cards.push((Widget::Weather, self.weather_height()));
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
        let has_rows = !self.shortcuts.is_empty();

        // Cabecera: título y "Añadir acceso directo" cuando ya hay lista y no hay formulario.
        let add_label = tr("extras.shortcuts.add_shortcut", "Añadir acceso directo");
        let show_add = has_rows && !form_open;
        let add_w = if show_add {
            icon_pill_width(painter, &add_label, 11.5).clamp(110.0, 230.0)
        } else {
            0.0
        };
        let title_w = (w - if show_add { add_w + 8.0 } else { 0.0 }).max(0.0);
        let title = ellipsize(
            painter,
            &tr("extras.shortcuts.title", "Accesos directos"),
            13.5,
            600,
            title_w,
        );
        painter.text(
            &title,
            Rect::new(x, top, title_w, SHORTCUTS_HEADER_H),
            TextStyle::new(13.5, 600, theme.text, Align::Left),
        )?;
        if show_add {
            let add = Rect::new(x + w - add_w, top, add_w, SHORTCUTS_HEADER_H);
            draw_icon_pill(
                painter,
                theme,
                add,
                SHORTCUT_GLYPH_ADD,
                &add_label,
                ButtonStyle::Secondary,
                hover == Some((SHORTCUTS_ADD, 0)),
                11.5,
            )?;
            self.record(painter, SHORTCUTS_ADD, add, 0, viewport);
        }
        let mut y = top + SHORTCUTS_HEADER_H + SHORTCUTS_HEADER_GAP;

        // Aviso temporal de la tarjeta (error al abrir o al guardar).
        if let Some(notice) = &self.shortcut_notice {
            let text = notice.text.clone();
            draw_shortcut_notice(painter, theme, Rect::new(x, y, w, SHORTCUT_NOTICE_H), &text)?;
            y += SHORTCUT_NOTICE_H + SHORTCUTS_SECTION_GAP;
        }

        // Formulario en línea de alta/edición.
        if form_open {
            let h = shortcut_form_height(self.shortcut_error.is_some());
            self.draw_shortcut_form(painter, theme, Rect::new(x, y, w, h), viewport)?;
            y += h + SHORTCUTS_SECTION_GAP;
        }

        if !has_rows {
            if !form_open {
                // Estado vacío útil: icono, título, apoyo y la única acción primaria de la tarjeta.
                let empty_title = tr("extras.shortcuts.empty_title", "Sin accesos directos");
                let empty_hint = tr(
                    "extras.shortcuts.empty_hint",
                    "Añade una ruta, una URL o una aplicación para abrirla con un clic.",
                );
                let layout = kit::draw_empty_state(
                    painter,
                    theme,
                    Rect::new(x, y, w, SHORTCUTS_EMPTY_H),
                    &EmptyState {
                        glyph: SHORTCUT_GLYPH_LINK,
                        title: &empty_title,
                        description: &empty_hint,
                        action_label: Some(&add_label),
                    },
                )?;
                if let Some(action_rect) = layout.action_rect {
                    self.record(painter, SHORTCUTS_ADD, action_rect, 0, viewport);
                }
            }
            return Ok(());
        }

        let shortcuts = self.shortcuts.clone();
        let editing = self.shortcut_form.as_ref().and_then(|form| form.editing);
        let confirm = self.shortcut_delete_confirm;
        let hover_row = shortcut_row_of(hover);
        let confirm_label = tr("extras.shortcuts.confirm_delete", "¿Eliminar?");
        let cancel_label = tr("extras.shortcuts.cancel", "Cancelar");
        for (index, shortcut) in shortcuts.iter().enumerate() {
            let row_y = y + index as f32 * SHORTCUT_ROW_H;
            let row_extra = index as u64;
            let confirming = confirm == Some(row_extra);
            let editing_this = editing == Some(index);
            let hovered = hover_row == Some(index);
            if index + 1 < shortcuts.len() {
                painter.hline(
                    x + 4.0,
                    row_y + SHORTCUT_ROW_H - 1.0,
                    (w - 8.0).max(0.0),
                    1.0,
                    theme.line,
                )?;
            }
            let surface = Rect::new(
                x - SHORTCUT_ROW_INSET,
                row_y,
                w + SHORTCUT_ROW_INSET * 2.0,
                SHORTCUT_ROW_H - 1.0,
            );
            if hovered || confirming || editing_this {
                painter.rounded_rect(surface, 10.0, theme.glass_hover)?;
            }

            // Icono real de 30 DIP (PNG de 32 px en caché) o ficha pastel con glifo de enlace.
            let icon_side = SHORTCUT_ICON_DIP;
            let icon_rect = Rect::new(
                x + 2.0,
                row_y + (SHORTCUT_ROW_H - 1.0 - icon_side) / 2.0,
                icon_side,
                icon_side,
            );
            let drawn = match self.shortcut_icon(&shortcut.target) {
                Some(bytes) => painter.image(icon_rect, 7.0, bytes).is_ok(),
                None => false,
            };
            if !drawn {
                draw_shortcut_badge(painter, theme, icon_rect, &shortcut.target)?;
            }

            let action = SHORTCUT_ACTION_DIP;
            let action_y = row_y + (SHORTCUT_ROW_H - 1.0 - action) / 2.0;
            let right = x + w - 4.0;
            let delete_rect = Rect::new(right - action, action_y, action, action);
            let edit_rect = Rect::new(delete_rect.x - 2.0 - action, action_y, action, action);

            let confirm_w = if confirming {
                (painter.measure_text(&confirm_label, 11.5, 600) + 18.0).clamp(72.0, 110.0)
            } else {
                0.0
            };
            let cancel_w = if confirming {
                (painter.measure_text(&cancel_label, 11.5, 600) + 14.0).clamp(56.0, 96.0)
            } else {
                0.0
            };
            let actions_left = if confirming {
                right + 2.0 - cancel_w - 2.0 - confirm_w
            } else {
                edit_rect.x
            };

            // Nombre y destino, con el ancho reservado para que el texto no salte al hacer hover.
            let text_x = icon_rect.x + icon_side + 10.0;
            let text_w = (actions_left - 8.0 - text_x).max(0.0);
            let name = ellipsize(painter, &shortcut.name, 13.0, 600, text_w);
            painter.text(
                &name,
                Rect::new(text_x, row_y + 4.0, text_w, 18.0),
                TextStyle::new(13.0, 600, theme.text, Align::Left),
            )?;
            let target = ellipsize(painter, &shortcut.target, 11.0, 400, text_w);
            painter.text(
                &target,
                Rect::new(text_x, row_y + 21.0, text_w, 15.0),
                TextStyle::new(11.0, 400, theme.muted, Align::Left),
            )?;

            // La fila entera abre; las acciones se registran después para ganar el clic.
            let row_click = Rect::new(
                x - SHORTCUT_ROW_INSET,
                row_y,
                w + SHORTCUT_ROW_INSET * 2.0,
                SHORTCUT_ROW_H,
            );
            self.record(painter, SHORTCUTS_ROW, row_click, row_extra, viewport);

            if confirming {
                let cancel_rect = Rect::new(right + 2.0 - cancel_w, action_y, cancel_w, action);
                let confirm_rect =
                    Rect::new(cancel_rect.x - 2.0 - confirm_w, action_y, confirm_w, action);
                let confirm_hover = hover == Some((SHORTCUTS_DELETE, row_extra));
                let cancel_hover = hover == Some((SHORTCUTS_DELETE_CANCEL, row_extra));
                if confirm_hover {
                    painter.rounded_rect(
                        confirm_rect,
                        8.0,
                        theme
                            .danger
                            .with_alpha(if theme.is_light { 30 } else { 44 }),
                    )?;
                }
                let shown = ellipsize(
                    painter,
                    &confirm_label,
                    11.5,
                    600,
                    (confirm_w - 10.0).max(0.0),
                );
                painter.text(
                    &shown,
                    confirm_rect,
                    TextStyle::new(11.5, 600, theme.danger, Align::Center),
                )?;
                if cancel_hover {
                    painter.rounded_rect(cancel_rect, 8.0, theme.glass_strong)?;
                }
                let shown = ellipsize(
                    painter,
                    &cancel_label,
                    11.5,
                    600,
                    (cancel_w - 10.0).max(0.0),
                );
                painter.text(
                    &shown,
                    cancel_rect,
                    TextStyle::new(
                        11.5,
                        600,
                        if cancel_hover {
                            theme.text
                        } else {
                            theme.muted
                        },
                        Align::Center,
                    ),
                )?;
                self.record(painter, SHORTCUTS_DELETE, confirm_rect, row_extra, viewport);
                self.record(
                    painter,
                    SHORTCUTS_DELETE_CANCEL,
                    cancel_rect,
                    row_extra,
                    viewport,
                );
            } else if hovered || editing_this {
                // Botones-icono fantasma 28×28: solo se pintan con la fila activa o en edición.
                let edit_hover = hover == Some((SHORTCUTS_EDIT, row_extra));
                let delete_hover = hover == Some((SHORTCUTS_DELETE, row_extra));
                if edit_hover {
                    painter.rounded_rect(edit_rect, 8.0, theme.glass_strong)?;
                }
                painter.icon(
                    SHORTCUT_GLYPH_EDIT,
                    edit_rect,
                    13.0,
                    if edit_hover || editing_this {
                        theme.text
                    } else {
                        theme.muted
                    },
                    Align::Center,
                )?;
                self.record(painter, SHORTCUTS_EDIT, edit_rect, row_extra, viewport);
                if delete_hover {
                    painter.rounded_rect(
                        delete_rect,
                        8.0,
                        theme
                            .danger
                            .with_alpha(if theme.is_light { 30 } else { 44 }),
                    )?;
                }
                painter.icon(
                    SHORTCUT_GLYPH_DELETE,
                    delete_rect,
                    13.0,
                    if delete_hover {
                        theme.danger
                    } else {
                        theme.muted
                    },
                    Align::Center,
                )?;
                self.record(painter, SHORTCUTS_DELETE, delete_rect, row_extra, viewport);
            }
        }
        Ok(())
    }

    /// Formulario en línea de alta/edición: título, dos campos con etiqueta, "Examinar…",
    /// error de validación bajo Destino y Guardar/Cancelar.
    fn draw_shortcut_form(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        viewport: Rect,
    ) -> Result<()> {
        painter.rounded_rect(rect, 12.0, theme.glass)?;
        painter.round_rect_stroke(rect, 12.0, 1.0, theme.border)?;
        let inner_x = rect.x + FORM_PAD;
        let inner_w = (rect.w - FORM_PAD * 2.0).max(0.0);
        let mut y = rect.y + FORM_PAD;
        let editing = self
            .shortcut_form
            .as_ref()
            .and_then(|form| form.editing)
            .is_some();
        let heading = if editing {
            tr("extras.shortcuts.form_edit", "Editar acceso")
        } else {
            tr("extras.shortcuts.add_shortcut", "Añadir acceso directo")
        };
        let heading = ellipsize(painter, &heading, 12.0, 600, inner_w);
        painter.text(
            &heading,
            Rect::new(inner_x, y, inner_w, FORM_TITLE_H),
            TextStyle::new(12.0, 600, theme.text, Align::Left),
        )?;
        y += FORM_TITLE_H + 6.0;

        let gap = 8.0;
        let browse_w = if inner_w < 420.0 { 84.0 } else { 96.0 };
        let name_w = (inner_w * 0.34)
            .clamp(100.0, 210.0)
            .min((inner_w - gap).max(0.0));
        let target_w = (inner_w - name_w - gap - browse_w - gap).max(0.0);
        let labels = [
            (tr("extras.shortcuts.name_label", "Nombre"), inner_x, name_w),
            (
                tr("extras.shortcuts.target_label", "Destino (ruta o URL)"),
                inner_x + name_w + gap,
                target_w,
            ),
        ];
        for (label, lx, lw) in labels {
            let label = ellipsize(painter, &label, 10.5, 600, lw);
            painter.text(
                &label,
                Rect::new(lx, y, lw, FORM_LABEL_H),
                TextStyle::new(10.5, 600, theme.muted, Align::Left),
            )?;
        }
        y += FORM_LABEL_H + 2.0;
        let name_rect = Rect::new(inner_x, y, name_w, FORM_INPUT_H);
        let target_rect = Rect::new(inner_x + name_w + gap, y, target_w, FORM_INPUT_H);
        let browse_rect = Rect::new(target_rect.x + target_w + gap, y, browse_w, FORM_INPUT_H);
        let name_focused = self.focus == Focus::ShortcutName;
        let target_focused = self.focus == Focus::ShortcutTarget;
        if let Some(form) = &mut self.shortcut_form {
            form.name.draw(
                painter,
                theme,
                SHORTCUTS_NAME_FIELD,
                name_rect,
                name_focused,
                None,
            )?;
            self.hits.push(Region {
                id: SHORTCUTS_NAME_FIELD,
                rect: name_rect,
                extra: 0,
            });
            form.target.draw(
                painter,
                theme,
                SHORTCUTS_TARGET_FIELD,
                target_rect,
                target_focused,
                None,
            )?;
            self.hits.push(Region {
                id: SHORTCUTS_TARGET_FIELD,
                rect: target_rect,
                extra: 0,
            });
        }
        if self.shortcut_error.is_some() {
            painter.round_rect_stroke(target_rect, 10.0, 1.5, theme.danger)?;
        }
        let browse_label = tr("extras.shortcuts.browse", "Examinar…");
        draw_pill(
            painter,
            theme,
            browse_rect,
            &browse_label,
            ButtonStyle::Secondary,
            self.hover == Some((SHORTCUTS_BROWSE, 0)),
            11.5,
        )?;
        self.record(painter, SHORTCUTS_BROWSE, browse_rect, 0, viewport);
        y += FORM_INPUT_H;

        if let Some(error) = &self.shortcut_error {
            let shown = ellipsize(painter, error, 11.0, 500, inner_w);
            painter.text(
                &shown,
                Rect::new(inner_x, y + 4.0, inner_w, 15.0),
                TextStyle::new(11.0, 500, theme.danger, Align::Left),
            )?;
            y += FORM_ERROR_H;
        }
        y += 8.0;
        let cancel = Rect::new(inner_x + inner_w - 88.0, y, 88.0, FORM_BUTTON_H);
        let save = Rect::new(cancel.x - 6.0 - 84.0, y, 84.0, FORM_BUTTON_H);
        draw_pill(
            painter,
            theme,
            save,
            &tr("extras.shortcuts.save", "Guardar"),
            ButtonStyle::Primary,
            self.hover == Some((SHORTCUTS_SAVE, 0)),
            11.5,
        )?;
        self.record(painter, SHORTCUTS_SAVE, save, 0, viewport);
        draw_pill(
            painter,
            theme,
            cancel,
            &tr("extras.shortcuts.cancel", "Cancelar"),
            ButtonStyle::Secondary,
            self.hover == Some((SHORTCUTS_CANCEL, 0)),
            11.5,
        )?;
        self.record(painter, SHORTCUTS_CANCEL, cancel, 0, viewport);
        Ok(())
    }

    /// Icono real del destino si es una ruta existente (con caché por destino); `None`
    /// para URLs, apps sin ruta y rutas inexistentes.
    fn shortcut_icon(&mut self, target: &str) -> Option<&[u8]> {
        if !self.shortcut_icons.contains_key(target) {
            let path = Path::new(target);
            let png = if path.is_file() || path.is_dir() {
                dux_platform::icons::file_icon_png(path, SHORTCUT_ICON_PIXELS)
            } else {
                None
            };
            if self.shortcut_icons.len() >= 256 {
                self.shortcut_icons.clear();
            }
            self.shortcut_icons.insert(target.to_string(), png);
        }
        self.shortcut_icons
            .get(target)
            .and_then(|png| png.as_deref())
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
    let (fill, stroke, color) = pill_colors(theme, style, hovered);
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

/// Colores (relleno, borde y texto) de cada estilo de píldora según el tema y el hover.
fn pill_colors(theme: &Theme, style: ButtonStyle, hovered: bool) -> (Rgba, Option<Rgba>, Rgba) {
    match style {
        ButtonStyle::Primary => (theme.accent, None, theme.on_accent),
        ButtonStyle::Secondary | ButtonStyle::Chip => (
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
        ButtonStyle::ChipOn => (theme.accent, None, theme.on_accent),
    }
}

/// Ancho necesario para una píldora con icono a la izquierda y texto.
fn icon_pill_width(painter: &Painter<'_>, label: &str, size: f32) -> f32 {
    painter.measure_text(label, size, 600) + PILL_PAD_X * 2.0 + PILL_ICON_DIP + PILL_ICON_GAP
}

/// Píldora con glifo a la izquierda y etiqueta (p. ej. "Añadir acceso directo").
#[allow(clippy::too_many_arguments)]
fn draw_icon_pill(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    glyph: &str,
    label: &str,
    style: ButtonStyle,
    hovered: bool,
    size: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let (fill, stroke, color) = pill_colors(theme, style, hovered);
    painter.rounded_rect(rect, radius, fill)?;
    if let Some(stroke) = stroke {
        painter.round_rect_stroke(rect, radius, 1.0, stroke)?;
    }
    let inner_x = rect.x + PILL_PAD_X;
    let inner_w = (rect.w - PILL_PAD_X * 2.0).max(0.0);
    let show_icon = inner_w > PILL_ICON_DIP + PILL_ICON_GAP + 8.0;
    let icon_span = if show_icon {
        PILL_ICON_DIP + PILL_ICON_GAP
    } else {
        0.0
    };
    if show_icon {
        painter.icon(
            glyph,
            Rect::new(inner_x, rect.y, PILL_ICON_DIP, rect.h),
            PILL_ICON_DIP,
            color,
            Align::Center,
        )?;
    }
    let label_w = (inner_w - icon_span).max(0.0);
    let fitted = ellipsize(painter, label, size, 600, label_w);
    painter.text(
        &fitted,
        Rect::new(inner_x + icon_span, rect.y, label_w, rect.h),
        TextStyle::new(size, 600, color, Align::Left),
    )
}

/// Alto del formulario en línea de acceso directo (con o sin la línea de error).
fn shortcut_form_height(has_error: bool) -> f32 {
    FORM_PAD
        + FORM_TITLE_H
        + 6.0
        + FORM_LABEL_H
        + 2.0
        + FORM_INPUT_H
        + if has_error { FORM_ERROR_H } else { 0.0 }
        + 8.0
        + FORM_BUTTON_H
        + FORM_PAD
}

/// Índice de fila al que apunta el hover (fila o cualquiera de sus acciones).
fn shortcut_row_of(hover: Option<(&'static str, u64)>) -> Option<usize> {
    let (id, extra) = hover?;
    matches!(
        id,
        SHORTCUTS_ROW | SHORTCUTS_EDIT | SHORTCUTS_DELETE | SHORTCUTS_DELETE_CANCEL
    )
    .then_some(extra as usize)
}

/// Aviso temporal de la tarjeta (texto de peligro sobre fondo tenue).
fn draw_shortcut_notice(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    text: &str,
) -> Result<()> {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return Ok(());
    }
    let radius = 9.0_f32.min(rect.h / 2.0);
    painter.rounded_rect(
        rect,
        radius,
        theme
            .danger
            .with_alpha(if theme.is_light { 26 } else { 30 }),
    )?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.danger.with_alpha(96))?;
    let icon_rect = Rect::new(rect.x + 9.0, rect.y, 14.0, rect.h);
    painter.icon(
        SHORTCUT_GLYPH_ERROR,
        icon_rect,
        12.0,
        theme.danger,
        Align::Center,
    )?;
    let text_x = icon_rect.x + 14.0 + 6.0;
    let text_w = (rect.x + rect.w - 10.0 - text_x).max(0.0);
    let shown = ellipsize(painter, text, 11.5, 600, text_w);
    painter.text(
        &shown,
        Rect::new(text_x, rect.y, text_w, rect.h),
        TextStyle::new(11.5, 600, theme.danger, Align::Left),
    )
}

/// Ficha pastel redondeada con glifo de enlace para destinos sin icono real.
fn draw_shortcut_badge(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    target: &str,
) -> Result<()> {
    let (fill, ink) = shortcut_pastel(target, theme);
    let radius = (rect.w.min(rect.h) * 0.3).min(9.0);
    painter.rounded_rect(rect, radius, fill)?;
    let glyph = if looks_like_url(target) {
        SHORTCUT_GLYPH_GLOBE
    } else {
        SHORTCUT_GLYPH_LINK
    };
    painter.icon(glyph, rect, rect.w.min(rect.h) * 0.5, ink, Align::Center)
}

/// Hash FNV-1a de 32 bits para repartir los colores pastel de forma estable.
fn fnv1a(text: &str) -> u32 {
    let mut hash: u32 = 0x811C_9DC5;
    for byte in text.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Fondo y tinta pastel estables para la ficha de un destino sin icono real.
fn shortcut_pastel(target: &str, theme: &Theme) -> (Rgba, Rgba) {
    let key = target.trim().to_ascii_lowercase();
    let base = SHORTCUT_PASTELS[(fnv1a(&key) as usize) % SHORTCUT_PASTELS.len()];
    if theme.is_light {
        let ink = Rgba(
            (u16::from(base.0) * 58 / 100) as u8,
            (u16::from(base.1) * 58 / 100) as u8,
            (u16::from(base.2) * 58 / 100) as u8,
            255,
        );
        (base.with_alpha(52), ink)
    } else {
        (base.with_alpha(34), base)
    }
}

/// Extensiones que se tratan siempre como archivo o aplicación local y nunca como dominio
/// (así `calc.exe` o `informe.pdf` no se convierten en `https://…`).
const LOCAL_FILE_EXTENSIONS: &[&str] = &[
    "exe", "bat", "cmd", "lnk", "msc", "cpl", "scr", "ps1", "vbs", "jar", "msi", "reg", "txt",
    "md", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "json", "xml", "png", "jpg",
    "jpeg", "gif", "webp", "svg", "mp3", "wav", "mp4", "mkv", "avi", "zip", "rar", "7z", "iso",
    "url", "ini", "log", "cfg", "toml", "yaml", "yml", "rs", "py", "cs", "java", "html", "htm",
    "css", "sh", "c", "cpp", "h",
];

/// Verdadero si el destino ya trae un esquema (`https://…`, `mailto:…`, `spotify:…`); una
/// letra suelta seguida de dos puntos y barra (`C:\`) es una unidad de Windows, no un esquema.
fn has_url_scheme(target: &str) -> bool {
    let Some(colon) = target.find(':') else {
        return false;
    };
    if !(2..=16).contains(&colon) {
        return false;
    }
    let scheme = &target[..colon];
    let bytes = scheme.as_bytes();
    if !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    if !bytes
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    {
        return false;
    }
    let rest = &target[colon + 1..];
    if rest.starts_with("//") {
        return true;
    }
    // Sin "//" solo son esquemas opacos (`mailto:`, `spotify:`, `ms-settings:`): sin punto
    // en el esquema (si no, `example.com:8080` sería un dominio con puerto) y sin empezar
    // por dígito.
    !scheme.contains('.') && !rest.starts_with(|ch: char| ch.is_ascii_digit())
}

/// Verdadero si el destino parece un dominio escrito sin esquema (`example.com`,
/// `www.algo.com`, `sub.algo.com/ruta`, `example.com:8080` o una IPv4).
fn looks_like_bare_domain(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.starts_with(['\\', '/', '.', '~', '?', '#'])
        || trimmed.contains('\\')
    {
        return false;
    }
    let authority = trimmed.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 literal entre corchetes; se deja normalizar si el puerto es válido.
        let Some(end) = rest.find(']') else {
            return false;
        };
        let after = &rest[end + 1..];
        let after_ok = after.is_empty()
            || after.strip_prefix(':').is_some_and(|port| {
                !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
            });
        if !after_ok {
            return false;
        }
        return true;
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        host
    } else {
        authority
    };
    if host.len() > 253 || !host.contains('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2
        || labels.iter().any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return false;
    }
    let tld = labels[labels.len() - 1];
    if tld.bytes().all(|byte| byte.is_ascii_digit()) {
        // Solo una IPv4 válida (cuatro octetos 0-255) cuenta como dominio.
        return labels.len() == 4 && labels.iter().all(|label| label.parse::<u8>().is_ok());
    }
    if tld.len() < 2 || !tld.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return false;
    }
    // Un nombre de archivo o app local no es un dominio.
    !LOCAL_FILE_EXTENSIONS.contains(&tld.to_ascii_lowercase().as_str())
}

/// Verdadero si el destino es una URL (con esquema o un dominio escrito a secas).
fn looks_like_url(target: &str) -> bool {
    let trimmed = target.trim();
    has_url_scheme(trimmed) || looks_like_bare_domain(trimmed)
}

/// Normaliza el destino al guardar: los dominios sin esquema pasan a `https://…`; las
/// rutas, apps y URLs con esquema se conservan tal cual (sin espacios sobrantes).
fn normalize_shortcut_target(target: &str) -> String {
    let trimmed = target.trim();
    if trimmed.is_empty() || has_url_scheme(trimmed) || !looks_like_bare_domain(trimmed) {
        return trimmed.to_string();
    }
    format!("https://{trimmed}")
}

/// Nombre de reserva cuando el formulario se guarda sin Nombre: el dominio si es una URL
/// (sin `www.`) o el nombre del archivo sin extensión si es una ruta o app.
fn default_shortcut_name(target: &str) -> Option<String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return None;
    }
    if has_url_scheme(trimmed) {
        let (scheme, rest) = trimmed.split_once(':')?;
        let lower = scheme.to_ascii_lowercase();
        let rest_no_slashes = rest.trim_start_matches('/');
        if rest.starts_with("//") || matches!(lower.as_str(), "http" | "https" | "ftp" | "ftps") {
            let authority = rest_no_slashes.split(['/', '?', '#']).next().unwrap_or("");
            let authority = authority.rsplit('@').next().unwrap_or(authority);
            let host = if authority.starts_with('[') {
                authority
                    .split_once(']')
                    .map(|(inside, _)| format!("{inside}]"))
                    .unwrap_or_default()
            } else {
                authority.split(':').next().unwrap_or(authority).to_string()
            };
            let host = host.trim_start_matches("www.").trim_end_matches('.');
            if !host.is_empty() {
                return Some(host.to_string());
            }
        }
        // Esquemas no web (`mailto:`, `spotify:…`): se usa lo que sigue a los dos puntos.
        let tail = rest_no_slashes
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .trim();
        if !tail.is_empty() {
            return Some(tail.to_string());
        }
        return None;
    }
    // Dominio sin esquema (`www.algo.com/ruta` → `algo.com`).
    if looks_like_bare_domain(trimmed) && !Path::new(trimmed).exists() {
        let host = trimmed
            .split(['/', '?', '#'])
            .next()
            .unwrap_or(trimmed)
            .rsplit('@')
            .next()
            .unwrap_or(trimmed);
        let host = if host.starts_with('[') {
            host.split_once(']')
                .map(|(inside, _)| format!("{inside}]"))
                .unwrap_or_default()
        } else {
            host.split(':').next().unwrap_or(host).to_string()
        };
        let host = host.trim_start_matches("www.").trim_end_matches('.');
        if !host.is_empty() {
            return Some(host.to_string());
        }
    }
    let trimmed_path = trimmed.trim_end_matches(['\\', '/']);
    let candidate = if trimmed_path.is_empty() {
        trimmed
    } else {
        trimmed_path
    };
    let path = Path::new(candidate);
    let name = if Path::new(trimmed).is_dir() {
        path.file_name()
    } else {
        path.file_stem().or_else(|| path.file_name())
    };
    name.and_then(|value| value.to_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Nombre propuesto tras elegir un archivo o carpeta en "Examinar…".
fn suggested_shortcut_name(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    let name = if p.is_dir() {
        p.file_name()
    } else {
        p.file_stem().or_else(|| p.file_name())
    };
    name.and_then(|value| value.to_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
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

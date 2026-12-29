#![windows_subsystem = "windows"]

//! Punto de entrada de DUX: isla con pestañas, tareas, avisos, ajustes y paneles de módulos.

mod tools_panel;

use std::collections::{HashSet, VecDeque};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use chrono::{Datelike, TimeZone, Timelike};
use dux_calendar::{
    CalendarEvent, CalendarPanel, CalendarReminder, CalendarStore, expand_range, upcoming_reminders,
};
use dux_contracts::download::DownloadFormat;
use dux_contracts::task::{CancelToken, TaskEvent, TaskId};
use dux_contracts::tool::ToolOutput;
use dux_core::clock::ClockFormat;
use dux_core::config::{
    AppConfig, ConfigStore, HotkeyShortcut, HotkeysConfig, effective_open_shortcut,
};
use dux_core::i18n;
use dux_core::island::{self, Presence, ScreenState};
use dux_core::logging;
use dux_core::paths::Paths;
use dux_core::tasks::TaskManager;
use dux_downloads::{DownloadsPanel, Engine};
use dux_music::{MusicPanel, SystemMedia};
use dux_notes::{NoteStore, NotesPanel};
use dux_performance::{
    FpsSource, FpsUiState, MetricsSummary, Monitor, OverlayAnchor, PerformancePanel,
    PerformanceSettings, StoragePanel,
};
use dux_platform::dialog;
use dux_platform::gfx::{BitmapTarget, Device, dwrite_factory};
use dux_platform::hud::{Anchor, Hud};
use dux_platform::overlay::{AboveState, even_px, last_panel_key_modifiers, round_px};
use dux_platform::tray::{self, MenuEntry, Tray};
use dux_platform::window::{Panel, PanelEvent};
use dux_platform::{
    Event, Overlay, appearance, clipboard, foreground, input, shell, startup, winver,
};
use dux_ports::PortsPanel;
use dux_preview::{PreviewAction, PreviewRequest, PreviewWindow};
use dux_screentime::{ScreenTimePanel, ScreenTimeService};
use dux_search::SearchPanel;
use dux_search::apps::AppsProvider;
use dux_search::files::FilesProvider;
use dux_search::search::SearchService;
use dux_search::settings::{SettingEntry, SettingsProvider};
use dux_search::tools::{ToolEntry, ToolNameProvider};
use dux_search::web::WebProvider;
use dux_sensors::{FpsBackend, WindowsSensors};
use dux_settings::{KeyMods, KeyResult, SettingsView, TOGGLE_START_WITH_WINDOWS, format_shortcut};
use dux_taskmanager::TaskManagerPanel;
use dux_tools::ToolRegistry;
use dux_ui::motion::Anim;
use dux_ui::pill::{
    self, Content, EventItem, RecentItem, RecentStatus, Shape, ShellView, SummaryTile, TABS, Tab,
    TabId, TaskItem, Texts, TileValue, View, WeatherItem, visible_tabs,
};
use dux_ui::{HitMap, Rect, Theme, widgets};
use dux_utilities::{ExtrasPanel, PanelAction as ExtrasAction, WeatherCondition, WeatherData};
use tools_panel::{ToolsAction, ToolsPanel};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

const TIMER_CLOCK: usize = 2;
const TIMER_SMOKE: usize = 3;
const TIMER_CONFIG: usize = 4;
const TIMER_FOREGROUND: usize = 5;
const TIMER_PULSE: usize = 6;
const TIMER_MODULE: usize = 7;
// 8 estaba libre: se reutiliza para el morph de forma y margen.
const TIMER_ANIM: usize = 8;
const TIMER_HUD: usize = 9;
const TIMER_BLINK: usize = 11;
const TIMER_REMIND: usize = 12;
/// Vigila clics fuera de la isla abierta para colapsarla.
const TIMER_OUTSIDE: usize = 13;
/// Suaviza la barra de progreso de la isla cerrada mientras hay tareas activas.
const TIMER_PROGRESS: usize = 15;
/// Tick global de Varios (cronometro, recordatorios, apagado) con la isla cerrada.
const TIMER_EXTRAS: usize = 16;
/// Avance del reproductor de la ventana de vista previa.
const TIMER_PREVIEW: usize = 17;
/// Refresco del resumen del sistema de Inicio mientras la isla está abierta en Inicio.
const TIMER_HOME: usize = 18;
/// Tick de las animaciones de la ventana de Ajustes mientras haya alguna en curso.
const TIMER_SETTINGS: usize = 19;
/// Asentamiento del orden z tras un cambio de primer plano o una topmost nueva.
const TIMER_RAISE: usize = 20;
/// Cadencia del resumen del sistema de Inicio.
const HOME_REFRESH_MS: u32 = 1000;
/// Cada cuánto se relee el calendario para los próximos eventos de Inicio.
const HOME_EVENTS_TTL_MS: u64 = 30_000;
/// Próximos eventos que se guardan para Inicio (la tarjeta muestra los que caben).
const HOME_EVENTS_MAX: usize = 3;
/// Ventana de búsqueda de próximos eventos de Inicio (30 días).
const HOME_EVENTS_HORIZON_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// Tope de trabajos recientes que conserva la sesión.
const RECENT_MAX: usize = 8;
/// Cadencia de la vigilancia de clics fuera de la isla.
const OUTSIDE_POLL_MS: u32 = 80;
/// Cadencia de la barra suavizada y constante de tiempo de la interpolacion.
const PROGRESS_TICK_MS: u32 = 33;
const PROGRESS_TAU_MS: f32 = 90.0;
const SMOKE_MS: u32 = 1000;
/// Cadencia de la revisión de recordatorios de Calendario.
const REMIND_POLL_MS: u32 = 30_000;
/// Margen alrededor de la ventana de aviso para absorber el desfase de los ticks.
const REMIND_SLACK_MS: i64 = 5_000;
/// Los avisos ya mostrados se recuerdan 24 h para no repetirlos.
const REMIND_KEEP_MS: i64 = 24 * 60 * 60 * 1000;
const CONFIG_POLL_MS: u32 = 1000;
/// Espera entre lecturas de presencia para exigir dos iguales y evitar parpadeos.
const FOREGROUND_SETTLE_MS: u32 = 400;
/// Espera a que Windows asiente el orden z antes de reafirmar la isla (como PixelPerch).
const RAISE_MS: u32 = 700;
/// Cada cuántos ticks de `TIMER_CONFIG` (1 s) se sondea el orden z como red de seguridad.
const ORDER_WATCH_TICKS: u8 = 3;
/// Cadencia del pulso de actividad y de las barras indeterminadas.
const PULSE_MS: u32 = 250;
const PULSE_PERIOD_MS: u64 = 1600;
const TOAST_MS: u64 = 4000;
const DEMO_STEPS: u32 = 24;
const SETTINGS_SIZE: (f32, f32) = dux_settings::SIZE;
/// Duracion de la animacion del titulo del apartado activo.
const TITLE_ANIM_MS: u64 = 170;
/// Duracion y paso de la animacion de forma y margen entre modos de la isla.
const MORPH_MS: u64 = 240;
/// Tick comun de las animaciones de la isla (morph, titulo, hover, contenido y scroll).
const UI_TICK_MS: u32 = dux_ui::motion::TICK_MS;
const HOVER_MS: u32 = dux_ui::motion::HOVER_MS;
const CONTENT_ANIM_MS: u32 = dux_ui::motion::CONTENT_MS;
/// Duracion del desplazamiento suave de la lista de Tareas con la rueda.
const SCROLL_ANIM_MS: u32 = 180;
const CONTENT_SLIDE_DIP: f32 = dux_ui::motion::SLIDE_DIP;
/// Niveles de hover animados: una pestaña por indice de `TABS` y el boton de ajustes.
const HOVER_SLOTS: usize = TABS.len() + 1;
const SETTINGS_HOVER: usize = TABS.len();
/// Margen superior normal de la isla en DIPs; la muesca va pegada al borde.
const TOP_MARGIN_DIP: f32 = 8.0;
/// Periodo del parpadeo del caret.
const BLINK_MS: u32 = 530;
/// Cadencia fluida de Musica y cadencia normal del resto de paneles.
const MUSIC_TICK_MS: u32 = 55;
/// Cadencia de Herramientas mientras hay debounce automatico o una ejecucion en curso.
const TOOLS_TICK_MS: u32 = 33;
const MODULE_TICK_MS: u32 = 1000;
/// Conmutador Resumen/Almacenamiento/Procesos dentro de la pestana Rendimiento.
const PERF_SUB_OVERVIEW: &str = "perf.sub.overview";
const PERF_SUB_STORAGE: &str = "perf.sub.storage";
const PERF_SUB_PROCESSES: &str = "perf.sub.processes";
const PERF_SEG_H: f32 = 26.0;
/// Ancho del conmutador de 3 opciones (120 DIP por celda): "Almacenamiento" cabe holgado.
const PERF_SEG_W: f32 = 360.0;
const PERF_CONTENT_Y: f32 = 30.0;
const VK_ESCAPE: u32 = 0x1B;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_C: u32 = 0x43;
const VK_V: u32 = 0x56;
const VK_X: u32 = 0x58;
const HUD_REFRESH_MS: u32 = 1000;
/// Identificador local del atajo global que abre o cierra la isla.
const HOTKEY_OPEN_ID: i32 = 0x4455;

/// Subvista activa de la pestana Rendimiento.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PerfSection {
    #[default]
    Overview,
    Storage,
    Processes,
}

/// Aviso sonoro breve de la isla (recordatorios de Varios).
fn alert_beep() {
    #[cfg(windows)]
    {
        let _ = unsafe {
            windows::Win32::System::Diagnostics::Debug::MessageBeep(
                windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK,
            )
        };
    }
}

/// Cadencia del temporizador del modulo visible: Musica fluida, Herramientas a ~33 ms
/// mientras hay debounce o ejecucion (para el debounce y el progreso) y el resto a 1 s.
fn module_tick_ms(is_music: bool, is_tools: bool, wants_ticks: bool) -> Option<u32> {
    if !wants_ticks {
        return None;
    }
    Some(if is_music {
        MUSIC_TICK_MS
    } else if is_tools {
        TOOLS_TICK_MS
    } else {
        MODULE_TICK_MS
    })
}

/// Margen superior de destino al expandir: normal desde la pill.
fn expand_margin() -> f32 {
    TOP_MARGIN_DIP
}

/// Margen con el que se abre la isla al entrar un arrastre: desde la muesca (y=0..10)
/// se abre pegada al borde superior para que el puntero siga dentro de la ventana
/// mientras crece; desde la pill conserva el margen normal.
fn drag_open_margin(presence: Presence) -> f32 {
    if presence == Presence::Notch {
        0.0
    } else {
        TOP_MARGIN_DIP
    }
}

/// `true` si un clic en la isla cerrada debe expandirla: la pill compacta siempre y
/// la muesca solo con `expand_from_notch`. Oculta o ya abierta, nunca.
fn can_expand(presence: Presence, expanded: bool, expand_from_notch: bool) -> bool {
    if expanded {
        return false;
    }
    match presence {
        Presence::Compact => true,
        Presence::Notch => expand_from_notch,
        Presence::Hidden => false,
    }
}

/// Decide si la isla abierta debe tomar el foco de teclado: siempre que haya un campo de
/// texto activo o cuando la navegacion opcional con flechas este activada.
fn island_needs_keyboard_focus(expanded: bool, typing: bool, arrow_tabs: bool) -> bool {
    expanded && (typing || arrow_tabs)
}

/// Desplazamiento entre apartados segun la flecha horizontal pulsada (+1 derecha, -1
/// izquierda); `None` para cualquier otra tecla.
fn arrow_delta(vk: u32) -> Option<isize> {
    match vk {
        VK_LEFT => Some(-1),
        VK_RIGHT => Some(1),
        _ => None,
    }
}

/// Siguiente pestana visible en sentido ciclico (`delta` > 0 avanza, < 0 retrocede). Si la
/// pestana activa no esta entre las visibles devuelve la primera (avanzar) o la ultima
/// (retroceder); sin pestanas visibles, `None`. Con `delta` 0 no hay destino.
fn step_visible_tab(visible: &[TabId], active: TabId, delta: isize) -> Option<TabId> {
    let count = visible.len() as isize;
    if count == 0 || delta == 0 {
        return None;
    }
    let step = delta.signum();
    match visible.iter().position(|tab| *tab == active) {
        Some(index) => Some(visible[((index as isize + step).rem_euclid(count)) as usize]),
        None if step < 0 => Some(visible[(count - 1) as usize]),
        None => Some(visible[0]),
    }
}

/// Destino de una flecha entre apartados: solo si el ajuste esta activo, no se escribe en
/// un campo y el modulo activo no consumio la tecla. `None` si no aplica.
fn arrow_target(
    visible: &[TabId],
    active: TabId,
    delta: isize,
    enabled: bool,
    typing: bool,
    consumed: bool,
) -> Option<TabId> {
    if !enabled || typing || consumed {
        return None;
    }
    step_visible_tab(visible, active, delta)
}

/// Una isla abierta se cierra si la presencia confirmada cambia a otra que no es la
/// pill compacta (ocultar o entrar en muesca). Si ya estaba abierta desde la muesca,
/// la presencia no cambia y sigue abierta hasta que el usuario la cierre.
fn closes_expanded_on_presence(expanded: bool, current: Presence, next: Presence) -> bool {
    expanded && next != current && next != Presence::Compact
}

/// Decide si la isla puede reafirmarse por encima de otras ventanas topmost. `needed` es
/// el motivo (apertura, vuelta de oculta o sondeo); sin él no se toca la ventana. Nunca
/// reafirma si está oculta, si hay un juego a pantalla completa, si hay una ventana propia
/// abierta (Ajustes, vista previa) o si una ventana propia queda por encima.
fn should_reassert(
    visible: bool,
    presence_hidden: bool,
    fullscreen: bool,
    own_window_open: bool,
    own_window_above: bool,
    needed: bool,
) -> bool {
    needed && visible && !presence_hidden && !fullscreen && !own_window_open && !own_window_above
}

/// Progreso suavizado: persigue `target` con interpolacion exponencial de constante
/// `PROGRESS_TAU_MS`, de modo que la barra no da tirones entre eventos de avance.
/// Nunca se pasa del objetivo y tolera valores no finitos o fuera de 0..=1.
fn smooth_progress(current: f32, target: f32, dt_ms: f32) -> f32 {
    let target = if target.is_finite() {
        target.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let current = if current.is_finite() {
        current.clamp(0.0, 1.0)
    } else {
        target
    };
    if !dt_ms.is_finite() || dt_ms <= 0.0 {
        return current;
    }
    let alpha = 1.0 - (-dt_ms / PROGRESS_TAU_MS).exp();
    (current + (target - current) * alpha).clamp(0.0, 1.0)
}

/// Efecto que la app aplica a una transicion de la recepcion de archivos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropAction {
    None,
    /// El arrastre entra con la isla cerrada: abrirla como un clic, en la pestana activa.
    Open,
    /// El arrastre sale de una isla que abrimos nosotros: colapsarla a su forma de reposo.
    Close,
    /// El usuario suelta archivos: entregarlos en Herramientas (abriendo o cambiando
    /// de pestana si hace falta); nunca cierra la isla.
    Deliver,
}

/// Maquina pura de recepcion de archivos por arrastre sobre la isla. No hay tarjeta ni
/// vista previa: arrastrar sobre la isla cerrada la abre como un clic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DropMachine {
    /// Hay un arrastre aceptado encima de la isla.
    hovering: bool,
    /// La isla estaba cerrada al entrar el arrastre y la abrimos nosotros.
    opened_by_drag: bool,
    /// El arrastre empezo con la isla oculta: se ignora hasta que salga o suelte.
    ignored: bool,
}

impl DropMachine {
    const fn new() -> Self {
        Self {
            hovering: false,
            opened_by_drag: false,
            ignored: false,
        }
    }

    /// El arrastre entra en la ventana. Cerrada (pill o muesca) la abre como un clic;
    /// abierta se queda tal cual; oculta se ignora. Una entrada repetida no hace nada.
    fn on_enter(&mut self, presence: Presence, expanded: bool) -> DropAction {
        if self.hovering || self.ignored {
            return DropAction::None;
        }
        if presence == Presence::Hidden {
            self.ignored = true;
            return DropAction::None;
        }
        self.hovering = true;
        self.opened_by_drag = !expanded;
        if expanded {
            DropAction::None
        } else {
            DropAction::Open
        }
    }

    /// El arrastre sale de la ventana (o se cancela): solo cierra si la abrimos nosotros.
    fn on_leave(&mut self) -> DropAction {
        if self.ignored {
            self.ignored = false;
            return DropAction::None;
        }
        if !self.hovering {
            return DropAction::None;
        }
        self.hovering = false;
        if std::mem::take(&mut self.opened_by_drag) {
            DropAction::Close
        } else {
            DropAction::None
        }
    }

    /// El usuario suelta los archivos: se entregan en Herramientas y la isla queda abierta.
    /// Una suelta sin entrada previa tambien entrega (la app abre la isla si estaba cerrada).
    fn on_drop(&mut self) -> DropAction {
        if self.ignored {
            self.ignored = false;
            return DropAction::None;
        }
        self.hovering = false;
        self.opened_by_drag = false;
        DropAction::Deliver
    }

    /// Cancela el estado de arrastre (colapso manual, ocultar o cierre de la app).
    fn reset(&mut self) {
        *self = Self::new();
    }
}

/// Colapsar la isla abierta cuando empieza una pulsacion (flanco de bajada) fuera de ella.
fn should_collapse_on_click(expanded: bool, was_down: bool, down: bool, inside: bool) -> bool {
    expanded && !was_down && down && !inside
}

/// Colapsar la isla abierta cuando el primer plano pasa de `previous` a otra ventana ajena.
/// El foco de la propia aplicacion (tomado para escribir o devuelto al cambiar de seccion)
/// no cuenta como clic fuera.
fn should_collapse_on_foreground(now_fg: isize, previous: isize, now_is_ours: bool) -> bool {
    now_fg != 0 && now_fg != previous && !now_is_ours
}

/// Cuantiza una forma a la rejilla de píxeles del monitor: ancho par, alto y radio enteros,
/// de vuelta a DIPs. Así la ventana y el contenido se centran en píxeles exactos por frame.
fn quantize_shape(shape: Shape, scale: f32) -> Shape {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    Shape {
        width: even_px(shape.width, scale) as f32 / scale,
        height: round_px(shape.height, scale).max(1) as f32 / scale,
        radius: round_px(shape.radius, scale).max(0) as f32 / scale,
    }
}

/// Ajustes de Rendimiento de esta sesión: la superposición empieza siempre apagada aunque
/// el archivo de la sesión anterior la dejara activa. No se escribe el archivo: el usuario
/// puede volver a activarla en el panel y al reiniciar DUX vuelve a estar apagada.
fn session_performance_settings(mut settings: PerformanceSettings) -> PerformanceSettings {
    settings.overlay = false;
    settings
}

/// Progreso 0..=1 de la animacion del titulo con ease-out cubico.
fn title_progress(elapsed_ms: u64) -> f32 {
    ease_out_cubic(elapsed_ms as f32 / TITLE_ANIM_MS as f32)
}

/// Progreso 0..=1 del morph de forma con un resorte critico suave (arranca y frena
/// sin salto en los extremos).
fn morph_progress(elapsed_ms: u64) -> f32 {
    dux_ui::motion::ease_out_soft(elapsed_ms as f32 / MORPH_MS as f32)
}

/// Curva ease-out cubica para animaciones con progreso 0..=1.
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// `true` si alguna animación de la isla sigue viva en `now`: morph, título, contenido,
/// scroll de Tareas o algún nivel de hover. Decide si `TIMER_ANIM` queda armado.
fn island_motion_active(
    now: Instant,
    morph: bool,
    title: bool,
    content: &Anim,
    scroll: &Anim,
    hovers: &[Anim],
) -> bool {
    morph
        || title
        || !content.finished(now)
        || !scroll.finished(now)
        || hovers.iter().any(|anim| !anim.finished(now))
}

/// Forma en reposo (isla cerrada) según la presencia.
fn rest_shape(presence: Presence) -> Shape {
    match presence {
        Presence::Hidden => Shape::SLIM,
        Presence::Notch => Shape::NOTCH,
        Presence::Compact => Shape::SLIM,
    }
}

/// Margen superior en DIPs según la presencia: la muesca va pegada al borde.
fn target_margin(presence: Presence) -> f32 {
    match presence {
        Presence::Hidden | Presence::Compact => TOP_MARGIN_DIP,
        Presence::Notch => 0.0,
    }
}

/// Contenido que dibuja la isla cerrada o abierta según la presencia.
fn pill_content(presence: Presence, expanded: bool) -> Content {
    if expanded {
        Content::Expanded
    } else if presence == Presence::Notch {
        Content::Notch
    } else {
        Content::Slim
    }
}

/// Subvista que corresponde a la region pulsada del conmutador de Rendimiento.
fn perf_section_for(id: &str) -> Option<PerfSection> {
    match id {
        PERF_SUB_OVERVIEW => Some(PerfSection::Overview),
        PERF_SUB_STORAGE => Some(PerfSection::Storage),
        PERF_SUB_PROCESSES => Some(PerfSection::Processes),
        _ => None,
    }
}

/// Rect del conmutador Resumen/Almacenamiento/Procesos en coordenadas del area de contenido.
fn perf_segmented_rect(width: f32) -> Rect {
    let w = PERF_SEG_W.min((width - 28.0).max(0.0));
    Rect::new(14.0, 0.0, w, PERF_SEG_H)
}

/// Indice marcado del conmutador de sub-pestanas de Rendimiento.
fn perf_section_index(section: PerfSection) -> usize {
    match section {
        PerfSection::Overview => 0,
        PerfSection::Storage => 1,
        PerfSection::Processes => 2,
    }
}

/// Texto traducido de una clave con respaldo en espanol si aun no esta en los locales.
fn text_or(key: &str, fallback: &str) -> String {
    let value = i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Comandos del menú contextual.
const CMD_SETTINGS: u32 = 1;
const CMD_QUIT: u32 = 2;

/// Mitad de la franja superior central que se vigila, en DIPs (isla colapsada más margen).
const BAND_HALF_DIP: f32 = 90.0;

struct Toast {
    text: String,
    until: Instant,
}

/// Próximo evento de Calendario ya resuelto para la tarjeta de Inicio.
#[derive(Clone, Debug, PartialEq, Eq)]
struct UpcomingEvent {
    title: String,
    start_ms: i64,
    all_day: bool,
}

/// Transicion animada de forma entre modos de la isla. El margen no se interpola: se fija
/// al destino al empezar, para que la región visible solo cambie de tamaño y no de anclaje.
#[derive(Clone, Copy, Debug)]
struct Morph {
    from: Shape,
    to: Shape,
    start: Instant,
    /// El contenido visible durante el morph es la tarjeta expandida (abrir o cerrar).
    content_expanded: bool,
}

struct SettingsWindow {
    panel: Panel,
    view: SettingsView,
    hits: HitMap,
}

/// Resultado del analisis de un enlace de descarga.
type ProbeOutcome = Result<Vec<DownloadFormat>, String>;

/// Trabajo de captura de FPS que se ejecuta en un hilo de trabajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FpsJob {
    Start,
    Stop,
}

/// Pareja (trabajo, resultado) que deja el hilo de FPS para el hilo de UI.
type FpsOutcome = (FpsJob, Result<(), String>);

/// Fuente visible de FPS a partir del backend de sensores.
fn fps_source(backend: FpsBackend) -> FpsSource {
    match backend {
        FpsBackend::FrameView => FpsSource::FrameView,
        FpsBackend::PresentMon => FpsSource::PresentMon,
    }
}

/// Estado inicial del control de FPS: activo solo si la captura ya estaba en marcha.
fn initial_fps_state(running: bool, backend: Option<FpsBackend>) -> FpsUiState {
    if running {
        FpsUiState::Active {
            source: backend.map(fps_source),
        }
    } else {
        FpsUiState::Inactive
    }
}

/// Estado del panel tras terminar un trabajo de FPS: `Stop` vuelve a `Inactive`; `Start`
/// deja `Active` con la fuente (si se conoce) o `Failed` con el mensaje real del error.
fn fps_outcome_state(
    job: FpsJob,
    result: Result<(), String>,
    source: Option<FpsSource>,
) -> FpsUiState {
    match job {
        FpsJob::Stop => FpsUiState::Inactive,
        FpsJob::Start => match result {
            Ok(()) => FpsUiState::Active { source },
            Err(error) => FpsUiState::Failed(error),
        },
    }
}

/// Modulo embebido en una pestana de la isla.
#[allow(clippy::large_enum_variant)]
enum Module {
    Tools(ToolsPanel),
    Notes(NotesPanel),
    Calendar(CalendarPanel),
    Search(SearchPanel),
    Music(MusicPanel),
    ScreenTime(ScreenTimePanel),
    Performance(PerformancePanel),
    Downloads(DownloadsPanel),
    Ports(PortsPanel),
    Extras(ExtrasPanel),
}

/// Accion de un panel de modulo que la app debe ejecutar.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ModuleAction {
    Copy(String),
    Open(String),
    Reveal(String),
    /// El panel de Descargas pide elegir la carpeta de destino de las nuevas descargas.
    PickDownloadsFolder,
}

impl Module {
    fn draw_embedded(
        &mut self,
        painter: &mut dux_ui::Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> dux_ui::Result<()> {
        match self {
            Module::Tools(panel) => panel.draw_embedded(painter, theme, size),
            Module::Notes(panel) => panel.draw_embedded(painter, theme, size),
            Module::Calendar(panel) => panel.draw_embedded(painter, theme, size),
            Module::Search(panel) => panel.draw_embedded(painter, theme, size),
            Module::Music(panel) => panel.draw_embedded(painter, theme, size),
            Module::ScreenTime(panel) => panel.draw_embedded(painter, theme, size),
            Module::Performance(panel) => panel.draw_embedded(painter, theme, size),
            Module::Downloads(panel) => panel.draw_embedded(painter, theme, size),
            Module::Ports(panel) => panel.draw_embedded(painter, theme, size),
            Module::Extras(panel) => panel.draw_embedded(painter, theme, size),
        }
    }

    fn click(&mut self, x: f32, y: f32) -> Option<ModuleAction> {
        match self {
            Module::Tools(panel) => panel.click(x, y).map(|action| match action {
                ToolsAction::Copy(text) => ModuleAction::Copy(text),
                ToolsAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Notes(panel) => panel.click(x, y).map(|action| match action {
                dux_notes::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_notes::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Calendar(panel) => panel.click(x, y).map(|action| match action {
                dux_calendar::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_calendar::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Search(panel) => panel.click(x, y).map(|action| match action {
                dux_search::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_search::PanelAction::Open(target) => ModuleAction::Open(target),
                dux_search::PanelAction::Reveal(target) => ModuleAction::Reveal(target),
            }),
            Module::Music(panel) => panel.click(x, y).map(|action| match action {
                dux_music::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_music::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::ScreenTime(panel) => panel.click(x, y).map(|action| match action {
                dux_screentime::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_screentime::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Performance(panel) => panel.click(x, y).map(|action| match action {
                dux_performance::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_performance::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Downloads(panel) => panel.click(x, y).map(|action| match action {
                dux_downloads::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_downloads::PanelAction::Open(target) => ModuleAction::Open(target),
                dux_downloads::PanelAction::PickFolder => ModuleAction::PickDownloadsFolder,
            }),
            Module::Ports(panel) => panel.click(x, y).map(|action| match action {
                dux_ports::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_ports::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Extras(panel) => panel.click(x, y).map(|action| match action {
                ExtrasAction::Copy(text) => ModuleAction::Copy(text),
                ExtrasAction::Open(target) => ModuleAction::Open(target),
            }),
        }
    }

    fn take_action(&mut self) -> Option<ModuleAction> {
        if let Module::Search(panel) = self {
            panel.take_action().map(|action| match action {
                dux_search::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_search::PanelAction::Open(target) => ModuleAction::Open(target),
                dux_search::PanelAction::Reveal(target) => ModuleAction::Reveal(target),
            })
        } else {
            None
        }
    }

    fn is_typing(&self) -> bool {
        match self {
            Module::Tools(panel) => panel.is_typing(),
            Module::Notes(panel) => panel.is_typing(),
            Module::Calendar(panel) => panel.is_typing(),
            Module::Search(panel) => panel.is_typing(),
            Module::Music(panel) => panel.is_typing(),
            Module::ScreenTime(panel) => panel.is_typing(),
            Module::Performance(panel) => panel.is_typing(),
            Module::Downloads(panel) => panel.is_typing(),
            Module::Ports(panel) => panel.is_typing(),
            Module::Extras(panel) => panel.is_typing(),
        }
    }

    fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match self {
            Module::Tools(panel) => panel.key(vk, ctrl, shift),
            Module::Notes(panel) => panel.key(vk, ctrl, shift),
            Module::Calendar(panel) => panel.key(vk, ctrl, shift),
            Module::Search(panel) => panel.key(vk, ctrl, shift),
            Module::Music(panel) => panel.key(vk, ctrl, shift),
            Module::ScreenTime(panel) => panel.key(vk, ctrl, shift),
            Module::Performance(panel) => panel.key(vk, ctrl, shift),
            Module::Downloads(panel) => panel.key(vk, ctrl, shift),
            Module::Ports(panel) => panel.key(vk, ctrl, shift),
            Module::Extras(panel) => panel.key(vk, ctrl, shift),
        }
    }

    fn char_input(&mut self, ch: char) -> bool {
        match self {
            Module::Tools(panel) => panel.char_input(ch),
            Module::Notes(panel) => panel.char_input(ch),
            Module::Calendar(panel) => panel.char_input(ch),
            Module::Search(panel) => panel.char_input(ch),
            Module::Music(panel) => panel.char_input(ch),
            Module::ScreenTime(panel) => panel.char_input(ch),
            Module::Performance(panel) => panel.char_input(ch),
            Module::Downloads(panel) => panel.char_input(ch),
            Module::Ports(panel) => panel.char_input(ch),
            Module::Extras(panel) => panel.char_input(ch),
        }
    }

    fn wheel(&mut self, delta: i32) -> bool {
        match self {
            Module::Tools(panel) => panel.wheel(delta),
            Module::Notes(panel) => panel.wheel(delta),
            Module::Calendar(panel) => panel.wheel(delta),
            Module::Search(panel) => panel.wheel(delta),
            Module::Music(panel) => panel.wheel(delta),
            Module::ScreenTime(panel) => panel.wheel(delta),
            Module::Performance(panel) => panel.wheel(delta),
            Module::Downloads(panel) => panel.wheel(delta),
            Module::Ports(panel) => panel.wheel(delta),
            Module::Extras(panel) => panel.wheel(delta),
        }
    }

    fn paste(&mut self, text: &str) -> bool {
        match self {
            Module::Tools(panel) => panel.paste(text),
            Module::Notes(panel) => panel.paste(text),
            Module::Calendar(panel) => panel.paste(text),
            Module::Search(panel) => panel.paste(text),
            Module::Music(panel) => panel.paste(text),
            Module::ScreenTime(panel) => panel.paste(text),
            Module::Performance(panel) => panel.paste(text),
            Module::Downloads(panel) => panel.paste(text),
            Module::Ports(panel) => panel.paste(text),
            Module::Extras(panel) => panel.paste(text),
        }
    }

    fn copy(&self) -> Option<String> {
        match self {
            Module::Tools(panel) => panel.copy(),
            Module::Notes(panel) => panel.copy(),
            Module::Calendar(panel) => panel.copy(),
            Module::Search(panel) => panel.copy(),
            Module::Music(panel) => panel.copy(),
            Module::ScreenTime(panel) => panel.copy(),
            Module::Performance(panel) => panel.copy(),
            Module::Downloads(panel) => panel.copy(),
            Module::Ports(panel) => panel.copy(),
            Module::Extras(panel) => panel.copy(),
        }
    }

    fn wants_ticks(&self) -> bool {
        match self {
            Module::Tools(panel) => panel.wants_ticks(),
            Module::Search(panel) => panel.wants_ticks(),
            Module::ScreenTime(panel) => panel.wants_ticks(),
            Module::Performance(panel) => panel.wants_ticks(),
            Module::Downloads(panel) => panel.wants_ticks(),
            Module::Ports(panel) => panel.wants_ticks(),
            Module::Extras(panel) => panel.wants_ticks(),
            // Musica solo pide refresco mientras suena; en pausa o sin sesion es estatica.
            Module::Music(panel) => panel.wants_ticks(),
            _ => false,
        }
    }

    fn tick(&mut self) {
        match self {
            Module::Tools(panel) => panel.tick(),
            Module::Search(panel) => {
                panel.tick();
            }
            Module::ScreenTime(panel) => panel.tick(),
            Module::Performance(panel) => panel.tick(),
            Module::Downloads(panel) => panel.tick(),
            Module::Ports(panel) => panel.tick(),
            Module::Extras(panel) => panel.tick(),
            _ => {}
        }
    }

    fn is_music(&self) -> bool {
        matches!(self, Module::Music(_))
    }

    fn set_blink(&mut self, on: bool) {
        match self {
            Module::Tools(panel) => panel.set_blink(on),
            Module::Notes(panel) => panel.set_blink(on),
            Module::Calendar(panel) => panel.set_blink(on),
            Module::Search(panel) => panel.set_blink(on),
            Module::Downloads(panel) => panel.set_blink(on),
            Module::Ports(panel) => panel.set_blink(on),
            Module::Extras(panel) => panel.set_blink(on),
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        match self {
            Module::Tools(panel) => panel.mouse_move(x, y),
            Module::ScreenTime(panel) => panel.mouse_move(x, y),
            Module::Performance(panel) => panel.mouse_move(x, y),
            Module::Ports(panel) => panel.mouse_move(x, y),
            Module::Extras(panel) => panel.mouse_move(x, y),
            Module::Music(panel) => panel.mouse_move(x, y),
            Module::Calendar(panel) => panel.mouse_move(x, y),
            Module::Downloads(panel) => panel.mouse_move(x, y),
            _ => false,
        }
    }

    fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        match self {
            Module::Performance(panel) => panel.mouse_up(x, y),
            Module::Music(panel) => panel.mouse_up(x, y),
            _ => false,
        }
    }

    fn cancel_drag(&mut self) -> bool {
        match self {
            Module::Performance(panel) => panel.cancel_drag(),
            Module::Music(panel) => panel.cancel_drag(),
            _ => false,
        }
    }

    fn is_dragging(&self) -> bool {
        match self {
            Module::Performance(panel) => panel.dragging(),
            Module::Music(panel) => panel.is_dragging(),
            _ => false,
        }
    }

    fn take_tool_run(&mut self) -> Option<tools_panel::ToolRunRequest> {
        if let Module::Tools(panel) = self {
            panel.take_run_request()
        } else {
            None
        }
    }

    fn take_tool_favorites(&mut self) -> Option<Vec<String>> {
        if let Module::Tools(panel) = self {
            panel.take_favorites_change()
        } else {
            None
        }
    }

    fn take_cancel_request(&mut self) -> bool {
        if let Module::Tools(panel) = self {
            panel.take_cancel_request()
        } else {
            false
        }
    }

    fn set_tool_progress(&mut self, fraction: Option<f32>, message: Option<String>) {
        if let Module::Tools(panel) = self {
            panel.set_progress(fraction, message);
        }
    }

    fn set_tool_result(&mut self, run_id: u64, result: Result<ToolOutput, String>) {
        if let Module::Tools(panel) = self {
            panel.set_result_for(run_id, result);
        }
    }

    fn take_dropped_paths(&mut self, paths: &[String]) -> bool {
        if let Module::Tools(panel) = self {
            panel.accept_dropped_paths(paths)
        } else {
            false
        }
    }

    fn select_tool(&mut self, id: &str) -> bool {
        if let Module::Tools(panel) = self {
            panel.select_tool(id)
        } else {
            false
        }
    }

    fn take_pending_probe(&mut self) -> Option<String> {
        if let Module::Downloads(panel) = self {
            panel.pending_probe()
        } else {
            None
        }
    }

    fn set_probe_result(&mut self, result: Result<Vec<DownloadFormat>, String>) {
        if let Module::Downloads(panel) = self {
            panel.set_probe_result(result);
        }
    }
}

/// Ejecucion de una herramienta en curso.
struct ToolsRun {
    task_id: TaskId,
    receiver: Receiver<Result<ToolOutput, String>>,
    /// Identificador de la peticion; los resultados de ejecuciones viejas se descartan.
    run_id: u64,
}

/// Decision de la maquina de histeresis de presencia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateAction {
    /// La lectura coincide con la presencia aplicada.
    Idle,
    /// Primera lectura distinta: hay que esperar otra igual.
    Wait,
    /// Bloqueada (isla abierta o con foco): se pospone y se rearma.
    Rearm,
    /// Dos lecturas iguales: aplicar la nueva presencia.
    Apply(Presence),
}

/// Maquina pura de histeresis: un cambio de presencia exige dos lecturas iguales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PresenceGate {
    applied: Presence,
    pending: Option<Presence>,
}

impl PresenceGate {
    const fn new(applied: Presence) -> Self {
        Self {
            applied,
            pending: None,
        }
    }

    fn reset(&mut self, applied: Presence) {
        self.applied = applied;
        self.pending = None;
    }

    fn on_reading(&mut self, reading: Presence, blocked: bool) -> GateAction {
        if blocked {
            self.pending = None;
            return GateAction::Rearm;
        }
        if reading == self.applied {
            self.pending = None;
            return GateAction::Idle;
        }
        match self.pending {
            Some(pending) if pending == reading => {
                self.pending = None;
                self.applied = reading;
                GateAction::Apply(reading)
            }
            _ => {
                self.pending = Some(reading);
                GateAction::Wait
            }
        }
    }
}

/// Estado de la isla: shell de pestanas, reloj, tareas, ventanas auxiliares y presencia.
/// Hilo de muestreo del resumen de Inicio. La primera apertura de `WindowsSensors`
/// (PDH/NVML) tarda más de un segundo y no debe bloquear la animación de la isla.
struct HomeWorker {
    requests: mpsc::Sender<()>,
    latest: Arc<Mutex<Option<MetricsSummary>>>,
}

fn start_home_worker(waker: dux_platform::overlay::Waker) -> HomeWorker {
    let (requests, receiver) = mpsc::channel::<()>();
    let latest: Arc<Mutex<Option<MetricsSummary>>> = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&latest);
    let _ = thread::Builder::new()
        .name("dux-home".into())
        .spawn(move || {
            let mut sensors: Option<WindowsSensors> = None;
            while receiver.recv().is_ok() {
                if sensors.is_none() {
                    match WindowsSensors::new() {
                        Ok(opened) => sensors = Some(opened),
                        Err(error) => {
                            logging::warn(&format!(
                                "no se pudieron abrir los sensores de Inicio: {error}"
                            ));
                            return;
                        }
                    }
                }
                let Some(sensors) = sensors.as_ref() else {
                    continue;
                };
                let summary = MetricsSummary::from_samples(&sensors.sample_summary());
                *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(summary);
                waker.wake_tasks();
            }
        });
    HomeWorker { requests, latest }
}

struct App {
    theme: Theme,
    device: Arc<Device>,
    config: ConfigStore,
    config_mtime: Option<SystemTime>,
    tray: Tray,
    tasks: TaskManager,
    task_events: Arc<Mutex<Vec<TaskEvent>>>,
    presence: Presence,
    gate: PresenceGate,
    /// Forma actual de la ventana (interpolada durante el morph).
    shape: Shape,
    /// Margen superior actual de la ventana en DIPs (interpolado durante el morph).
    margin: f32,
    morph: Option<Morph>,
    expanded: bool,
    active: TabId,
    hover_tab: Option<TabId>,
    /// El puntero está sobre el botón de ajustes de la cabecera.
    hover_settings: bool,
    /// Nivel de hover 0..=1 de cada pestaña y del botón de ajustes; se anima con el
    /// tick común de UI y se apaga cuando todos los niveles llegan a su destino.
    hover_anims: [Anim; HOVER_SLOTS],
    /// Progreso 0..=1 de entrada del contenido al abrir o cambiar de pestaña.
    content_anim: Anim,
    /// `TIMER_ANIM` está armado ahora mismo; evita rearmarlo en cada repintado.
    motion_armed: bool,
    /// `TIMER_SETTINGS` está armado ahora mismo.
    settings_timer_armed: bool,
    /// `TIMER_RAISE` está armado ahora mismo.
    raise_armed: bool,
    /// Al vencer `TIMER_RAISE` se reafirma aunque no se detecte una topmost encima.
    raise_force: bool,
    /// Contador de ticks de `TIMER_CONFIG` para el sondeo periódico del orden z.
    order_watch: u8,
    pointer: Option<(f32, f32)>,
    clock: String,
    hits: HitMap,
    toast: Option<Toast>,
    pulse_on: bool,
    settings: Option<SettingsWindow>,
    taskmanager: Option<TaskManagerPanel>,
    storage: Option<StoragePanel>,
    perf_section: PerfSection,
    title_anim: f32,
    title_anim_start: Option<Instant>,
    /// Origen del contenido respecto a la ventana en DIPs (desplazamiento del morph); se
    /// descuenta al convertir clics y punteros a coordenadas del contenido.
    content_origin: (f32, f32),
    blink_on: bool,
    blink_armed: bool,
    module_timer: Option<u32>,
    /// Cadencia del timer global de Varios (`TIMER_EXTRAS`) mientras esta armado.
    extras_timer: Option<u32>,
    hud: Option<Hud>,
    /// Ventana externa de vista previa visual de Herramientas (imagen, PDF, vídeo, audio).
    preview: Option<PreviewWindow>,
    /// Cadencia del timer de reproduccion de la vista previa mientras esta armado.
    preview_timer: Option<u32>,
    tabs: Vec<Option<Module>>,
    probe_result: Arc<Mutex<Option<ProbeOutcome>>>,
    /// Resultado del ultimo trabajo de FPS terminado en segundo plano.
    fps_result: Arc<Mutex<Option<FpsOutcome>>>,
    /// Trabajo de FPS en curso (`None` si no hay ninguno).
    fps_job: Option<FpsJob>,
    /// Hilo del trabajo de FPS en curso, para esperarlo al cerrar DUX.
    fps_worker: Option<thread::JoinHandle<()>>,
    tools_task: Option<ToolsRun>,
    /// Hilo que muestrea el resumen de Inicio fuera del hilo de UI.
    home_worker: Option<HomeWorker>,
    /// Último resumen del sistema muestreado para Inicio.
    home_summary: Option<MetricsSummary>,
    /// Hay que muestrear y releer eventos en el próximo dibujo de Inicio.
    home_due: bool,
    /// Cadencia armada de `TIMER_HOME` mientras Inicio está visible.
    home_timer: Option<u32>,
    /// Próximos eventos de Calendario en caché para Inicio.
    home_events: Vec<UpcomingEvent>,
    /// Instante de la última lectura del calendario para Inicio.
    home_events_at: Option<Instant>,
    /// Desplazamiento vertical dibujado de la lista de Tareas en DIPs.
    running_scroll: f32,
    /// Destino del scroll suave de la rueda en la lista de Tareas.
    running_scroll_target: f32,
    /// Aproxima `running_scroll` al objetivo; al terminar queda asentada y sin timer.
    running_scroll_anim: Anim,
    /// Trabajos terminados en esta sesión (el más nuevo primero), con tope `RECENT_MAX`.
    recent: VecDeque<RecentItem>,
    paths: Paths,
    tools_registry: Arc<ToolRegistry>,
    screentime: Arc<ScreenTimeService>,
    /// Recordatorios de Calendario ya avisados: (id de evento, hora del aviso).
    reminded: HashSet<(String, i64)>,
    /// Estado del boton izquierdo en la ultima lectura de la vigilancia de clics.
    left_was_down: bool,
    /// Ultima ventana ajena en primer plano; si el primer plano pasa a otra app se colapsa.
    outside_foreground: Option<isize>,
    /// Si `TIMER_OUTSIDE` esta armado.
    outside_armed: bool,
    /// Recepcion de archivos por arrastre: si la abrimos nosotros y estado a ignorar.
    drop: DropMachine,
    /// Progreso suavizado 0..=1 de la primera tarea para la barra de la isla cerrada.
    bar_progress: f32,
    /// Id de la tarea cuya barra se esta suavizando.
    bar_task: Option<u64>,
    /// Si `TIMER_PROGRESS` esta armado.
    progress_armed: bool,
    progress_last: Instant,
    /// Combinación del atajo global registrada ahora mismo con la ventana del overlay.
    hotkey: Option<HotkeyShortcut>,
    started: bool,
    smoke: bool,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    fn new(
        theme: Theme,
        device: Arc<Device>,
        config: ConfigStore,
        config_mtime: Option<SystemTime>,
        tray: Tray,
        tasks: TaskManager,
        task_events: Arc<Mutex<Vec<TaskEvent>>>,
        smoke: bool,
        scale: f32,
        paths: Paths,
        tools_registry: Arc<ToolRegistry>,
        screentime: Arc<ScreenTimeService>,
    ) -> Self {
        let mut app = Self {
            theme,
            device,
            config,
            config_mtime,
            tray,
            tasks,
            task_events,
            presence: Presence::Compact,
            gate: PresenceGate::new(Presence::Compact),
            shape: Shape::SLIM,
            margin: TOP_MARGIN_DIP,
            morph: None,
            expanded: false,
            active: TabId::Home,
            hover_tab: None,
            hover_settings: false,
            hover_anims: std::array::from_fn(|_| Anim::settled(0.0)),
            content_anim: Anim::settled(1.0),
            motion_armed: false,
            settings_timer_armed: false,
            raise_armed: false,
            raise_force: false,
            order_watch: 0,
            pointer: None,
            clock: String::new(),
            hits: HitMap::default(),
            toast: None,
            pulse_on: false,
            settings: None,
            taskmanager: None,
            storage: None,
            perf_section: PerfSection::Overview,
            title_anim: 1.0,
            title_anim_start: None,
            content_origin: (0.0, 0.0),
            blink_on: true,
            blink_armed: false,
            module_timer: None,
            extras_timer: None,
            hud: None,
            preview: None,
            preview_timer: None,
            tabs: (0..TABS.len()).map(|_| None).collect(),
            probe_result: Arc::new(Mutex::new(None)),
            fps_result: Arc::new(Mutex::new(None)),
            fps_job: None,
            fps_worker: None,
            tools_task: None,
            home_worker: None,
            home_summary: None,
            home_due: true,
            home_timer: None,
            home_events: Vec::new(),
            home_events_at: None,
            running_scroll: 0.0,
            running_scroll_target: 0.0,
            running_scroll_anim: Anim::settled(0.0),
            recent: VecDeque::new(),
            paths,
            tools_registry,
            screentime,
            reminded: HashSet::new(),
            left_was_down: false,
            outside_foreground: None,
            outside_armed: false,
            drop: DropMachine::new(),
            bar_progress: 0.0,
            bar_task: None,
            progress_armed: false,
            progress_last: Instant::now(),
            hotkey: None,
            started: false,
            smoke,
        };
        app.clock = current_clock(app.clock_format());
        app.presence = app.screen_presence(scale);
        app.gate.reset(app.presence);
        app.shape = rest_shape(app.presence);
        app.margin = target_margin(app.presence);
        app
    }

    fn clock_format(&self) -> ClockFormat {
        self.config.current().general.clock_format
    }

    /// Lo que tapa la isla en su monitor (pantalla completa y franja superior).
    fn foreground_state(&self, scale: f32) -> foreground::ForegroundState {
        let band = band_half_px(scale);
        match foreground::primary_monitor_rect() {
            Some(monitor) => foreground::probe_on(band, monitor),
            None => foreground::probe(band),
        }
    }

    /// Presencia según la ventana en primer plano y la configuración de la isla.
    fn screen_presence(&self, scale: f32) -> Presence {
        let probe = self.foreground_state(scale);
        island::presence(
            ScreenState {
                fullscreen: probe.fullscreen,
                covered: probe.covered,
            },
            &self.config.current().island,
        )
    }

    /// Arma el asentamiento del orden z sin reiniciarlo si ya está en marcha; `force`
    /// indica que al vencer se reafirme aunque no se detecte una topmost encima.
    fn arm_raise(&mut self, overlay: &Overlay, force: bool) {
        self.raise_force |= force;
        if self.raise_armed {
            return;
        }
        self.raise_armed = true;
        overlay.set_timer(TIMER_RAISE, RAISE_MS);
    }

    /// Reafirma la isla frente a otras ventanas topmost si la decisión lo permite.
    /// `requested` fuerza la reafirmación (apertura, cambio de pestaña, salida de
    /// Ajustes); sin él solo actúa si perdió el topmost o hay una topmost ajena encima.
    fn reassert_island(&mut self, overlay: &Overlay, requested: bool) {
        let visible = overlay.is_visible();
        let presence_hidden = self.presence == Presence::Hidden;
        let own_window_open = self.settings.is_some() || self.preview.is_some();
        let can_check = visible && !presence_hidden && !own_window_open;
        let above = if can_check {
            overlay.above_state()
        } else {
            AboveState::default()
        };
        let needed = requested || above.lost_topmost || above.foreign_topmost;
        let fullscreen = can_check && needed && self.foreground_state(overlay.scale()).fullscreen;
        if should_reassert(
            visible,
            presence_hidden,
            fullscreen,
            own_window_open,
            above.own_above,
            needed,
        ) {
            overlay.bring_to_front();
        }
    }

    /// Red de seguridad periódica del orden z: cada `ORDER_WATCH_TICKS` segundos de
    /// `TIMER_CONFIG` comprueba de forma barata si la isla quedó debajo de otra ventana.
    fn watch_order(&mut self, overlay: &Overlay) {
        self.order_watch = (self.order_watch + 1) % ORDER_WATCH_TICKS;
        if self.order_watch == 0 {
            self.reassert_island(overlay, false);
        }
    }

    /// Anima la forma hasta el destino; `content_expanded` indica que durante el morph se
    /// dibuja la tarjeta expandida (abrir hacia una pestaña o cerrar desde ella). El margen
    /// se fija al destino desde el primer fotograma; si la forma ya coincide, corta y repinta.
    fn animate_to(
        &mut self,
        overlay: &mut Overlay,
        to: Shape,
        to_margin: f32,
        content_expanded: bool,
    ) -> AnyResult<()> {
        self.margin = to_margin;
        if self.shape == to {
            self.morph = None;
            return self.render(overlay);
        }
        self.morph = Some(Morph {
            from: self.shape,
            to,
            start: Instant::now(),
            content_expanded,
        });
        self.render(overlay)
    }

    /// Reajusta los niveles de hover animados hacia la pestaña o botón bajo el puntero.
    /// Cada nivel conserva su valor actual como origen, también al salir del hover.
    fn retarget_hovers(&mut self, now: Instant) {
        for (slot, anim) in self.hover_anims.iter_mut().enumerate() {
            let target = if !self.expanded {
                0.0
            } else if slot == SETTINGS_HOVER {
                if self.hover_settings { 1.0 } else { 0.0 }
            } else if self
                .hover_tab
                .and_then(tab_index)
                .is_some_and(|index| index == slot)
            {
                1.0
            } else {
                0.0
            };
            anim.retarget(now, target, HOVER_MS);
        }
    }

    /// Niveles de hover 0..=1 del fotograma actual, listos para `ShellView`.
    fn hover_levels(&self, now: Instant) -> [f32; HOVER_SLOTS] {
        std::array::from_fn(|slot| self.hover_anims[slot].value(now))
    }

    /// `true` mientras alguna animación de la isla siga avanzando.
    fn motion_active(&self, now: Instant) -> bool {
        island_motion_active(
            now,
            self.morph.is_some(),
            self.title_anim_start.is_some(),
            &self.content_anim,
            &self.running_scroll_anim,
            &self.hover_anims,
        )
    }

    /// Arma el tick común de UI solo si hay algo animándose y aún no estaba armado;
    /// cuando todo termina lo apaga. No reinicia un tick ya en marcha.
    fn arm_motion_timer(&mut self, overlay: &Overlay) {
        if self.motion_active(Instant::now()) {
            if !self.motion_armed {
                self.motion_armed = true;
                overlay.set_timer(TIMER_ANIM, UI_TICK_MS);
            }
        } else {
            self.stop_motion_timer(overlay);
        }
    }

    /// Desarma el tick común de UI si estaba activo.
    fn stop_motion_timer(&mut self, overlay: &Overlay) {
        if self.motion_armed {
            self.motion_armed = false;
            overlay.clear_timer(TIMER_ANIM);
        }
    }

    /// Desarma el tick de animaciones de Ajustes si estaba activo.
    fn stop_settings_timer(&mut self, overlay: &Overlay) {
        if self.settings_timer_armed {
            self.settings_timer_armed = false;
            overlay.clear_timer(TIMER_SETTINGS);
        }
    }

    /// Arranca la entrada del contenido (opacidad y deslizamiento vertical leve).
    fn start_content_anim(&mut self, now: Instant) {
        self.content_anim = Anim::new(now, 0.0, 1.0, CONTENT_ANIM_MS);
    }

    /// Avanza todas las animaciones de la isla con un solo tick y repinta; el render
    /// vuelve a armar el timer solo si aún queda movimiento.
    fn step_motion(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let now = Instant::now();
        if let Some(morph) = self.morph {
            let elapsed = now.saturating_duration_since(morph.start).as_millis() as u64;
            if elapsed >= MORPH_MS {
                self.shape = morph.to;
                self.morph = None;
            } else {
                let eased = morph_progress(elapsed);
                self.shape = Shape::lerp(morph.from, morph.to, eased);
            }
        }
        if let Some(start) = self.title_anim_start {
            let elapsed = now.saturating_duration_since(start).as_millis() as u64;
            self.title_anim = title_progress(elapsed);
            if self.title_anim >= 1.0 {
                self.title_anim = 1.0;
                self.title_anim_start = None;
            }
        }
        if !self.running_scroll_anim.finished(now) {
            self.running_scroll = self.running_scroll_anim.value(now);
            if self.running_scroll_anim.finished(now) {
                self.running_scroll = self.running_scroll_target;
                self.running_scroll_anim = Anim::settled(self.running_scroll_target);
            }
        }
        self.render(overlay)
    }

    fn on_event(&mut self, overlay: &mut Overlay, event: Event) -> AnyResult<()> {
        match event {
            Event::Paint => {
                self.render(overlay)?;
                self.start(overlay)?;
            }
            Event::Click { x, y } => self.click_island(overlay, x, y)?,
            Event::Key { vk, ctrl, shift } => self.key_island(overlay, vk, ctrl, shift)?,
            Event::Char(ch) => self.char_island(overlay, ch)?,
            Event::Wheel { delta } => self.wheel_island(overlay, delta)?,
            Event::MouseMove { x, y } => self.mouse_move_island(overlay, x, y)?,
            Event::MouseLeave => self.mouse_leave_island(overlay)?,
            Event::MouseUp { x, y } => self.mouse_up_island(overlay, x, y)?,
            Event::CaptureLost => self.capture_lost_island(overlay)?,
            Event::GlobalLeftDown => self.global_left_down(overlay)?,
            Event::FocusLost => {
                if !self.expanded {
                    overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
                }
            }
            Event::ContextMenu | Event::TrayMenu => self.open_menu(overlay)?,
            Event::TaskbarCreated => self.tray.readd(),
            Event::ForegroundChanged => {
                // Solo reevalua la presencia (ocultar o muesca); la isla abierta no se colapsa
                // por cambiar el primer plano: se cierra con X, Escape o clic fuera.
                overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
                // Tras asentarse el cambio (Win+D, Alt+Tab, otra app) se reafirma el topmost.
                self.arm_raise(overlay, true);
            }
            Event::TopmostShown => self.arm_raise(overlay, false),
            Event::Timer(TIMER_RAISE) => {
                overlay.clear_timer(TIMER_RAISE);
                self.raise_armed = false;
                let force = std::mem::take(&mut self.raise_force);
                self.reassert_island(overlay, force);
            }
            Event::Timer(TIMER_FOREGROUND) => {
                overlay.clear_timer(TIMER_FOREGROUND);
                let scale = overlay.scale();
                // Solo la isla abierta bloquea el cambio de modo; si esta cerrada se
                // reevalua aunque el sistema haya cedido el foco al overlay al cerrar
                // otra ventana.
                let blocked = self.expanded;
                let reading = self.screen_presence(scale);
                match self.gate.on_reading(reading, blocked) {
                    GateAction::Idle => {}
                    GateAction::Wait | GateAction::Rearm => {
                        overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
                    }
                    GateAction::Apply(next) => self.apply_presence(overlay, next)?,
                }
            }
            Event::Timer(TIMER_CLOCK) => {
                overlay.clear_timer(TIMER_CLOCK);
                self.clock = current_clock(self.clock_format());
                self.render(overlay)?;
                overlay.set_timer(TIMER_CLOCK, ms_to_next_minute());
            }
            Event::Timer(TIMER_ANIM) => {
                self.motion_armed = false;
                overlay.clear_timer(TIMER_ANIM);
                self.step_motion(overlay)?;
            }
            Event::Timer(TIMER_SETTINGS) => {
                self.settings_timer_armed = false;
                overlay.clear_timer(TIMER_SETTINGS);
                if self.settings.is_some() {
                    self.paint_settings(overlay)?;
                }
            }
            Event::Timer(TIMER_CONFIG) => {
                overlay.clear_timer(TIMER_CONFIG);
                self.check_config(overlay)?;
                self.clear_stray_focus(overlay)?;
                self.sync_settings_apps(overlay)?;
                self.watch_order(overlay);
                overlay.set_timer(TIMER_CONFIG, CONFIG_POLL_MS);
            }
            Event::Timer(TIMER_PULSE) => {
                overlay.clear_timer(TIMER_PULSE);
                if let Some(toast) = &self.toast
                    && toast.until <= Instant::now()
                {
                    self.toast = None;
                }
                self.render(overlay)?;
                if self.pulse_on {
                    overlay.set_timer(TIMER_PULSE, PULSE_MS);
                }
            }
            Event::Timer(TIMER_SMOKE) => {
                overlay.clear_timer(TIMER_SMOKE);
                overlay.close();
            }
            Event::Timer(TIMER_BLINK) => {
                if !self.blink_armed {
                    self.blink_on = true;
                    self.set_active_blink(true);
                    overlay.clear_timer(TIMER_BLINK);
                } else {
                    self.blink_on = !self.blink_on;
                    self.set_active_blink(self.blink_on);
                    self.render(overlay)?;
                    if self
                        .settings
                        .as_ref()
                        .is_some_and(|win| win.view.name_focused())
                    {
                        self.paint_settings(overlay)?;
                    }
                }
            }
            Event::Timer(TIMER_REMIND) => {
                overlay.clear_timer(TIMER_REMIND);
                self.check_reminders(overlay)?;
                overlay.set_timer(TIMER_REMIND, REMIND_POLL_MS);
            }
            Event::Timer(TIMER_OUTSIDE) => {
                overlay.clear_timer(TIMER_OUTSIDE);
                self.outside_armed = false;
                self.poll_outside_click(overlay)?;
            }
            Event::Timer(TIMER_PROGRESS) => self.tick_progress(overlay)?,
            Event::Timer(TIMER_EXTRAS) => {
                overlay.clear_timer(TIMER_EXTRAS);
                self.extras_timer = None;
                if let Some(Module::Extras(panel)) = self.module_mut(TabId::Extras) {
                    panel.tick();
                }
                let alerted = self.sync_extras(overlay);
                if (alerted && self.presence != Presence::Hidden)
                    || (self.expanded && self.active == TabId::Extras)
                {
                    self.render(overlay)?;
                }
            }
            Event::Timer(TIMER_PREVIEW) => {
                overlay.clear_timer(TIMER_PREVIEW);
                self.preview_timer = None;
                let mut failed = false;
                let mut alive = false;
                if let Some(win) = self.preview.as_mut() {
                    if win.wants_ticks() {
                        let changed = win.tick();
                        if changed && let Err(error) = win.paint(&self.device, &self.theme) {
                            logging::warn(&error);
                            failed = true;
                        }
                    }
                    alive = win.alive();
                }
                if failed || !alive {
                    self.preview = None;
                }
                self.arm_preview_timer(overlay);
            }
            Event::Timer(TIMER_HOME) => {
                overlay.clear_timer(TIMER_HOME);
                self.home_timer = None;
                if self.expanded && self.active == TabId::Home && self.presence != Presence::Hidden
                {
                    let blocks = home_blocks(self.config.current());
                    // Solo se muestrean los sensores o se releen eventos si su bloque está activo.
                    let sampled = blocks.summary && self.sample_home();
                    let events_due = blocks.events
                        && self
                            .home_events_at
                            .is_none_or(|at| at.elapsed().as_millis() as u64 >= HOME_EVENTS_TTL_MS);
                    let events_changed = events_due && self.refresh_home_events();
                    if sampled || events_changed {
                        self.render(overlay)?;
                    } else {
                        self.arm_home_timer(overlay);
                    }
                }
            }
            Event::DragEnter => self.drag_enter(overlay)?,
            Event::DragOver { .. } => {}
            Event::DragLeave => self.drag_leave(overlay)?,
            Event::DropFiles(paths) => self.drop_files(overlay, paths)?,
            Event::Timer(TIMER_MODULE) => {
                let ticked = self.tick_active_module();
                self.sync_extras(overlay);
                self.pump_tool_requests(overlay)?;
                let fps_changed = self.sync_fps_capture(overlay.waker());
                if ticked || fps_changed {
                    self.render(overlay)?;
                } else {
                    self.arm_module_timer(overlay);
                }
            }
            Event::Timer(TIMER_HUD) => {
                overlay.clear_timer(TIMER_HUD);
                self.sync_hud(true)?;
                if self.performance_overlay_enabled() {
                    overlay.set_timer(TIMER_HUD, HUD_REFRESH_MS);
                    if self.expanded && self.active == TabId::Performance {
                        self.render(overlay)?;
                    }
                }
            }
            Event::Timer(_) => {}
            Event::DpiChanged => {
                overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
                self.render(overlay)?;
            }
            Event::Tasks => self.handle_tasks(overlay)?,
            Event::Panel => self.handle_panel_events(overlay)?,
            Event::ThemeChanged => self.retheme(overlay)?,
            Event::GlobalHotkey { id } => self.global_hotkey(overlay, id)?,
        }
        Ok(())
    }

    /// Arma los temporizadores de larga vida una sola vez, tras el primer dibujo.
    fn start(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if self.started {
            return Ok(());
        }
        self.started = true;
        overlay.set_timer(TIMER_CLOCK, ms_to_next_minute());
        overlay.set_timer(TIMER_CONFIG, CONFIG_POLL_MS);
        overlay.set_timer(TIMER_REMIND, REMIND_POLL_MS);
        if self.smoke {
            overlay.set_timer(TIMER_SMOKE, SMOKE_MS);
        }
        // Primer aviso inmediato para no perder recordatorios cercanos al arranque.
        self.check_reminders(overlay)
    }

    /// Modulo de la pestana activa, si ya se creo.
    fn active_module(&self) -> Option<&Module> {
        tab_index(self.active)
            .and_then(|index| self.tabs.get(index))
            .and_then(|slot| slot.as_ref())
    }

    fn module_mut(&mut self, tab: TabId) -> Option<&mut Module> {
        tab_index(tab)
            .and_then(|index| self.tabs.get_mut(index))
            .and_then(|slot| slot.as_mut())
    }

    /// Crea el modulo de la pestana la primera vez que se necesita.
    fn ensure_module(&mut self, overlay: &Overlay, tab: TabId) -> bool {
        let Some(index) = tab_index(tab) else {
            return false;
        };
        if self.tabs[index].is_some() {
            return true;
        }
        let module = match tab {
            TabId::Home | TabId::Running => return false,
            TabId::Tools => {
                let favorites = self.config.current().tools.favorites.clone();
                let mut panel = ToolsPanel::new(
                    &self.tools_registry,
                    favorites,
                    self.paths.module_file("tools_recent"),
                    Some(overlay.hwnd()),
                );
                panel.set_cancel_supported(true);
                Module::Tools(panel)
            }
            TabId::Notes => Module::Notes(NotesPanel::new(NoteStore::open(
                self.paths.module_file("notes"),
            ))),
            TabId::Calendar => {
                let mut panel =
                    CalendarPanel::new(CalendarStore::open(self.paths.module_file("calendar")));
                panel.set_clock_format(self.config.current().general.clock_format);
                Module::Calendar(panel)
            }
            TabId::Search => {
                let mut panel = SearchPanel::new(build_search_service(&self.tools_registry));
                let waker = overlay.waker();
                panel.set_waker(move || waker.wake_tasks());
                Module::Search(panel)
            }
            TabId::Music => {
                let waker = overlay.waker();
                match SystemMedia::start(Box::new(move || waker.wake_tasks())) {
                    Ok(media) => Module::Music(MusicPanel::new(media)),
                    Err(error) => {
                        logging::warn(&format!("no se pudo iniciar la musica: {error}"));
                        self.toast = Some(Toast {
                            text: i18n::t("music.start_error"),
                            until: Instant::now() + Duration::from_millis(TOAST_MS),
                        });
                        return false;
                    }
                }
            }
            TabId::ScreenTime => {
                Module::ScreenTime(ScreenTimePanel::new(Arc::clone(&self.screentime)))
            }
            TabId::Performance => {
                let path = self.paths.module_file("performance");
                let sensors = match WindowsSensors::new() {
                    Ok(sensors) => sensors,
                    Err(error) => {
                        logging::warn(&format!(
                            "no se pudieron abrir los sensores de rendimiento: {error}"
                        ));
                        return false;
                    }
                };
                let settings = session_performance_settings(PerformanceSettings::load(&path));
                let monitor = Monitor::new(Box::new(sensors), settings);
                let mut panel = PerformancePanel::new(monitor, Some(path));
                // Al arrancar no se captura FPS; si ya hubiera una captura viva, se refleja.
                panel.set_fps_ui_state(initial_fps_state(
                    dux_sensors::fps_capture_running(),
                    dux_sensors::fps_backend(),
                ));
                Module::Performance(panel)
            }
            TabId::Downloads => {
                let store_path = self.paths.module_file("downloads");
                let download_dir = downloads_dir(&self.paths, self.config.current());
                if let Err(error) = fs::create_dir_all(&download_dir) {
                    logging::warn(&format!(
                        "no se pudo crear la carpeta de descargas {}: {error}",
                        download_dir.display()
                    ));
                }
                let (engine, receiver) = Engine::new(store_path, download_dir, 2);
                Module::Downloads(DownloadsPanel::new(engine, receiver))
            }
            TabId::Ports => Module::Ports(PortsPanel::new()),
            TabId::Extras => {
                let mut panel = ExtrasPanel::new(
                    self.paths.module_file("weather"),
                    self.config.current().extras.clone(),
                );
                let waker = overlay.waker();
                panel.set_waker(move || waker.wake_tasks());
                Module::Extras(panel)
            }
        };
        self.tabs[index] = Some(module);
        if tab == TabId::Performance {
            // Con la superposición activa y FPS entre sus métricas, la captura arranca sola.
            self.sync_fps_capture(overlay.waker());
        }
        true
    }

    /// Indica si el modulo visible en la pestana activa tiene un campo de texto enfocado.
    fn active_is_typing(&self) -> bool {
        if self.active == TabId::Performance && self.perf_section == PerfSection::Processes {
            return self
                .taskmanager
                .as_ref()
                .is_some_and(|panel| panel.is_typing());
        }
        self.active_module()
            .is_some_and(|module| module.is_typing())
    }

    fn ensure_processes(&mut self) {
        if self.taskmanager.is_none() {
            self.taskmanager = Some(TaskManagerPanel::new());
        }
    }

    fn ensure_storage(&mut self) {
        if self.storage.is_none() {
            self.storage = Some(StoragePanel::new());
        }
    }

    /// Crea el monitor ligero de Inicio la primera vez que se necesita (perezoso). Si los
    /// sensores fallan se anota y no se reintenta: Inicio muestra "—" sin romper nada.
    /// Pide una muestra del resumen de Inicio al hilo de sensores sin bloquear la UI.
    /// Lo recibido llega por `Event::Tasks` y se aplica en `collect_home_sample`.
    fn sample_home(&mut self) -> bool {
        let changed = self.collect_home_sample();
        if let Some(worker) = &self.home_worker {
            let _ = worker.requests.send(());
        }
        changed
    }

    /// Toma el resumen pendiente del hilo de Inicio si cambió respecto al mostrado.
    fn collect_home_sample(&mut self) -> bool {
        let Some(worker) = &self.home_worker else {
            return false;
        };
        let next = worker
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        match next {
            Some(next) if self.home_summary.as_ref() != Some(&next) => {
                self.home_summary = Some(next);
                true
            }
            _ => false,
        }
    }

    /// Relee el calendario para los próximos eventos de Inicio; devuelve si cambiaron.
    fn refresh_home_events(&mut self) -> bool {
        self.home_events_at = Some(Instant::now());
        let path = self.paths.module_file("calendar");
        let store = CalendarStore::open(&path);
        let events: Vec<CalendarEvent> = store.list().into_iter().cloned().collect();
        let next = upcoming_events(&events, unix_now_ms());
        if next != self.home_events {
            self.home_events = next;
            true
        } else {
            false
        }
    }

    /// Clima compacto de Inicio: solo lectura de los datos que ya tiene Varios.
    fn home_weather(&self) -> Option<WeatherItem> {
        let slot = tab_index(TabId::Extras)
            .and_then(|index| self.tabs.get(index))
            .and_then(|slot| slot.as_ref())?;
        match slot {
            Module::Extras(panel) => weather_item_from(panel),
            _ => None,
        }
    }

    /// Arma o limpia `TIMER_HOME`: solo con la isla abierta en Inicio y visible, y solo
    /// si hay algún bloque que refrescar (resumen o próximos eventos activos).
    fn arm_home_timer(&mut self, overlay: &Overlay) {
        let visible =
            self.expanded && self.active == TabId::Home && self.presence != Presence::Hidden;
        let wanted = home_timer_ms(visible, home_blocks(self.config.current()));
        if wanted == self.home_timer {
            return;
        }
        self.home_timer = wanted;
        match wanted {
            Some(ms) => overlay.set_timer(TIMER_HOME, ms),
            None => overlay.clear_timer(TIMER_HOME),
        }
    }

    /// Aplica una tecla de navegación a la lista de Tareas; devuelve si cambió el scroll.
    fn scroll_running_with_key(&mut self, vk: u32) -> bool {
        let active = self.tasks.active().len();
        let layout =
            pill::running_layout(content_size_for(TabId::Running), active, self.recent.len());
        match running_scroll_after(self.running_scroll_target, vk, &layout) {
            Some(next) => {
                // Teclado y scroll directo: sin animación, ambos valores quedan iguales.
                self.running_scroll = next;
                self.running_scroll_target = next;
                self.running_scroll_anim = Anim::settled(next);
                true
            }
            None => false,
        }
    }

    /// La rueda mueve el objetivo del scroll suave de Tareas (una muesca de 120 = un
    /// paso); el tick común de UI acerca el desplazamiento dibujado con ease-out.
    fn scroll_running_with_wheel(&mut self, delta: i32) -> bool {
        let active = self.tasks.active().len();
        let layout =
            pill::running_layout(content_size_for(TabId::Running), active, self.recent.len());
        let step = delta as f32 / 120.0 * pill::RUNNING_SCROLL_STEP;
        if !step.is_finite() || step == 0.0 {
            return false;
        }
        let before = if self.running_scroll_target.is_finite() {
            self.running_scroll_target
        } else {
            0.0
        };
        let next = (before - step).clamp(0.0, layout.max_scroll);
        if (next - before).abs() <= f32::EPSILON {
            return false;
        }
        self.running_scroll_target = next;
        let from = if self.running_scroll.is_finite() {
            self.running_scroll.clamp(0.0, layout.max_scroll)
        } else {
            0.0
        };
        self.running_scroll_anim = Anim::new(Instant::now(), from, next, SCROLL_ANIM_MS);
        true
    }

    /// Ajusta el foco de teclado del overlay: se toma si hay un campo escribiendo o si la
    /// navegacion por flechas esta activada (para que las flechas lleguen a la isla abierta).
    fn sync_island_focus(&self, overlay: &Overlay) {
        let focus = island_needs_keyboard_focus(
            self.expanded,
            self.active_is_typing(),
            self.config.current().hotkeys.arrow_tabs,
        );
        if focus {
            if !overlay.owns_focus() {
                overlay.take_focus();
            }
        } else if overlay.owns_focus() {
            overlay.give_back();
        }
    }

    /// Propaga el estado del caret al control visible de la pestana activa y al campo
    /// de nombre de Ajustes → Inicio.
    fn set_active_blink(&mut self, on: bool) {
        if let Some(win) = &mut self.settings {
            win.view.set_blink(on);
        }
        if self.active == TabId::Performance && self.perf_section == PerfSection::Processes {
            return;
        }
        if let Some(module) = self.module_mut(self.active) {
            module.set_blink(on);
        }
    }

    /// Arranca o detiene el parpadeo del caret segun haya un campo escribiendo (en la
    /// isla o en el campo de nombre de Ajustes).
    fn sync_blink(&mut self, overlay: &Overlay) {
        let typing = (self.expanded && self.active_is_typing())
            || self
                .settings
                .as_ref()
                .is_some_and(|win| win.view.name_focused());
        if typing {
            if !self.blink_armed {
                self.blink_armed = true;
                self.blink_on = true;
                self.set_active_blink(true);
                overlay.set_timer(TIMER_BLINK, BLINK_MS);
            }
        } else if self.blink_armed {
            self.blink_armed = false;
            overlay.clear_timer(TIMER_BLINK);
            if !self.blink_on {
                self.blink_on = true;
                self.set_active_blink(true);
            }
        }
    }

    /// Reinicia la animacion de entrada del titulo del apartado activo. El tick comun
    /// de UI se arma en el siguiente render mientras la animacion siga viva.
    fn animate_title(&mut self) {
        self.title_anim = 0.0;
        self.title_anim_start = Some(Instant::now());
    }

    /// Abre la isla en la pestana activa: desde la pill compacta o, si el ajuste lo
    /// permite, desde la muesca. Mientras esta abierta la presencia no cambia.
    fn expand(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let expand_from_notch = self.config.current().island.expand_from_notch;
        if !can_expand(self.presence, self.expanded, expand_from_notch) {
            return Ok(());
        }
        self.open_island(overlay, expand_margin())
    }

    /// Abre la isla en la pestana activa con el morph de apertura hasta `margin`, sin
    /// consultar el ajuste de la muesca: lo usan el clic (ya filtrado) y el arrastre.
    fn open_island(&mut self, overlay: &mut Overlay, margin: f32) -> AnyResult<()> {
        if self.expanded || self.presence == Presence::Hidden {
            return Ok(());
        }
        self.expanded = true;
        self.hover_tab = None;
        self.hover_settings = false;
        self.left_was_down = input::left_button_down();
        self.outside_foreground = Some(foreground::foreground_window());
        if self.active == TabId::Search
            && let Some(Module::Search(panel)) = self.module_mut(TabId::Search)
        {
            panel.refresh_indexes();
        }
        if self.active == TabId::Home {
            self.home_due = true;
        }
        self.start_content_anim(Instant::now());
        self.animate_to(overlay, Shape::for_tab(self.active), margin, true)?;
        // La isla abierta se pone delante de otras topmost (barra de tareas, widgets).
        self.reassert_island(overlay, true);
        self.sync_island_focus(overlay);
        Ok(())
    }

    fn collapse(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.expanded = false;
        self.hover_tab = None;
        self.hover_settings = false;
        self.title_anim = 1.0;
        self.title_anim_start = None;
        if overlay.owns_focus() {
            overlay.give_back();
        }
        // Al colapsar se reevalua la presencia con el historial limpio.
        self.drop.reset();
        overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
        let shape = rest_shape(self.presence);
        let margin = target_margin(self.presence);
        self.animate_to(overlay, shape, margin, true)
    }

    /// Aplica la preferencia del atajo global: registra la combinación efectiva (la
    /// configurada o Ctrl+Alt+Espacio) cuando está activo y la da de baja al desactivarse
    /// o al cambiar de combinación. Si Windows la rechaza (ocupada) avisa con un toast y un
    /// aviso en el log; no se reintenta en cada repintado, solo al cambiar la configuración.
    fn apply_hotkeys(&mut self, overlay: &Overlay) {
        let wanted = hotkey_shortcut_for(&self.config.current().hotkeys);
        if wanted == self.hotkey {
            return;
        }
        if self.hotkey.is_some() {
            overlay.unregister_hotkey(HOTKEY_OPEN_ID);
            self.hotkey = None;
        }
        let Some(shortcut) = wanted else {
            return;
        };
        let (modifiers, vk) = hotkey_registration(shortcut);
        let label = format_shortcut(shortcut);
        if overlay.register_hotkey(HOTKEY_OPEN_ID, modifiers, vk) {
            self.hotkey = Some(shortcut);
            logging::info(&format!("atajo global {label} activado"));
        } else {
            logging::warn(&format!(
                "no se pudo activar el atajo global {label}; puede estar en uso por otra aplicacion"
            ));
            self.toast = Some(Toast {
                text: text_or(
                    "hotkeys.register_failed",
                    "No se pudo activar el atajo global; puede estar en uso por otra app.",
                ),
                until: Instant::now() + Duration::from_millis(TOAST_MS),
            });
        }
    }

    /// Atajo global: alterna la isla como un clic en la pill (colapsa si esta abierta; si
    /// esta cerrada la abre cuando la presencia lo permite). No activa la ventana por si mismo.
    fn global_hotkey(&mut self, overlay: &mut Overlay, id: i32) -> AnyResult<()> {
        if id != HOTKEY_OPEN_ID {
            return Ok(());
        }
        if self.expanded {
            return self.collapse(overlay);
        }
        let expand_from_notch = self.config.current().island.expand_from_notch;
        if can_expand(self.presence, self.expanded, expand_from_notch) {
            self.hover_tab = None;
            self.hover_settings = false;
            self.expand(overlay)?;
        }
        Ok(())
    }

    /// Fija la forma de la pestaña sin animar el tamaño: evita el temblequeo al cambiar de sección.
    fn snap_to_tab(&mut self, overlay: &mut Overlay, tab: TabId) -> AnyResult<()> {
        self.shape = Shape::for_tab(tab);
        self.margin = TOP_MARGIN_DIP;
        self.morph = None;
        self.stop_motion_timer(overlay);
        self.render(overlay)
    }

    /// Verdadero si la pestaña está activa en Ajustes (Inicio siempre lo está).
    fn tab_visible(&self, tab: TabId) -> bool {
        tab == TabId::Home
            || !self
                .config
                .current()
                .tabs
                .disabled
                .iter()
                .any(|key| key == tab.key())
    }

    fn select_tab(&mut self, overlay: &mut Overlay, tab: TabId) -> AnyResult<()> {
        if tab == self.active || !self.tab_visible(tab) {
            return Ok(());
        }
        self.active = tab;
        self.hover_tab = None;
        self.hover_settings = false;
        if tab == TabId::Search
            && let Some(Module::Search(panel)) = self.module_mut(TabId::Search)
        {
            panel.refresh_indexes();
        }
        if tab == TabId::Home {
            self.home_due = true;
        }
        if self.expanded {
            self.animate_title();
            self.start_content_anim(Instant::now());
            self.snap_to_tab(overlay, tab)?;
            self.reassert_island(overlay, true);
            self.sync_island_focus(overlay);
        } else {
            self.render(overlay)?;
        }
        Ok(())
    }

    /// Convierte coordenadas de la ventana a coordenadas del contenido (descuenta el
    /// desplazamiento del morph; fuera del morph el origen es cero).
    fn content_point(&self, x: f32, y: f32) -> (f32, f32) {
        (x - self.content_origin.0, y - self.content_origin.1)
    }

    fn click_island(&mut self, overlay: &mut Overlay, x: f32, y: f32) -> AnyResult<()> {
        let (x, y) = self.content_point(x, y);
        self.pointer = Some((x, y));
        let hit = self.hits.hit_region(x, y);
        if !self.expanded {
            // La pill compacta expande por su region TOGGLE; la muesca no registra
            // regiones, asi que todo su rectangulo (84x10) vale si el ajuste lo permite.
            let expand_from_notch = self.config.current().island.expand_from_notch;
            if can_expand(self.presence, self.expanded, expand_from_notch)
                && (self.presence == Presence::Notch
                    || hit.is_some_and(|region| region.id == pill::TOGGLE))
            {
                self.expand(overlay)?;
            }
            return Ok(());
        }
        let Some(region) = hit else {
            return self.route_module_click(overlay, x, y);
        };
        if let Some(section) = perf_section_for(region.id) {
            self.set_perf_section(overlay, section)?;
            return Ok(());
        }
        match region.id {
            pill::TAB => {
                if let Some(tab) = TABS.get(region.extra as usize).copied() {
                    self.select_tab(overlay, tab)?;
                }
            }
            pill::SETTINGS | pill::HOME_GO_SETTINGS => self.open_settings(overlay)?,
            pill::VIEW_TASKS => self.select_tab(overlay, TabId::Running)?,
            pill::HOME_GO_SEARCH => self.select_tab(overlay, TabId::Search)?,
            pill::HOME_GO_TOOLS => self.select_tab(overlay, TabId::Tools)?,
            pill::RECENT_CLEAR => {
                self.recent.clear();
                self.render(overlay)?;
            }
            pill::TASK_CANCEL => {
                self.tasks.cancel(TaskId(region.extra));
                self.render(overlay)?;
            }
            pill::CANCEL_ALL => {
                self.tasks.cancel_all();
                self.render(overlay)?;
            }
            _ => self.route_module_click(overlay, x, y)?,
        }
        Ok(())
    }

    /// Cambia la subvista de Rendimiento y refresca el foco y los temporizadores.
    fn set_perf_section(&mut self, overlay: &mut Overlay, section: PerfSection) -> AnyResult<()> {
        if self.active != TabId::Performance || self.perf_section == section {
            return Ok(());
        }
        self.perf_section = section;
        match section {
            PerfSection::Processes => self.ensure_processes(),
            PerfSection::Storage => {
                self.ensure_storage();
                if let Some(panel) = self.storage.as_mut() {
                    panel.refresh();
                }
            }
            PerfSection::Overview => {}
        }
        self.render(overlay)?;
        self.sync_island_focus(overlay);
        Ok(())
    }

    /// Enruta un clic al panel activo usando coordenadas locales del area de contenido.
    fn route_module_click(&mut self, overlay: &mut Overlay, x: f32, y: f32) -> AnyResult<()> {
        if matches!(self.active, TabId::Home | TabId::Running) {
            return Ok(());
        }
        let (rel_x, rel_y) = (x - pill::CONTENT_X, y - pill::CONTENT_Y);
        let action = if self.active == TabId::Performance {
            let sub_y = rel_y - PERF_CONTENT_Y;
            match self.perf_section {
                PerfSection::Overview => self
                    .module_mut(TabId::Performance)
                    .and_then(|module| module.click(rel_x, sub_y)),
                PerfSection::Processes => self
                    .taskmanager
                    .as_mut()
                    .and_then(|panel| panel.click(rel_x, sub_y))
                    .map(taskmanager_action),
                PerfSection::Storage => {
                    if let Some(panel) = self.storage.as_mut() {
                        let _ = panel.click(rel_x, sub_y);
                    }
                    None
                }
            }
        } else {
            self.module_mut(self.active)
                .and_then(|module| module.click(rel_x, rel_y))
        };
        self.sync_island_focus(overlay);
        self.handle_action(overlay, action)?;
        self.after_module_interaction(overlay)?;
        self.render(overlay)?;
        Ok(())
    }

    fn key_island(
        &mut self,
        overlay: &mut Overlay,
        vk: u32,
        ctrl: bool,
        shift: bool,
    ) -> AnyResult<()> {
        if !overlay.owns_focus() {
            return Ok(());
        }
        if !self.expanded {
            if vk == VK_ESCAPE {
                overlay.give_back();
            }
            return Ok(());
        }
        let has_module = !matches!(self.active, TabId::Home | TabId::Running);
        let processes =
            self.active == TabId::Performance && self.perf_section == PerfSection::Processes;
        let storage =
            self.active == TabId::Performance && self.perf_section == PerfSection::Storage;
        if has_module && ctrl && vk == VK_C {
            let text = if storage {
                None
            } else if processes {
                self.taskmanager.as_ref().and_then(|panel| panel.copy())
            } else {
                self.active_module().and_then(|module| module.copy())
            };
            if let Some(text) = text {
                clipboard::set_text(&text);
            }
            return Ok(());
        }
        if has_module && ctrl && vk == VK_V {
            if let Some(text) = clipboard::get_text() {
                let changed = if storage {
                    false
                } else if processes {
                    self.taskmanager
                        .as_mut()
                        .is_some_and(|panel| panel.paste(&text))
                } else {
                    self.module_mut(self.active)
                        .is_some_and(|module| module.paste(&text))
                };
                if changed {
                    if self.active == TabId::Tools {
                        self.pump_tool_requests(overlay)?;
                    }
                    self.launch_pending_probe(overlay.waker());
                    self.arm_module_timer(overlay);
                    self.render(overlay)?;
                }
            }
            return Ok(());
        }
        let consumed = if !has_module {
            false
        } else if storage {
            self.storage
                .as_mut()
                .is_some_and(|panel| panel.key(vk, ctrl, shift))
        } else if processes {
            self.taskmanager
                .as_mut()
                .is_some_and(|panel| panel.key(vk, ctrl, shift))
        } else {
            self.module_mut(self.active)
                .is_some_and(|module| module.key(vk, ctrl, shift))
        };
        // Flechas izquierda/derecha: cambian de apartado visible (opcional, desactivado por
        // defecto) si no se escribe, no hay modificadores y el modulo no consumio la tecla.
        if !ctrl
            && !shift
            && let Some(delta) = arrow_delta(vk)
        {
            let config = self.config.current();
            let visible = visible_tabs(&config.tabs.disabled);
            let typing = self.active_is_typing();
            if let Some(next) = arrow_target(
                &visible,
                self.active,
                delta,
                config.hotkeys.arrow_tabs,
                typing,
                consumed,
            ) {
                self.select_tab(overlay, next)?;
                return Ok(());
            }
        }
        // En Inicio y Tareas no hay modulo: en Tareas las flechas verticales, RePág/AvPág
        // e Inicio/Fin desplazan su lista; en Inicio el resto de teclas no hace nada.
        if !has_module {
            if self.active == TabId::Running && self.scroll_running_with_key(vk) {
                self.render(overlay)?;
            }
            return Ok(());
        }
        if vk == VK_ESCAPE && !consumed {
            self.collapse(overlay)?;
            return Ok(());
        }
        self.sync_island_focus(overlay);
        let action = self
            .module_mut(self.active)
            .and_then(|module| module.take_action());
        self.handle_action(overlay, action)?;
        self.after_module_interaction(overlay)?;
        if self.expanded {
            self.sync_island_focus(overlay);
            self.render(overlay)?;
        }
        Ok(())
    }

    fn char_island(&mut self, overlay: &mut Overlay, ch: char) -> AnyResult<()> {
        if !overlay.owns_focus() || !self.expanded {
            return Ok(());
        }
        if matches!(self.active, TabId::Home | TabId::Running) {
            return Ok(());
        }
        if self.active == TabId::Performance && self.perf_section == PerfSection::Processes {
            if let Some(panel) = self.taskmanager.as_mut() {
                panel.char_input(ch);
            }
            self.render(overlay)?;
            return Ok(());
        }
        if self.active == TabId::Performance && self.perf_section == PerfSection::Storage {
            return Ok(());
        }
        if let Some(module) = self.module_mut(self.active) {
            module.char_input(ch);
        }
        let action = self
            .module_mut(self.active)
            .and_then(|module| module.take_action());
        self.handle_action(overlay, action)?;
        if self.active == TabId::Tools {
            self.pump_tool_requests(overlay)?;
        }
        self.render(overlay)?;
        Ok(())
    }

    fn wheel_island(&mut self, overlay: &mut Overlay, delta: i32) -> AnyResult<()> {
        if !self.expanded {
            return Ok(());
        }
        let over_header = self.pointer.is_some_and(|(_, y)| y < pill::CONTENT_Y);
        if over_header {
            let step: isize = match delta.cmp(&0) {
                std::cmp::Ordering::Greater => -1,
                std::cmp::Ordering::Less => 1,
                std::cmp::Ordering::Equal => return Ok(()),
            };
            let visible = visible_tabs(&self.config.current().tabs.disabled);
            let count = visible.len() as isize;
            if count == 0 {
                return Ok(());
            }
            let current = visible
                .iter()
                .position(|tab| *tab == self.active)
                .unwrap_or(0) as isize;
            let next = visible[((current + step).rem_euclid(count)) as usize];
            self.select_tab(overlay, next)?;
            return Ok(());
        }
        if self.active == TabId::Running {
            if self.scroll_running_with_wheel(delta) {
                self.render(overlay)?;
            }
            return Ok(());
        }
        let changed = if self.active == TabId::Performance {
            match self.perf_section {
                PerfSection::Overview => self
                    .module_mut(TabId::Performance)
                    .is_some_and(|module| module.wheel(delta)),
                PerfSection::Processes => self
                    .taskmanager
                    .as_mut()
                    .is_some_and(|panel| panel.wheel(delta)),
                PerfSection::Storage => self
                    .storage
                    .as_mut()
                    .is_some_and(|panel| panel.wheel(delta)),
            }
        } else {
            self.module_mut(self.active)
                .is_some_and(|module| module.wheel(delta))
        };
        if changed {
            self.render(overlay)?;
        }
        Ok(())
    }

    fn mouse_move_island(&mut self, overlay: &mut Overlay, x: f32, y: f32) -> AnyResult<()> {
        let (x, y) = self.content_point(x, y);
        self.pointer = Some((x, y));
        if !self.expanded {
            return Ok(());
        }
        let hit = self.hits.hit_region(x, y);
        let new_hover = hit.and_then(|region| {
            (region.id == pill::TAB)
                .then(|| TABS.get(region.extra as usize).copied())
                .flatten()
        });
        let new_settings = hit.is_some_and(|region| region.id == pill::SETTINGS);
        if new_hover != self.hover_tab || new_settings != self.hover_settings {
            let title_changed = new_hover != self.hover_tab;
            self.hover_tab = new_hover;
            self.hover_settings = new_settings;
            if title_changed {
                // El título descubrible de la pestaña entra con la misma animación suave.
                self.animate_title();
            }
            self.render(overlay)?;
        }
        if !matches!(self.active, TabId::Home | TabId::Running) {
            let (rel_x, rel_y) = (x - pill::CONTENT_X, y - pill::CONTENT_Y);
            if self.active == TabId::Performance {
                match self.perf_section {
                    PerfSection::Processes => {
                        if let Some(panel) = self.taskmanager.as_mut() {
                            panel.mouse_move(rel_x, rel_y - PERF_CONTENT_Y);
                        }
                    }
                    PerfSection::Storage => {
                        let changed = self
                            .storage
                            .as_mut()
                            .is_some_and(|panel| panel.mouse_move(rel_x, rel_y - PERF_CONTENT_Y));
                        if changed {
                            self.render(overlay)?;
                        }
                    }
                    PerfSection::Overview => {
                        let changed = self
                            .module_mut(TabId::Performance)
                            .is_some_and(|module| module.mouse_move(rel_x, rel_y - PERF_CONTENT_Y));
                        if changed {
                            self.render(overlay)?;
                        }
                    }
                }
            } else {
                let changed = self
                    .module_mut(self.active)
                    .is_some_and(|module| module.mouse_move(rel_x, rel_y));
                if changed {
                    self.render(overlay)?;
                }
            }
        }
        Ok(())
    }

    /// Suelta del botón izquierdo: los paneles con arrastre (orden del HUD, barra de
    /// Musica) la consumen.
    fn mouse_up_island(&mut self, overlay: &mut Overlay, x: f32, y: f32) -> AnyResult<()> {
        if !self.expanded {
            return Ok(());
        }
        let (x, y) = self.content_point(x, y);
        let rel_x = x - pill::CONTENT_X;
        let rel_y = y - pill::CONTENT_Y;
        let changed =
            if self.active == TabId::Performance && self.perf_section == PerfSection::Overview {
                self.module_mut(TabId::Performance)
                    .is_some_and(|module| module.mouse_up(rel_x, rel_y - PERF_CONTENT_Y))
            } else if self.active == TabId::Music {
                self.module_mut(TabId::Music)
                    .is_some_and(|module| module.mouse_up(rel_x, rel_y))
            } else {
                false
            };
        self.sync_drag_capture(overlay);
        if changed {
            self.render(overlay)?;
        }
        Ok(())
    }

    /// La ventana perdió la captura del ratón (alt-tab u otra ventana): se cancela el arrastre.
    fn capture_lost_island(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let changed = self
            .module_mut(self.active)
            .is_some_and(|module| module.cancel_drag());
        if changed {
            self.render(overlay)?;
        }
        Ok(())
    }

    /// Mantiene la captura del ratón mientras Rendimiento arrastra una métrica: así llegan
    /// el movimiento y el soltado aunque el puntero salga de la isla.
    fn sync_drag_capture(&mut self, overlay: &Overlay) {
        if self
            .active_module()
            .is_some_and(|module| module.is_dragging())
        {
            overlay.capture_mouse();
        } else {
            overlay.release_mouse();
        }
    }

    fn mouse_leave_island(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.pointer = None;
        let had_tab = self.hover_tab.take().is_some();
        let had_hover = had_tab | std::mem::take(&mut self.hover_settings);
        let mut repaint = had_hover && self.expanded;
        if had_tab && self.expanded {
            self.animate_title();
        }
        if self.expanded {
            let tab = self.active;
            if let Some(module) = self.module_mut(tab) {
                repaint |= match module {
                    Module::ScreenTime(panel) => panel.clear_hover(),
                    Module::Calendar(panel) => panel.clear_hover(),
                    _ => false,
                };
            }
        }
        if repaint {
            self.render(overlay)?;
        }
        Ok(())
    }

    /// Arma o quita el pulso lento (250 ms): avisos visibles para caducarlos y, con la
    /// isla abierta, tareas activas para animar sus barras. Con la isla cerrada la barra
    /// la anima `TIMER_PROGRESS` a 33 ms, así que aquí no hace falta.
    fn sync_pulse(&mut self, overlay: &Overlay, has_tasks: bool) {
        let need = self.toast.is_some() || (self.expanded && has_tasks);
        if need != self.pulse_on {
            self.pulse_on = need;
            if need {
                overlay.set_timer(TIMER_PULSE, PULSE_MS);
            } else {
                overlay.clear_timer(TIMER_PULSE);
            }
        }
    }

    /// Arma o desarma la vigilancia de clics fuera mientras la isla está abierta
    /// (también si se abrió desde la muesca, con una ventana maximizada delante).
    fn sync_outside_timer(&mut self, overlay: &Overlay) {
        let need = self.expanded && self.presence != Presence::Hidden;
        if need == self.outside_armed {
            return;
        }
        self.outside_armed = need;
        if need {
            overlay.set_timer(TIMER_OUTSIDE, OUTSIDE_POLL_MS);
        } else {
            overlay.clear_timer(TIMER_OUTSIDE);
        }
    }

    /// Un clic que empieza fuera de la isla abierta la colapsa; rearma la vigilancia.
    fn poll_outside_click(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        // Si el primer plano pasa a otra aplicación también es tocar fuera: con ventanas
        // elevadas el hook de primer plano no llega por UIPI, pero GetForegroundWindow sí.
        if self.expanded {
            let now_fg = foreground::foreground_window();
            let ours = foreground::foreground_is_ours();
            match self.outside_foreground {
                Some(previous) if should_collapse_on_foreground(now_fg, previous, ours) => {
                    self.outside_foreground = Some(now_fg);
                    self.collapse(overlay)?;
                    return Ok(());
                }
                // Mientras el foco es nuestro se conserva la ultima app ajena: al devolverlo
                // (salir de un campo o cambiar de apartado) el primer plano vuelve a ser esa.
                Some(_) => {}
                None if now_fg != 0 && !ours => self.outside_foreground = Some(now_fg),
                None => {}
            }
        }
        let down = input::left_button_down();
        let mut inside = true;
        if self.expanded
            && !self.left_was_down
            && down
            && let Some((x, y)) = input::cursor_position()
        {
            inside = overlay.point_in_visible(x, y);
        }
        if should_collapse_on_click(self.expanded, self.left_was_down, down, inside) {
            self.collapse(overlay)?;
        }
        self.left_was_down = down;
        if self.expanded && self.presence != Presence::Hidden {
            overlay.set_timer(TIMER_OUTSIDE, OUTSIDE_POLL_MS);
            self.outside_armed = true;
        }
        Ok(())
    }

    /// Arma el suavizado de la barra solo si hay tareas y la isla está cerrada y visible.
    /// Al dejar de hacer falta (isla abierta, oculta o sin tareas) lo desarma.
    /// Pulsación global del botón izquierdo (raw input): si la isla está abierta y el clic
    /// cae fuera de su zona visible, se colapsa. Cubre también clics sobre ventanas
    /// elevadas, donde `GetAsyncKeyState` devuelve 0 por UIPI.
    fn global_left_down(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if self.expanded
            && self.presence != Presence::Hidden
            && let Some((x, y)) = input::cursor_position()
            && !overlay.point_in_visible(x, y)
        {
            self.collapse(overlay)?;
        }
        Ok(())
    }

    fn sync_progress_timer(&mut self, overlay: &Overlay, has_tasks: bool) {
        let need = has_tasks && !self.expanded && self.presence != Presence::Hidden;
        if need == self.progress_armed {
            return;
        }
        self.progress_armed = need;
        if need {
            self.progress_last = Instant::now();
            overlay.set_timer(TIMER_PROGRESS, PROGRESS_TICK_MS);
        } else {
            overlay.clear_timer(TIMER_PROGRESS);
        }
    }

    /// Avance de la barra: persigue la fracción de la primera tarea activa.
    fn update_bar_progress(&mut self, dt_ms: f32) {
        let items = task_items(&self.tasks);
        let front = items.first();
        let front_id = front.map(|task| task.id);
        let target = front.and_then(|task| task.fraction);
        if front_id != self.bar_task {
            // Otra tarea al frente: la barra arranca en su avance actual, sin saltos.
            self.bar_task = front_id;
            self.bar_progress = target
                .filter(|value| value.is_finite())
                .map(|value| value.clamp(0.0, 1.0))
                .unwrap_or(0.0);
        } else if let Some(target) = target {
            self.bar_progress = smooth_progress(self.bar_progress, target, dt_ms);
        }
    }

    /// Tick de 33 ms de la barra suavizada de la isla cerrada.
    fn tick_progress(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if !self.progress_armed {
            overlay.clear_timer(TIMER_PROGRESS);
            return Ok(());
        }
        let dt = self.progress_last.elapsed().as_millis() as f32;
        self.progress_last = Instant::now();
        self.update_bar_progress(dt);
        self.render(overlay)
    }

    /// Forma del contenido que se dibuja en este fotograma, cuantizada a píxeles: durante
    /// un morph de apertura o cierre es la tarjeta expandida (destino al abrir, origen al
    /// cerrar); el resto del tiempo, la forma actual de la isla.
    fn content_shape(&self, scale: f32) -> Shape {
        let morph = self.morph.as_ref();
        let content_expanded = self.expanded || morph.is_some_and(|m| m.content_expanded);
        let shape = if content_expanded {
            if self.expanded {
                morph.map(|m| m.to).unwrap_or(self.shape)
            } else {
                Shape::for_tab(self.active)
            }
        } else if let Some(m) = morph {
            m.to
        } else {
            self.shape
        };
        quantize_shape(shape, scale)
    }

    fn render(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let items = task_items(&self.tasks);
        let has_tasks = !items.is_empty();
        self.sync_pulse(overlay, has_tasks);
        self.sync_outside_timer(overlay);
        self.sync_progress_timer(overlay, has_tasks);
        // En pantalla completa exclusiva no se dibuja ni se muestra la ventana.
        if self.presence == Presence::Hidden {
            self.morph = None;
            self.content_anim = Anim::settled(1.0);
            self.running_scroll_anim = Anim::settled(self.running_scroll_target);
            self.stop_motion_timer(overlay);
            self.drop.reset();
            self.hits = HitMap::default();
            self.arm_module_timer(overlay);
            self.arm_home_timer(overlay);
            // La superposicion de Rendimiento es una ventana aparte: sigue visible aunque la isla se oculte.
            self.sync_hud(false)?;
            self.arm_hud_timer(overlay);
            overlay.set_visible(false);
            return Ok(());
        }
        if self.expanded && !matches!(self.active, TabId::Home | TabId::Running) {
            let active = self.active;
            self.ensure_module(overlay, active);
        }
        if self.expanded
            && self.active == TabId::Performance
            && self.perf_section == PerfSection::Processes
        {
            self.ensure_processes();
        }
        if self.expanded
            && self.active == TabId::Performance
            && self.perf_section == PerfSection::Storage
        {
            self.ensure_storage();
        }
        // La isla se dibuja en un viewport fijo y lo que cambia por fotograma es solo su
        // región visible (recorte y zona clicable): durante un morph la tarjeta expandida es
        // el contenido fijo (destino al abrir, origen al cerrar) y la región crece o se
        // recoge simétrica desde arriba; el contenido no se recoloca ni salta de sitio.
        let motion_now = Instant::now();
        self.retarget_hovers(motion_now);
        let scale = overlay.scale();
        let window_shape = quantize_shape(self.shape, scale);
        let content_shape = self.content_shape(scale);
        overlay
            .set_layout(
                (window_shape.width, window_shape.height),
                (content_shape.width, content_shape.height),
                self.margin,
            )
            .map_err(|error| format!("ventana de la isla: {error}"))?;

        // Inicio: muestreo perezoso al entrar (el timer refresca mientras siga abierto);
        // solo se muestrean los bloques activos.
        if self.expanded
            && self.active == TabId::Home
            && self.presence != Presence::Hidden
            && self.home_due
        {
            self.home_due = false;
            let blocks = home_blocks(self.config.current());
            if blocks.summary {
                self.sample_home();
            }
            if blocks.events {
                self.refresh_home_events();
            }
        }
        let config = self.config.current();
        let home_blocks_now = home_blocks(config);
        let home_name = config.home.name.clone();
        let visible: Vec<TabId> = visible_tabs(&config.tabs.disabled);
        let show_clock = config.island.show_clock;
        let clock = if show_clock {
            self.clock.clone()
        } else {
            String::new()
        };
        let date = if show_clock && config.island.show_date {
            date_text()
        } else {
            String::new()
        };
        let recent_items: Vec<RecentItem> = self.recent.iter().cloned().collect();
        let home_texts = HomeTexts::load(items.len());
        let texts = home_texts.texts();
        let toast_text = self.toast.as_ref().map(|toast| toast.text.clone());
        // La barra cerrada usa el progreso suavizado solo si la tarea es determinada;
        // si es indeterminada se deja `None` para que la barra deslice con `phase`.
        let bar_progress = items
            .first()
            .and_then(|task| task.fraction.map(|_| self.bar_progress));
        // Datos de Inicio (se formatean aquí; la isla no guarda estado ni consulta red).
        // Los bloques ocultos no formatean datos ni leen clima/eventos.
        let now = chrono::Local::now();
        let now_ms = unix_now_ms();
        let greeting = greeting_with_name(&greeting_text(now.hour()), &home_name);
        let long_date = long_date_now();
        let summary_tiles = if home_blocks_now.summary {
            home_summary_tiles(self.home_summary.as_ref())
        } else {
            Vec::new()
        };
        let weather_item = if home_blocks_now.weather {
            self.home_weather()
        } else {
            None
        };
        let event_items: Vec<EventItem> = if home_blocks_now.events {
            self.home_events
                .iter()
                .map(|event| EventItem {
                    title: event.title.clone(),
                    when: event_when_label(
                        event.start_ms,
                        now_ms,
                        event.all_day,
                        self.clock_format(),
                    ),
                })
                .collect()
        } else {
            Vec::new()
        };
        // La lista de Tareas se acota al máximo desplazable antes de dibujar.
        let run_layout = pill::running_layout(
            content_size_for(TabId::Running),
            items.len(),
            recent_items.len(),
        );
        if self.expanded && self.active == TabId::Running {
            let max = run_layout.max_scroll;
            let clamped = if self.running_scroll.is_finite() {
                self.running_scroll.clamp(0.0, max)
            } else {
                0.0
            };
            if (clamped - self.running_scroll).abs() > f32::EPSILON {
                self.running_scroll = clamped;
                self.running_scroll_anim = Anim::settled(clamped);
            }
            let target = if self.running_scroll_target.is_finite() {
                self.running_scroll_target.clamp(0.0, max)
            } else {
                0.0
            };
            if (target - self.running_scroll_target).abs() > f32::EPSILON
                || !self.running_scroll_target.is_finite()
            {
                self.running_scroll_target = target;
                if self.running_scroll_anim.finished(motion_now) {
                    self.running_scroll_anim =
                        Anim::new(motion_now, self.running_scroll, target, SCROLL_ANIM_MS);
                } else {
                    self.running_scroll_anim
                        .retarget(motion_now, target, SCROLL_ANIM_MS);
                }
            }
        }
        let running_scroll = self.running_scroll;
        let content_mix = self.content_anim.value(motion_now).clamp(0.0, 1.0);
        let content_dip = (1.0 - content_mix) * CONTENT_SLIDE_DIP;
        let hover_levels = self.hover_levels(motion_now);
        let home_view = View {
            clock: &clock,
            date: &date,
            tab: Tab::Home,
            tasks: &items,
            toast: toast_text.as_deref(),
            phase: phase_now(),
            bar_progress,
            texts,
            greeting: &greeting,
            long_date: &long_date,
            summary: &summary_tiles,
            weather: weather_item.as_ref(),
            events: &event_items,
            recent: &recent_items,
            running_scroll: 0.0,
            show_summary: home_blocks_now.summary,
            show_weather: home_blocks_now.weather,
            show_events: home_blocks_now.events,
            show_tasks: home_blocks_now.tasks,
        };
        let running_view = View {
            tab: Tab::Tasks,
            running_scroll,
            ..home_view
        };
        let expanded = self.expanded;
        // Durante el morph de apertura o cierre se sigue dibujando la tarjeta expandida.
        let content_expanded = expanded || self.morph.as_ref().is_some_and(|m| m.content_expanded);
        let active = self.active;
        let theme = self.theme;
        let shape = content_shape;
        let content = pill_content(self.presence, content_expanded);
        let hover = if expanded { self.hover_tab } else { None };
        // Al pasar el raton por una pestana, la cabecera muestra su nombre (descubrible).
        let title_text = tab_title(hover.unwrap_or(active));
        let title_anim = self.title_anim;
        let perf_section = self.perf_section;
        let overview_label = text_or("performance.section.overview", "Resumen");
        let storage_label = text_or("performance.section.storage", "Almacenamiento");
        let processes_label = text_or("performance.section.processes", "Procesos");
        let content_theme = theme.with_accent(active.accent(theme.is_light));
        let module = if content_expanded && !matches!(active, TabId::Home | TabId::Running) {
            tab_index(active).and_then(|index| self.tabs[index].as_mut())
        } else {
            None
        };
        let taskmanager = if content_expanded
            && active == TabId::Performance
            && perf_section == PerfSection::Processes
        {
            self.taskmanager.as_mut()
        } else {
            None
        };
        let storage = if content_expanded
            && active == TabId::Performance
            && perf_section == PerfSection::Storage
        {
            self.storage.as_mut()
        } else {
            None
        };
        let hits = dux_ui::paint(
            overlay.surface(),
            overlay.dwrite(),
            overlay.scale(),
            |painter| {
                let draw_content = |painter: &mut dux_ui::Painter<'_>| -> dux_ui::Result<()> {
                    if !content_expanded {
                        return pill::draw(painter, &theme, shape, content, &home_view);
                    }
                    let shell = ShellView {
                        active,
                        hover,
                        title: &title_text,
                        title_anim,
                        tabs: &visible,
                        hover_levels: &hover_levels,
                    };
                    let area = pill::draw_shell(painter, &theme, shape, &shell)?;
                    if area.w <= 0.0 || area.h <= 0.0 {
                        return Ok(());
                    }
                    painter.push_clip(area);
                    let result = painter.with_opacity(area, content_mix, |painter| {
                        painter.with_translate(area.x, area.y + content_dip, |painter| match active
                        {
                            TabId::Home => {
                                pill::draw_home(painter, &theme, (area.w, area.h), &home_view)
                            }
                            TabId::Running => {
                                pill::draw_running(painter, &theme, (area.w, area.h), &running_view)
                            }
                            TabId::Performance => {
                                let seg = perf_segmented_rect(area.w);
                                widgets::segmented(
                                    painter,
                                    &theme,
                                    PERF_SUB_OVERVIEW,
                                    &[PERF_SUB_OVERVIEW, PERF_SUB_STORAGE, PERF_SUB_PROCESSES],
                                    seg,
                                    &[
                                        overview_label.as_str(),
                                        storage_label.as_str(),
                                        processes_label.as_str(),
                                    ],
                                    perf_section_index(perf_section),
                                )?;
                                let sub_size = (area.w, (area.h - PERF_CONTENT_Y).max(0.0));
                                painter.with_translate(0.0, PERF_CONTENT_Y, |painter| {
                                    match perf_section {
                                        PerfSection::Overview => match module {
                                            Some(Module::Performance(panel)) => panel
                                                .draw_embedded(painter, &content_theme, sub_size),
                                            _ => Ok(()),
                                        },
                                        PerfSection::Storage => match storage {
                                            Some(panel) => panel.draw_embedded(
                                                painter,
                                                &content_theme,
                                                sub_size,
                                            ),
                                            None => Ok(()),
                                        },
                                        PerfSection::Processes => match taskmanager {
                                            Some(panel) => panel.draw_embedded(
                                                painter,
                                                &content_theme,
                                                sub_size,
                                            ),
                                            None => Ok(()),
                                        },
                                    }
                                })
                            }
                            _ => match module {
                                Some(module) => {
                                    module.draw_embedded(painter, &content_theme, (area.w, area.h))
                                }
                                None => Ok(()),
                            },
                        })
                    });
                    painter.pop_clip();
                    result
                };
                draw_content(painter)
            },
        )
        .map_err(|error| format!("dibujo: {error}"))?;
        self.hits = hits;
        self.content_origin = overlay.content_origin();
        if !overlay.is_visible() {
            overlay.set_visible(true);
        }
        self.arm_module_timer(overlay);
        self.arm_home_timer(overlay);
        self.sync_hud(false)?;
        self.arm_hud_timer(overlay);
        self.sync_blink(overlay);
        self.arm_motion_timer(overlay);
        Ok(())
    }

    /// Verdadero si el modulo de Rendimiento ya existe y pide la superposicion.
    fn performance_overlay_enabled(&self) -> bool {
        tab_index(TabId::Performance)
            .and_then(|index| self.tabs.get(index))
            .and_then(|slot| slot.as_ref())
            .is_some_and(
                |module| matches!(module, Module::Performance(panel) if panel.overlay_enabled()),
            )
    }

    /// Crea o actualiza la superposicion de Rendimiento (HUD negro) y la muestra u oculta.
    fn sync_hud(&mut self, tick: bool) -> AnyResult<()> {
        let Some(slot) = tab_index(TabId::Performance)
            .and_then(|index| self.tabs.get_mut(index))
            .and_then(|slot| slot.as_mut())
        else {
            if let Some(hud) = &self.hud {
                hud.show(false);
            }
            return Ok(());
        };
        let Module::Performance(panel) = slot else {
            return Ok(());
        };
        if !panel.overlay_enabled() {
            if let Some(hud) = &self.hud {
                hud.show(false);
            }
            return Ok(());
        }
        if tick {
            panel.tick();
        }
        let samples = panel.samples().to_vec();
        let settings = panel.settings().clone();
        let anchor = hud_anchor(panel.overlay_anchor());
        let (width, height) = dux_performance::overlay::overlay_size(&samples, &settings);
        if self.hud.is_none() {
            let width = width.max(1.0);
            match Hud::create(Arc::clone(&self.device), width, height) {
                Ok(hud) => self.hud = Some(hud),
                Err(error) => {
                    logging::warn(&format!("no se pudo crear la superposicion: {error}"));
                    return Ok(());
                }
            }
        }
        let theme = self.theme;
        let dwrite = self.device.dwrite();
        let Some(hud) = self.hud.as_mut() else {
            return Ok(());
        };
        hud.sync_size(width, height)
            .map_err(|error| format!("tamaño de la superposicion: {error}"))?;
        hud.set_anchor(anchor, width, height);
        let painted = dux_ui::paint(hud.surface(), dwrite, hud.scale(), |painter| {
            dux_performance::overlay::draw_overlay(painter, &theme, &samples, &settings).map(|_| ())
        });
        hud.show(true);
        painted.map_err(|error| format!("dibujo de la superposicion: {error}"))?;
        Ok(())
    }

    fn arm_hud_timer(&self, overlay: &Overlay) {
        if self.performance_overlay_enabled() {
            overlay.set_timer(TIMER_HUD, HUD_REFRESH_MS);
        } else {
            overlay.clear_timer(TIMER_HUD);
        }
    }

    /// Si el sistema cedió el foco al overlay con la isla cerrada (por ejemplo al
    /// cerrar una ventana en pantalla completa), revalida la presencia y sale de la muesca.
    fn clear_stray_focus(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if self.expanded || !overlay.owns_focus() {
            return Ok(());
        }
        let next = self.screen_presence(overlay.scale());
        self.gate.reset(next);
        self.apply_presence(overlay, next)
    }

    /// Aplica una presencia ya confirmada por la histeresis y anima hasta el nuevo modo.
    fn apply_presence(&mut self, overlay: &mut Overlay, next: Presence) -> AnyResult<()> {
        if next == self.presence {
            return Ok(());
        }
        let was_hidden = self.presence == Presence::Hidden;
        let was_expanded = self.expanded;
        // Una isla abierta desde la pill se cierra al confirmarse muesca u ocultar;
        // la abierta desde la muesca no pasa por aqui (su presencia no cambia) y sigue
        // abierta hasta que el usuario la cierre; al colapsar se reevalua.
        let collapse = closes_expanded_on_presence(self.expanded, self.presence, next);
        if next == Presence::Hidden || collapse {
            self.drop.reset();
        }
        if collapse {
            self.expanded = false;
            self.hover_tab = None;
            self.hover_settings = false;
            self.title_anim = 1.0;
            self.title_anim_start = None;
            if overlay.owns_focus() {
                overlay.give_back();
            }
            overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
        }
        self.presence = next;
        let shape = rest_shape(next);
        let margin = target_margin(next);
        // Ocultar y salir de oculto fijan la forma final sin morph; el resto anima.
        if next == Presence::Hidden || was_hidden {
            self.morph = None;
            self.stop_motion_timer(overlay);
            self.shape = shape;
            self.margin = margin;
            let result = self.render(overlay);
            // Al volver de oculta, `render` ya reafirmó al mostrarse; el resto se reafirma aquí.
            self.reassert_island(overlay, !was_hidden);
            return result;
        }
        // Si habia una tarjeta abierta (o se estaba cerrando), el morph sigue mostrandola
        // mientras la region la recorta; entre formas de reposo se dibuja el destino.
        let content_expanded =
            was_expanded || self.morph.as_ref().is_some_and(|m| m.content_expanded);
        let result = self.animate_to(overlay, shape, margin, content_expanded);
        self.reassert_island(overlay, true);
        result
    }
    /// Relee config.toml si cambió en disco y aplica los valores nuevos.
    fn check_config(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let modified = mtime(self.config.path());
        if modified == self.config_mtime {
            return Ok(());
        }
        self.config_mtime = modified;
        match self.config.reload() {
            Ok(true) => self.apply_config(overlay),
            Ok(false) => Ok(()),
            Err(error) => {
                logging::warn(&format!(
                    "config.toml inválido; se mantiene la última configuración: {error}"
                ));
                Ok(())
            }
        }
    }

    fn apply_config(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let config = self.config.current().clone();
        i18n::set_language(&config.general.language);
        self.apply_hotkeys(overlay);
        // Inicio relee sus datos al repintar (los bloques recién activados se muestrean ya).
        self.home_due = true;
        self.tray.set_visible(config.general.show_tray_icon);
        self.screentime.set_enabled(config.screentime.enabled);
        self.screentime
            .set_hidden_apps(config.screentime.hidden_apps.clone());
        self.clock = current_clock(config.general.clock_format);
        if let Some(Module::Calendar(panel)) = self.module_mut(TabId::Calendar) {
            panel.set_clock_format(config.general.clock_format);
        }
        if let Some(Module::Extras(panel)) = self.module_mut(TabId::Extras) {
            panel.apply_config(&config.extras);
        }
        let download_dir = downloads_dir(&self.paths, &config);
        if let Some(Module::Downloads(panel)) = self.module_mut(TabId::Downloads) {
            panel.set_download_dir(download_dir);
        }
        // Si la pestaña activa se desactivó en Ajustes, se vuelve a Inicio.
        let visible = visible_tabs(&config.tabs.disabled);
        if !visible.contains(&self.active) {
            self.active = TabId::Home;
            self.hover_tab = None;
            self.hover_settings = false;
            self.perf_section = PerfSection::Overview;
            if self.expanded {
                self.shape = Shape::for_tab(TabId::Home);
                self.margin = TOP_MARGIN_DIP;
                self.morph = None;
                self.stop_motion_timer(overlay);
            }
        }
        if let Some(win) = &mut self.settings {
            win.view.set_config(&config);
            win.panel.set_title(&i18n::t("settings.title"));
        }
        if self.settings.is_some() {
            self.paint_settings(overlay)?;
        }
        self.arm_extras_timer(overlay);
        // Cambiar el ajuste de flechas en caliente toma o devuelve el foco de la isla.
        self.sync_island_focus(overlay);
        let next = self.screen_presence(overlay.scale());
        if self.expanded {
            self.render(overlay)?;
        } else {
            self.gate.reset(next);
            if next != self.presence {
                self.apply_presence(overlay, next)?;
            } else {
                // Cambio ajeno a la presencia: repintar con la configuración nueva.
                self.render(overlay)?;
            }
        }
        Ok(())
    }

    fn retheme(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let theme = theme_now();
        if theme == self.theme {
            return Ok(());
        }
        self.theme = theme;
        if let Some(win) = &self.settings {
            win.panel.set_dark_title(!theme.is_light);
        }
        let mut preview_failed = false;
        if let Some(win) = self.preview.as_mut() {
            win.set_dark_title(!theme.is_light);
            if let Err(error) = win.paint(&self.device, &theme) {
                logging::warn(&error);
                preview_failed = true;
            }
        }
        if preview_failed {
            self.preview = None;
        }
        self.paint_settings(overlay)?;
        self.sync_hud(false)?;
        self.render(overlay)?;
        Ok(())
    }

    fn open_menu(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.check_config(overlay)?;
        let entries = menu_entries();
        if let Some(command) = tray::show_menu(overlay.hwnd(), &entries) {
            self.run_command(command, overlay)?;
        }
        Ok(())
    }

    fn run_command(&mut self, command: u32, overlay: &mut Overlay) -> AnyResult<()> {
        match command {
            CMD_SETTINGS => self.open_settings(overlay)?,
            CMD_QUIT => {
                // Cierra ventanas, da de baja el atajo global y cancela las tareas antes de
                // terminar el bucle de mensajes.
                overlay.unregister_hotkey(HOTKEY_OPEN_ID);
                self.hotkey = None;
                self.preview = None;
                self.settings = None;
                self.taskmanager = None;
                self.tools_task = None;
                self.module_timer = None;
                overlay.clear_timer(TIMER_MODULE);
                overlay.clear_timer(TIMER_HUD);
                overlay.clear_timer(TIMER_SETTINGS);
                overlay.clear_timer(TIMER_BLINK);
                overlay.clear_timer(TIMER_ANIM);
                self.motion_armed = false;
                self.settings_timer_armed = false;
                overlay.clear_timer(TIMER_REMIND);
                overlay.clear_timer(TIMER_OUTSIDE);
                overlay.clear_timer(TIMER_PROGRESS);
                overlay.clear_timer(TIMER_EXTRAS);
                overlay.clear_timer(TIMER_PREVIEW);
                self.drop.reset();
                self.tasks.cancel_all();
                overlay.close();
            }
            _ => {}
        }
        Ok(())
    }

    fn open_settings(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        // Abrir una ventana externa minimiza la isla ( queda como pill arriba).
        if self.expanded {
            self.collapse(overlay)?;
        }
        if let Some(win) = &self.settings {
            if overlay.owns_focus() {
                overlay.give_back();
            }
            win.panel.focus();
            return Ok(());
        }
        if overlay.owns_focus() {
            overlay.give_back();
        }
        if let Some(next) =
            synced_start_with_windows(self.config.current(), appearance::start_with_windows())
        {
            match self.config.set(next) {
                Ok(()) => self.config_mtime = mtime(self.config.path()),
                Err(error) => logging::warn(&format!(
                    "no se pudo sincronizar el inicio con Windows: {error}"
                )),
            }
        }
        let title = i18n::t("settings.title");
        match Panel::create(
            Arc::clone(&self.device),
            overlay.hwnd(),
            &title,
            SETTINGS_SIZE.0,
            SETTINGS_SIZE.1,
        ) {
            Ok(panel) => {
                panel.set_dark_title(!self.theme.is_light);
                let mut view = SettingsView::new(self.config.current());
                view.set_motion(true);
                self.settings = Some(SettingsWindow {
                    panel,
                    view,
                    hits: HitMap::default(),
                });
                self.paint_settings(overlay)?;
                if let Some(win) = &self.settings {
                    win.panel.focus();
                }
            }
            Err(error) => logging::warn(&format!("no se pudo abrir ajustes: {error}")),
        }
        Ok(())
    }

    /// Refresca la lista de apps del historial en Ajustes si cambió mientras está abierta.
    fn sync_settings_apps(&mut self, overlay: &Overlay) -> AnyResult<()> {
        let Some(win) = &self.settings else {
            return Ok(());
        };
        let totals = self.screentime.app_totals();
        if win.view.app_totals() == totals.as_slice() {
            return Ok(());
        }
        self.paint_settings(overlay)
    }

    fn paint_settings(&mut self, overlay: &Overlay) -> AnyResult<()> {
        let device = Arc::clone(&self.device);
        let theme = self.theme;
        // El historial del servicio se refresca en cada repintado de Ajustes.
        let app_totals = self.screentime.app_totals();
        let app_icons = self.screentime.app_icons();
        let Some(win) = self.settings.as_mut() else {
            if self.settings_timer_armed {
                self.settings_timer_armed = false;
                overlay.clear_timer(TIMER_SETTINGS);
            }
            return Ok(());
        };
        win.view.set_app_totals(app_totals);
        win.view.set_app_icons(app_icons);
        // Avanza las animaciones antes de dibujar; el tick solo sigue armado si quedan.
        let animating = win.view.tick(Instant::now());
        win.panel
            .sync_size()
            .map_err(|e| format!("tamaño de ajustes: {e}"))?;
        let size = win.panel.size_dip();
        let view = &win.view;
        let hits = dux_ui::paint(
            win.panel.surface(),
            device.dwrite(),
            win.panel.scale(),
            |painter| view.draw(painter, &theme, size),
        )
        .map_err(|e| format!("dibujo de ajustes: {e}"))?;
        win.hits = hits;
        let keep_ticking = animating && win.panel.alive();
        if keep_ticking {
            if !self.settings_timer_armed {
                self.settings_timer_armed = true;
                overlay.set_timer(TIMER_SETTINGS, UI_TICK_MS);
            }
        } else if self.settings_timer_armed {
            self.settings_timer_armed = false;
            overlay.clear_timer(TIMER_SETTINGS);
        }
        Ok(())
    }

    fn handle_panel_events(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.handle_settings_events(overlay)?;
        self.handle_preview_events(overlay)?;
        Ok(())
    }

    /// Guarda y aplica la configuración nueva que devuelve un control de Ajustes.
    fn apply_settings_config(
        &mut self,
        overlay: &mut Overlay,
        next: AppConfig,
        id: &str,
    ) -> AnyResult<()> {
        let mut accepted = true;
        if id == TOGGLE_START_WITH_WINDOWS
            && let Err(error) = appearance::set_start_with_windows(next.general.start_with_windows)
        {
            logging::warn(&format!(
                "no se pudo cambiar el inicio con Windows: {error}"
            ));
            accepted = false;
        }
        if accepted {
            match self.config.set(next) {
                Ok(()) => {
                    self.config_mtime = mtime(self.config.path());
                    self.apply_config(overlay)?;
                }
                Err(error) => {
                    logging::warn(&format!("no se pudo guardar config.toml: {error}"));
                    if let Some(win) = &mut self.settings {
                        win.view.set_config(self.config.current());
                    }
                }
            }
        } else if let Some(win) = &mut self.settings {
            win.view.set_config(self.config.current());
        }
        Ok(())
    }

    fn handle_settings_events(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let events = match &self.settings {
            Some(win) => win.panel.drain_events(),
            None => return Ok(()),
        };
        if events.is_empty() {
            return Ok(());
        }
        let mut repaint = false;
        for event in events {
            match event {
                PanelEvent::Paint => {
                    // Sin posición de ratón en el repintado: se limpia el hover anterior.
                    if let Some(win) = &mut self.settings
                        && win.view.hover().is_some()
                    {
                        win.view.set_hover(None);
                    }
                    repaint = true;
                }
                PanelEvent::DpiChanged => repaint = true,
                PanelEvent::Wheel { delta } => {
                    if let Some(win) = &mut self.settings
                        && win.view.wheel(delta)
                    {
                        repaint = true;
                    }
                }
                PanelEvent::MouseMove { x, y } => {
                    let hit = self
                        .settings
                        .as_ref()
                        .and_then(|win| win.hits.hit_region(x, y))
                        .map(|region| (region.id, region.extra));
                    if let Some(win) = &mut self.settings
                        && win.view.set_hover_region(hit)
                    {
                        repaint = true;
                    }
                }
                PanelEvent::CloseRequested => {
                    self.close_settings(overlay);
                    return Ok(());
                }
                PanelEvent::Escape => {
                    // Escape cancela la captura del atajo o desenfoca el nombre antes que
                    // cerrar la ventana; si la vista no lo usa, cierra Ajustes.
                    let outcome = match &mut self.settings {
                        Some(win) => win.view.key(VK_ESCAPE, KeyMods::default()),
                        None => KeyResult::Ignored,
                    };
                    match outcome {
                        KeyResult::Ignored => {
                            self.close_settings(overlay);
                            return Ok(());
                        }
                        KeyResult::Changed => repaint = true,
                        KeyResult::Config(next) => {
                            self.apply_settings_config(overlay, *next, "")?;
                            repaint = true;
                        }
                    }
                }
                PanelEvent::Key { vk, ctrl, shift } => {
                    let Some(win) = self.settings.as_mut() else {
                        continue;
                    };
                    let (last_ctrl, alt, last_shift, win_mod) = last_panel_key_modifiers();
                    let mods = KeyMods {
                        ctrl: ctrl || last_ctrl,
                        alt,
                        shift: shift || last_shift,
                        win: win_mod,
                    };
                    let mut next_config = None;
                    let mut changed = false;
                    // Copiar, cortar y pegar en el campo de nombre los coordina la app.
                    let editing_name = win.view.name_focused() && !win.view.is_capturing();
                    if editing_name && mods.ctrl && vk == VK_C {
                        if let Some(text) = win.view.copy() {
                            clipboard::set_text(&text);
                        }
                    } else if editing_name && mods.ctrl && vk == VK_X {
                        if let Some(text) = win.view.copy() {
                            clipboard::set_text(&text);
                        }
                        next_config = win.view.cut();
                    } else if editing_name && mods.ctrl && vk == VK_V {
                        if let Some(text) = clipboard::get_text() {
                            next_config = win.view.paste(&text);
                        }
                    } else {
                        match win.view.key(vk, mods) {
                            KeyResult::Ignored => {}
                            KeyResult::Changed => changed = true,
                            KeyResult::Config(next) => next_config = Some(*next),
                        }
                    }
                    if let Some(next) = next_config {
                        self.apply_settings_config(overlay, next, "")?;
                        repaint = true;
                    } else if changed {
                        repaint = true;
                    }
                }
                PanelEvent::Char(ch) => {
                    let next = match &mut self.settings {
                        Some(win) => win.view.char_input(ch),
                        None => None,
                    };
                    if let Some(next) = next {
                        self.apply_settings_config(overlay, next, "")?;
                    }
                    repaint = true;
                }
                PanelEvent::Click { x, y } => {
                    let Some(region) = self
                        .settings
                        .as_ref()
                        .and_then(|win| win.hits.hit_region(x, y))
                    else {
                        continue;
                    };
                    let id = region.id;
                    let extra = region.extra;
                    let (next, link) = match &mut self.settings {
                        Some(win) => {
                            win.view.set_hover_region(Some((id, extra)));
                            let next = win.view.click_region(id, extra);
                            (next, win.view.take_link())
                        }
                        None => (None, None),
                    };
                    if let Some(next) = next {
                        self.apply_settings_config(overlay, next, id)?;
                    }
                    if let Some(url) = link
                        && !shell::open(url)
                    {
                        logging::warn(&format!("no se pudo abrir el enlace: {url}"));
                    }
                    repaint = true;
                }
                PanelEvent::ThemeChanged => self.retheme(overlay)?,
                PanelEvent::DropFiles { .. } => {}
            }
        }
        if repaint {
            self.sync_blink(overlay);
            self.paint_settings(overlay)?;
        }
        Ok(())
    }

    /// Cierra Ajustes y devuelve la isla al frente: mientras estuvo abierto pudo quedar
    /// debajo de otras topmost, y con Ajustes abierto no se reafirmó.
    fn close_settings(&mut self, overlay: &mut Overlay) {
        self.settings = None;
        self.stop_settings_timer(overlay);
        self.sync_blink(overlay);
        self.reassert_island(overlay, true);
    }

    /// Abre Herramientas con una herramienta seleccionada (resultado `tool:<id>` de Buscar).
    fn open_tool(&mut self, overlay: &mut Overlay, id: &str) -> AnyResult<()> {
        if !self.ensure_module(overlay, TabId::Tools) {
            return Ok(());
        }
        if let Some(module) = self.module_mut(TabId::Tools) {
            module.select_tool(id);
        }
        if self.active != TabId::Tools {
            self.animate_title();
            self.start_content_anim(Instant::now());
        }
        self.active = TabId::Tools;
        self.hover_tab = None;
        self.hover_settings = false;
        if self.expanded {
            self.snap_to_tab(overlay, TabId::Tools)?;
            self.sync_island_focus(overlay);
        } else {
            self.render(overlay)?;
        }
        Ok(())
    }

    /// Empieza el arrastre de archivos sobre la isla: si esta cerrada (pill o muesca)
    /// la abre como un clic, en la pestana activa y con el morph de apertura. Si ya
    /// estaba abierta la deja tal cual y si esta oculta lo ignora.
    fn drag_enter(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if self.drop.on_enter(self.presence, self.expanded) == DropAction::Open {
            // Si venimos de la muesca, se abre pegada al borde para no soltar el
            // puntero (que esta en y=0..10) al crecer la ventana hacia abajo.
            self.open_island(overlay, drag_open_margin(self.presence))?;
        }
        Ok(())
    }

    /// El arrastre salio de la isla: si la habiamos abierto nosotros al entrar, se
    /// colapsa con el morph normal hasta la pill o la muesca; si ya estaba abierta
    /// antes del arrastre, no se cierra.
    fn drag_leave(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if self.drop.on_leave() == DropAction::Close {
            self.collapse(overlay)?;
        }
        Ok(())
    }

    /// Cambia a Herramientas si hace falta y entrega las rutas a la herramienta abierta.
    fn deliver_to_tools(&mut self, overlay: &mut Overlay, paths: &[String]) -> AnyResult<()> {
        if self.active != TabId::Tools {
            if !self.ensure_module(overlay, TabId::Tools) {
                return Ok(());
            }
            self.active = TabId::Tools;
            self.hover_tab = None;
            self.hover_settings = false;
            self.animate_title();
            self.start_content_anim(Instant::now());
            self.snap_to_tab(overlay, TabId::Tools)?;
            self.sync_island_focus(overlay);
        }
        // Si no hay herramienta abierta o no tiene campo de archivo, `accept_dropped_paths`
        // devuelve false y se queda el catalogo de Herramientas visible.
        let accepted = self
            .module_mut(TabId::Tools)
            .is_some_and(|module| module.take_dropped_paths(paths));
        if accepted {
            self.sync_island_focus(overlay);
            self.pump_tool_requests(overlay)?;
        }
        self.render(overlay)
    }

    /// Recibe archivos soltados sobre la isla: los entrega en Herramientas. Si la isla
    /// estaba cerrada (suelta sin entrada previa) la abre; en Hidden se ignora.
    fn drop_files(&mut self, overlay: &mut Overlay, paths: Vec<String>) -> AnyResult<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let action = self.drop.on_drop();
        if action != DropAction::Deliver || self.presence == Presence::Hidden {
            return Ok(());
        }
        if !self.expanded {
            self.open_island(overlay, drag_open_margin(self.presence))?;
        }
        self.deliver_to_tools(overlay, &paths)
    }

    /// Abre la isla en Rendimiento con la subvista indicada, expandiendola si hace falta.
    fn open_performance(&mut self, overlay: &mut Overlay, section: PerfSection) -> AnyResult<()> {
        if self.presence != Presence::Compact {
            return Ok(());
        }
        self.perf_section = section;
        match section {
            PerfSection::Processes => self.ensure_processes(),
            PerfSection::Storage => {
                self.ensure_storage();
                if let Some(panel) = self.storage.as_mut() {
                    panel.refresh();
                }
            }
            PerfSection::Overview => {}
        }
        let tab_changed = self.active != TabId::Performance;
        let was_expanded = self.expanded;
        self.active = TabId::Performance;
        self.hover_tab = None;
        self.hover_settings = false;
        self.expanded = true;
        if tab_changed {
            self.animate_title();
            self.start_content_anim(Instant::now());
        }
        if was_expanded {
            self.snap_to_tab(overlay, TabId::Performance)?;
        } else {
            self.left_was_down = input::left_button_down();
            self.animate_to(
                overlay,
                Shape::for_tab(TabId::Performance),
                TOP_MARGIN_DIP,
                true,
            )?;
        }
        self.reassert_island(overlay, true);
        self.sync_island_focus(overlay);
        Ok(())
    }

    fn handle_action(
        &mut self,
        overlay: &mut Overlay,
        action: Option<ModuleAction>,
    ) -> AnyResult<()> {
        let Some(action) = action else {
            return Ok(());
        };
        match action {
            ModuleAction::Copy(text) => {
                clipboard::set_text(&text);
            }
            ModuleAction::Open(target) => {
                if target == "taskmanager:" || target == "setting:taskmanager" {
                    self.open_performance(overlay, PerfSection::Processes)?;
                } else if let Some(rest) = target
                    .strip_prefix("setting:")
                    .or_else(|| target.strip_prefix("settings:"))
                {
                    self.open_settings(overlay)?;
                    let nav = settings_nav_target(rest);
                    if let Some(nav) = nav
                        && let Some(win) = &mut self.settings
                    {
                        win.view.click(nav);
                        self.paint_settings(overlay)?;
                    }
                } else if let Some(tool_id) = target.strip_prefix("tool:") {
                    self.open_tool(overlay, tool_id)?;
                } else if !shell::open(&target) {
                    logging::warn(&format!("no se pudo abrir: {target}"));
                }
            }
            ModuleAction::Reveal(target) => {
                if !shell::reveal(&target) {
                    logging::warn(&format!("no se pudo mostrar en el explorador: {target}"));
                }
            }
            ModuleAction::PickDownloadsFolder => {
                let title = i18n::t("downloads.folder.dialog_title");
                if let Some(folder) = dialog::pick_folder(Some(overlay.hwnd()), &title) {
                    self.set_downloads_folder(folder);
                }
            }
        }
        Ok(())
    }

    /// Cambia la carpeta de las nuevas descargas: la crea si falta, la guarda en la
    /// configuración y la aplica al motor en caliente (las descargas ya encoladas no cambian).
    fn set_downloads_folder(&mut self, folder: PathBuf) {
        if let Err(error) = fs::create_dir_all(&folder) {
            logging::warn(&format!(
                "no se pudo crear la carpeta de descargas {}: {error}",
                folder.display()
            ));
            self.toast = Some(Toast {
                text: i18n::t("downloads.folder.error"),
                until: Instant::now() + Duration::from_millis(TOAST_MS),
            });
            return;
        }
        let mut config = self.config.current().clone();
        if config.downloads.directory.as_deref() != Some(folder.as_path()) {
            config.downloads.directory = Some(folder.clone());
            match self.config.set(config) {
                Ok(()) => self.config_mtime = mtime(self.config.path()),
                Err(error) => {
                    logging::warn(&format!(
                        "no se pudo guardar la carpeta de descargas: {error}"
                    ));
                    self.toast = Some(Toast {
                        text: i18n::t("downloads.folder.error"),
                        until: Instant::now() + Duration::from_millis(TOAST_MS),
                    });
                    return;
                }
            }
        }
        if let Some(Module::Downloads(panel)) = self.module_mut(TabId::Downloads) {
            panel.set_download_dir(folder);
        }
    }

    fn after_module_interaction(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.sync_extras(overlay);
        self.pump_tool_requests(overlay)?;
        self.launch_pending_probe(overlay.waker());
        self.sync_fps_capture(overlay.waker());
        self.sync_drag_capture(overlay);
        self.arm_module_timer(overlay);
        Ok(())
    }

    /// Atiende favoritos, cancelaciones y peticiones de ejecucion pendientes de Herramientas.
    /// Se llama tras interactuar con el modulo y en cada tick del temporizador de Tools.
    fn pump_tool_requests(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let favorites = self
            .module_mut(TabId::Tools)
            .and_then(|module| module.take_tool_favorites());
        if let Some(favorites) = favorites
            && *self.config.current().tools.favorites != favorites
        {
            let mut config = self.config.current().clone();
            config.tools.favorites = favorites;
            match self.config.set(config) {
                Ok(()) => self.config_mtime = mtime(self.config.path()),
                Err(error) => logging::warn(&format!(
                    "no se pudieron guardar los favoritos de herramientas: {error}"
                )),
            }
        }
        let cancel_requested = self
            .module_mut(TabId::Tools)
            .is_some_and(|module| module.take_cancel_request());
        if cancel_requested && let Some(run) = &self.tools_task {
            self.tasks.cancel(run.task_id);
        }
        let request = self
            .module_mut(TabId::Tools)
            .and_then(|module| module.take_tool_run());
        if let Some(request) = request {
            self.start_tool_run(request);
        }
        let preview = self
            .module_mut(TabId::Tools)
            .and_then(|module| match module {
                Module::Tools(panel) => panel.take_preview_request(),
                _ => None,
            });
        if let Some(request) = preview {
            self.open_preview(overlay, request)?;
        }
        self.arm_module_timer(overlay);
        Ok(())
    }

    /// Abre (o reemplaza) la ventana externa de vista previa visual de Herramientas.
    /// La isla se minimiza en el acto con su animacion de cierre.
    fn open_preview(&mut self, overlay: &mut Overlay, request: PreviewRequest) -> AnyResult<()> {
        if self.expanded {
            self.collapse(overlay)?;
        }
        if let Some(win) = self.preview.as_ref()
            && win.alive()
        {
            win.close();
        }
        self.preview = None;
        match PreviewWindow::open_with_host(
            request,
            !self.theme.is_light,
            Arc::clone(&self.device),
            overlay.hwnd(),
        ) {
            Ok(win) => {
                self.preview = Some(win);
                let mut failed = false;
                if let Some(win) = self.preview.as_mut()
                    && let Err(error) = win.paint(&self.device, &self.theme)
                {
                    logging::warn(&error);
                    failed = true;
                }
                if failed {
                    self.preview = None;
                }
            }
            Err(message) => {
                logging::warn(&format!("no se pudo abrir la vista previa: {message}"));
                self.toast = Some(Toast {
                    text: message,
                    until: Instant::now() + Duration::from_millis(TOAST_MS),
                });
            }
        }
        self.arm_preview_timer(overlay);
        Ok(())
    }

    /// Arma el timer de reproduccion de la vista previa solo mientras reproduce.
    fn arm_preview_timer(&mut self, overlay: &Overlay) {
        let desired = self
            .preview
            .as_ref()
            .filter(|win| win.wants_ticks())
            .map(|_| dux_preview::PLAYBACK_TICK_MS);
        if desired == self.preview_timer {
            return;
        }
        self.preview_timer = desired;
        match desired {
            Some(ms) => overlay.set_timer(TIMER_PREVIEW, ms),
            None => overlay.clear_timer(TIMER_PREVIEW),
        }
    }

    /// Atiende los eventos de la ventana de vista previa: repinta y aplica los valores
    /// al formulario de Herramientas cuando el usuario pulsa "Aplicar al formulario".
    fn handle_preview_events(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let Some(win) = self.preview.as_mut() else {
            return Ok(());
        };
        let actions = win.handle_events(&self.theme);
        let mut paint_failed = false;
        if win.take_dirty()
            && let Err(error) = win.paint(&self.device, &self.theme)
        {
            logging::warn(&error);
            paint_failed = true;
        }
        let alive = win.alive();
        let mut closed = paint_failed || !alive;
        if closed {
            self.preview = None;
        }
        let mut applied = false;
        for action in actions {
            match action {
                PreviewAction::Apply(values) => {
                    let changed =
                        self.module_mut(TabId::Tools)
                            .is_some_and(|module| match module {
                                Module::Tools(panel) => panel.apply_preview_values(values),
                                _ => false,
                            });
                    applied |= changed;
                }
                PreviewAction::Copy(text) => {
                    clipboard::set_text(&text);
                }
                PreviewAction::Open(path) => {
                    if !shell::open(&path) {
                        logging::warn(&format!("no se pudo abrir: {path}"));
                    }
                }
                PreviewAction::Close => {
                    self.preview = None;
                    closed = true;
                }
            }
        }
        if applied {
            self.pump_tool_requests(overlay)?;
            if self.expanded && self.active == TabId::Tools {
                self.render(overlay)?;
            }
        }
        if closed {
            // Al cerrarse la vista previa, la pill vuelve a quedar sola en pantalla.
            self.reassert_island(overlay, true);
        }
        self.arm_preview_timer(overlay);
        Ok(())
    }

    /// Fija el estado del control de FPS en el panel de Rendimiento si ya existe.
    fn set_performance_fps_state(&mut self, state: FpsUiState) {
        if let Some(Module::Performance(panel)) = self.module_mut(TabId::Performance) {
            panel.set_fps_ui_state(state);
        }
    }

    /// Lanza la captura de FPS en un hilo de trabajo (no bloquea la UI).
    fn start_fps_job(&mut self, waker: dux_platform::Waker) {
        if self.fps_job.is_some() {
            return;
        }
        self.fps_job = Some(FpsJob::Start);
        self.set_performance_fps_state(FpsUiState::Starting);
        self.spawn_fps_job(FpsJob::Start, waker);
    }

    /// Detiene la captura de FPS en un hilo de trabajo; al terminar vuelve a `Inactive`.
    fn stop_fps_job(&mut self, waker: dux_platform::Waker) {
        if self.fps_job.is_some() {
            return;
        }
        self.fps_job = Some(FpsJob::Stop);
        self.set_performance_fps_state(FpsUiState::Stopping);
        self.spawn_fps_job(FpsJob::Stop, waker);
    }

    /// Hilo unico de FPS: ejecuta el trabajo, deja el resultado y despierta la UI.
    fn spawn_fps_job(&mut self, job: FpsJob, waker: dux_platform::Waker) {
        let slot = Arc::clone(&self.fps_result);
        if let Ok(mut guard) = slot.lock() {
            *guard = None;
        }
        let spawned = thread::Builder::new()
            .name("dux-fps".into())
            .spawn(move || {
                let result = match job {
                    FpsJob::Start => dux_sensors::start_fps_capture(),
                    FpsJob::Stop => {
                        dux_sensors::stop_fps_capture();
                        Ok(())
                    }
                };
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some((job, result));
                }
                waker.wake_tasks();
            });
        match spawned {
            Ok(handle) => self.fps_worker = Some(handle),
            Err(error) => {
                self.fps_job = None;
                logging::warn(&format!("no se pudo lanzar el hilo de FPS: {error}"));
                if job == FpsJob::Stop {
                    // Sin hilo, se detiene directamente para no dejar el sidecar vivo.
                    dux_sensors::stop_fps_capture();
                    self.set_performance_fps_state(FpsUiState::Inactive);
                } else {
                    self.set_performance_fps_state(FpsUiState::Failed(format!(
                        "no se pudo lanzar el hilo de captura de FPS: {error}"
                    )));
                }
            }
        }
    }

    /// Recoge el resultado del trabajo de FPS si ya termino y actualiza el panel.
    fn poll_fps_job(&mut self) {
        let outcome = self.fps_result.lock().ok().and_then(|mut slot| slot.take());
        let Some((job, result)) = outcome else {
            return;
        };
        self.fps_job = None;
        if let Some(handle) = self.fps_worker.take() {
            let _ = handle.join();
        }
        if job == FpsJob::Start
            && let Err(error) = &result
        {
            logging::warn(&format!("FPS: no se pudo iniciar la captura: {error}"));
        }
        let source = if job == FpsJob::Start && result.is_ok() {
            dux_sensors::fps_backend().map(fps_source)
        } else {
            None
        };
        let state = fps_outcome_state(job, result, source);
        self.set_performance_fps_state(state);
    }

    /// Sincroniza la captura de FPS con los ajustes de Rendimiento: solo se captura cuando
    /// la superposición está activa y FPS está entre sus métricas. Si el arranque falla no
    /// se reintenta en bucle: hace falta apagar y volver a encender la condición.
    /// Devuelve si cambió el estado visible del panel (para repintar).
    fn sync_fps_capture(&mut self, waker: dux_platform::Waker) -> bool {
        if self.fps_job.is_some() {
            return false;
        }
        let (desired, state) = match self.module_mut(TabId::Performance) {
            Some(Module::Performance(panel)) => (
                panel.settings().wants_fps_capture(),
                panel.fps_ui_state().clone(),
            ),
            _ => return false,
        };
        let running = dux_sensors::fps_capture_running();
        if !desired {
            if running {
                self.stop_fps_job(waker);
                return true;
            }
            if !matches!(state, FpsUiState::Inactive) {
                self.set_performance_fps_state(FpsUiState::Inactive);
                return true;
            }
            return false;
        }
        if running {
            if !matches!(state, FpsUiState::Active { .. }) {
                let actual = initial_fps_state(true, dux_sensors::fps_backend());
                self.set_performance_fps_state(actual);
                return true;
            }
            return false;
        }
        if matches!(state, FpsUiState::Failed(_)) {
            return false;
        }
        self.start_fps_job(waker);
        true
    }

    fn launch_pending_probe(&mut self, waker: dux_platform::Waker) {
        let Some(url) = self
            .module_mut(TabId::Downloads)
            .and_then(|module| module.take_pending_probe())
        else {
            return;
        };
        let slot = Arc::clone(&self.probe_result);
        if let Ok(mut guard) = slot.lock() {
            *guard = None;
        }
        let spawned = thread::Builder::new()
            .name("dux-probe".into())
            .spawn(move || {
                let result = dux_downloads::probe_cancellable(&url, CancelToken::new())
                    .map_err(|error| error.to_string());
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(result);
                }
                waker.wake_tasks();
            });
        if let Err(error) = spawned {
            logging::warn(&format!(
                "no se pudo iniciar el analisis de descarga: {error}"
            ));
        }
    }

    fn start_tool_run(&mut self, request: tools_panel::ToolRunRequest) {
        // Una ejecucion nueva reemplaza a la anterior: se cancela si seguia viva.
        if let Some(previous) = self.tools_task.take() {
            self.tasks.cancel(previous.task_id);
        }
        let (sender, receiver) = mpsc::channel();
        let registry = Arc::clone(&self.tools_registry);
        let work_dir = self.paths.data_dir().join("tools");
        if let Err(error) = fs::create_dir_all(&work_dir) {
            logging::warn(&format!(
                "no se pudo crear la carpeta de trabajo de herramientas: {error}"
            ));
        }
        let tool_id = request.id;
        let title = request.title;
        let input = request.input;
        let run_id = request.run_id;
        let task_id = self.tasks.spawn("tools", title, move |ctx| {
            let local = dux_tools::LocalContext::new(ctx, work_dir);
            let Some(tool) = registry.get(tool_id) else {
                let message = format!("herramienta no encontrada: {tool_id}");
                let _ = sender.send(Err(message.clone()));
                return Err(message);
            };
            match tool.run(&input, &local) {
                Ok(output) => {
                    let summary = output
                        .text
                        .clone()
                        .or_else(|| output.files.first().map(|path| path.display().to_string()));
                    let _ = sender.send(Ok(output));
                    Ok(summary)
                }
                Err(error) => {
                    let message = error.to_string();
                    let _ = sender.send(Err(message.clone()));
                    Err(message)
                }
            }
        });
        self.tools_task = Some(ToolsRun {
            task_id,
            receiver,
            run_id,
        });
    }

    fn handle_tasks(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let events = self.drain_task_events();

        let run_task = self.tools_task.as_ref().map(|run| run.task_id);
        if let Some(task_id) = run_task
            && let Some(module) = self.module_mut(TabId::Tools)
        {
            for event in &events {
                if event.id() == task_id
                    && let TaskEvent::Progress {
                        fraction, message, ..
                    } = event
                {
                    module.set_tool_progress(*fraction, message.clone());
                }
            }
        }

        let mut finished_tool: Option<Result<ToolOutput, String>> = None;
        let mut tool_done = false;
        if let Some(run) = &self.tools_task {
            let task_id = run.task_id;
            match run.receiver.try_recv() {
                Ok(result) => {
                    finished_tool = Some(result);
                    tool_done = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    tool_done = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    for event in &events {
                        match event {
                            TaskEvent::Finished { id, .. } if *id == task_id => {
                                tool_done = true;
                                break;
                            }
                            TaskEvent::Failed { id, error } if *id == task_id => {
                                finished_tool = Some(Err(error.clone()));
                                tool_done = true;
                                break;
                            }
                            TaskEvent::Cancelled { id } if *id == task_id => {
                                finished_tool = Some(Err(i18n::t("tools.panel.cancelled")));
                                tool_done = true;
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if tool_done {
            let result = finished_tool.unwrap_or_else(|| Err(i18n::t("tools.panel.error")));
            let run_id = self.tools_task.as_ref().map(|run| run.run_id);
            if let (Some(run_id), Some(module)) = (run_id, self.module_mut(TabId::Tools)) {
                module.set_tool_result(run_id, result);
            }
            self.tools_task = None;
        }

        let probe_result = self
            .probe_result
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(result) = probe_result
            && let Some(module) = self.module_mut(TabId::Downloads)
        {
            module.set_probe_result(result);
            // Un enlace pegado durante la sonda en vuelo se re-analiza en cuanto llega el resultado.
            self.launch_pending_probe(overlay.waker());
            self.arm_module_timer(overlay);
        }

        self.poll_fps_job();
        let _ = self.sync_fps_capture(overlay.waker());
        self.sync_extras(overlay);
        if let Some(Module::Search(panel)) = self.module_mut(TabId::Search) {
            panel.tick();
        }
        // El hilo de Musica avisa por aqui al arrancar (o al fallar) y cuando cambia la sesion.
        let music_error = match self.module_mut(TabId::Music) {
            Some(Module::Music(panel)) => panel.take_error(),
            _ => None,
        };
        if let Some(error) = music_error {
            logging::warn(&format!("no se pudo iniciar la musica: {error}"));
            self.toast = Some(Toast {
                text: i18n::t("music.start_error"),
                until: Instant::now() + Duration::from_millis(TOAST_MS),
            });
        }

        self.collect_home_sample();
        self.render(overlay)?;
        Ok(())
    }

    /// Crea Varios al arrancar (aunque la isla este cerrada) y dispara lo que ya vencio.
    fn ensure_extras(&mut self, overlay: &mut Overlay) {
        if !self.ensure_module(overlay, TabId::Extras) {
            return;
        }
        if let Some(Module::Extras(panel)) = self.module_mut(TabId::Extras) {
            panel.tick();
        }
        self.sync_extras(overlay);
    }

    /// Cadencia que pide Varios para su tick en segundo plano (cronometro, recordatorios,
    /// apagado o clima cargando), independiente de que la isla este abierta.
    fn extras_tick_ms(&self) -> Option<u32> {
        let module = tab_index(TabId::Extras)
            .and_then(|index| self.tabs.get(index))
            .and_then(|slot| slot.as_ref());
        match module {
            Some(Module::Extras(panel)) => panel.background_tick_interval_ms(),
            _ => None,
        }
    }

    fn arm_extras_timer(&mut self, overlay: &Overlay) {
        let desired = self.extras_tick_ms();
        if desired == self.extras_timer {
            return;
        }
        self.extras_timer = desired;
        match desired {
            Some(ms) => overlay.set_timer(TIMER_EXTRAS, ms),
            None => overlay.clear_timer(TIMER_EXTRAS),
        }
    }

    /// Recoge los avisos de recordatorio y el cambio de ciudad de Varios; guarda la
    /// configuración si el usuario fijó o limpió la ciudad manual. Devuelve si hubo
    /// algún aviso (para repintar la isla).
    fn sync_extras(&mut self, overlay: &Overlay) -> bool {
        let Some(Module::Extras(panel)) = self.module_mut(TabId::Extras) else {
            return false;
        };
        let alerts = panel.take_alerts();
        let sound = panel.take_alert_sound();
        let change = panel.take_config_change();
        if let Some(extras) = change
            && self.config.current().extras != extras
        {
            let mut config = self.config.current().clone();
            config.extras = extras;
            match self.config.set(config) {
                Ok(()) => self.config_mtime = mtime(self.config.path()),
                Err(error) => logging::warn(&format!("no se pudo guardar Varios: {error}")),
            }
        }
        let alerted = !alerts.is_empty();
        if let Some(text) = alerts.into_iter().last() {
            self.toast = Some(Toast {
                text,
                until: Instant::now() + Duration::from_millis(TOAST_MS),
            });
        }
        if sound || alerted {
            alert_beep();
        }
        self.arm_extras_timer(overlay);
        alerted
    }

    /// Revisa los recordatorios de Calendario y muestra un aviso en la isla por cada nuevo.
    fn check_reminders(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let path = self.paths.module_file("calendar");
        let events: Vec<dux_calendar::CalendarEvent> = match self.module_mut(TabId::Calendar) {
            Some(Module::Calendar(panel)) => panel.store().list().into_iter().cloned().collect(),
            _ => CalendarStore::open(&path)
                .list()
                .into_iter()
                .cloned()
                .collect(),
        };
        let now_ms = unix_now_ms();
        let reminders = upcoming_reminders(
            &events,
            now_ms - REMIND_SLACK_MS,
            now_ms + i64::from(REMIND_POLL_MS) + REMIND_SLACK_MS,
        );
        if let Some(text) = collect_reminder_toasts(&mut self.reminded, &reminders, now_ms) {
            self.toast = Some(Toast {
                text,
                until: Instant::now() + Duration::from_millis(TOAST_MS),
            });
            self.render(overlay)?;
        }
        Ok(())
    }

    fn drain_task_events(&mut self) -> Vec<TaskEvent> {
        let events: Vec<TaskEvent> = {
            let mut queue = self
                .task_events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            std::mem::take(&mut *queue)
        };
        let at_ms = unix_now_ms();
        for event in &events {
            let (label, title) = match event {
                TaskEvent::Finished { id, .. } => {
                    (Some("island.tasks.finished"), self.task_title(*id))
                }
                TaskEvent::Failed { id, .. } => (Some("island.tasks.failed"), self.task_title(*id)),
                TaskEvent::Cancelled { id } => {
                    (Some("island.tasks.cancelled"), self.task_title(*id))
                }
                TaskEvent::Started { .. } | TaskEvent::Progress { .. } => (None, String::new()),
            };
            // Historial de la sesión para la sección Recientes de Tareas.
            if let Some(item) = recent_from_event(event, &title, at_ms) {
                push_recent(&mut self.recent, item);
            }
            if let Some(key) = label {
                self.toast = Some(Toast {
                    text: format!("{}: {}", i18n::t(key), title),
                    until: Instant::now() + Duration::from_millis(TOAST_MS),
                });
            }
        }
        events
    }

    /// Periodo del temporizador del modulo visible, si necesita ticks.
    fn module_timer_ms(&self) -> Option<u32> {
        if !self.expanded {
            return None;
        }
        match self.active {
            TabId::Home | TabId::Running => None,
            TabId::Performance => match self.perf_section {
                PerfSection::Overview => self
                    .active_module()
                    .is_some_and(|module| module.wants_ticks())
                    .then_some(MODULE_TICK_MS),
                PerfSection::Storage => self
                    .storage
                    .as_ref()
                    .is_some_and(|panel| panel.wants_ticks())
                    .then_some(MODULE_TICK_MS),
                PerfSection::Processes => self
                    .taskmanager
                    .as_ref()
                    .is_some_and(|panel| panel.wants_ticks())
                    .then_some(MODULE_TICK_MS),
            },
            // Varios lleva su propio timer global (TIMER_EXTRAS) aunque la isla este cerrada.
            TabId::Extras => None,
            _ => {
                let is_tools = self.active == TabId::Tools;
                self.active_module().and_then(|module| {
                    module_tick_ms(module.is_music(), is_tools, module.wants_ticks())
                })
            }
        }
    }

    fn arm_module_timer(&mut self, overlay: &Overlay) {
        let desired = self.module_timer_ms();
        if desired == self.module_timer {
            return;
        }
        self.module_timer = desired;
        match desired {
            Some(ms) => overlay.set_timer(TIMER_MODULE, ms),
            None => overlay.clear_timer(TIMER_MODULE),
        }
    }

    /// Avanza el panel visible si pide ticks; devuelve si hay que repintar.
    fn tick_active_module(&mut self) -> bool {
        if !self.expanded {
            return false;
        }
        match self.active {
            TabId::Home | TabId::Running => false,
            TabId::Performance => match self.perf_section {
                PerfSection::Overview => {
                    self.module_mut(TabId::Performance).is_some_and(|module| {
                        if module.wants_ticks() {
                            module.tick();
                            true
                        } else {
                            false
                        }
                    })
                }
                PerfSection::Storage => self.storage.as_mut().is_some_and(|panel| {
                    if panel.wants_ticks() {
                        panel.tick();
                        true
                    } else {
                        false
                    }
                }),
                PerfSection::Processes => self.taskmanager.as_mut().is_some_and(|panel| {
                    if panel.wants_ticks() {
                        panel.tick();
                        true
                    } else {
                        false
                    }
                }),
            },
            _ => self.module_mut(self.active).is_some_and(|module| {
                if module.wants_ticks() {
                    module.tick();
                    true
                } else {
                    false
                }
            }),
        }
    }

    fn task_title(&self, id: TaskId) -> String {
        self.tasks
            .snapshot(id)
            .map(|task| task.title)
            .unwrap_or_default()
    }

    /// Lanza una tarea de demostración que avanza en la isla (`--demo-task`).
    fn spawn_demo(&self) {
        let title = i18n::t("island.demo.title");
        self.tasks.spawn("demo", title, |ctx| {
            for step in 1..=DEMO_STEPS {
                if ctx.is_cancelled() {
                    return Err("cancelada".into());
                }
                ctx.progress(
                    step as f32 / DEMO_STEPS as f32,
                    &format!("{step}/{DEMO_STEPS}"),
                );
                thread::sleep(Duration::from_millis(200));
            }
            Ok(Some(i18n::t("island.tasks.finished")))
        });
    }
}

fn taskmanager_action(action: dux_taskmanager::PanelAction) -> ModuleAction {
    match action {
        dux_taskmanager::PanelAction::Copy(text) => ModuleAction::Copy(text),
        dux_taskmanager::PanelAction::Open(target) => ModuleAction::Open(target),
    }
}

/// Sección de Ajustes a la que apunta un enlace `settings:<clave>` o `setting:<clave>`.
fn settings_nav_target(rest: &str) -> Option<&'static str> {
    match rest {
        "island" => Some(dux_settings::NAV_ISLAND),
        "home" => Some(dux_settings::NAV_HOME),
        "hotkeys" => Some(dux_settings::NAV_HOTKEYS),
        "tabs" => Some(dux_settings::NAV_TABS),
        "extras" => Some(dux_settings::NAV_EXTRAS),
        "general" => Some(dux_settings::NAV_GENERAL),
        "screentime" => Some(dux_settings::NAV_SCREENTIME),
        "about" => Some(dux_settings::NAV_ABOUT),
        _ => None,
    }
}

/// Proveedores de la busqueda unificada.
fn build_search_service(registry: &ToolRegistry) -> SearchService {
    let mut service = SearchService::new();
    service.register(Box::new(SettingsProvider::new(vec![
        SettingEntry::new("general", "settings.general", "settings:general"),
        SettingEntry::new("island", "settings.island", "settings:island"),
        SettingEntry::new("home", "settings.home", "settings:home"),
        SettingEntry::new("hotkeys", "settings.hotkeys", "settings:hotkeys"),
        SettingEntry::new("tabs", "settings.tabs", "settings:tabs"),
        SettingEntry::new("extras", "settings.extras", "settings:extras"),
        SettingEntry::new("taskmanager", "taskmanager.title", "taskmanager:"),
    ])));
    let tools: Vec<ToolEntry> = registry
        .descriptors()
        .into_iter()
        .map(|descriptor| {
            ToolEntry::new(
                descriptor.id,
                descriptor.name_key,
                descriptor.description_key,
            )
        })
        .collect();
    service.register(Box::new(ToolNameProvider::new(tools)));
    service.register_indexed(AppsProvider::new());
    service.register_indexed(FilesProvider::new(user_search_roots()));
    service.register(Box::new(WebProvider::new()));
    service
}

/// Carpetas personales que existen y se incluyen en la busqueda de archivos.
fn user_search_roots() -> Vec<PathBuf> {
    let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    let mut roots = Vec::new();
    for folder in [
        "Documents",
        "Documentos",
        "Downloads",
        "Descargas",
        "Desktop",
        "Escritorio",
    ] {
        let path = profile.join(folder);
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    }
    roots
}

/// Carpeta de descargas: la configurada, la del perfil si existe o una propia bajo el perfil.
/// Config corregida si el ajuste "Iniciar con Windows" no coincide con el registro real
/// (por ejemplo, tras pasar por el instalador o cambiarlo desde Windows).
fn synced_start_with_windows(config: &AppConfig, real: bool) -> Option<AppConfig> {
    if config.general.start_with_windows == real {
        return None;
    }
    let mut next = config.clone();
    next.general.start_with_windows = real;
    Some(next)
}

fn downloads_dir(paths: &Paths, config: &AppConfig) -> PathBuf {
    if let Some(directory) = &config.downloads.directory {
        return directory.clone();
    }
    if let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in ["Downloads", "Descargas"] {
            let candidate = profile.join(name);
            if candidate.is_dir() {
                return candidate;
            }
        }
        return profile.join("Descargas");
    }
    paths.data_dir().join("Descargas")
}

/// Clave i18n del titulo visible de una pestana.
fn tab_title_key(tab: TabId) -> &'static str {
    match tab {
        TabId::Home => "island.tabs.home",
        TabId::Running => "island.tasks.title",
        TabId::Tools => "tools.panel.title",
        TabId::Notes => "notes.title",
        TabId::Calendar => "calendar.title",
        TabId::Search => "search.title",
        TabId::Music => "music.title",
        TabId::Performance => "performance.title",
        TabId::Downloads => "downloads.title",
        TabId::ScreenTime => "screentime.title",
        TabId::Ports => "island.tabs.ports",
        TabId::Extras => "island.tabs.extras",
    }
}

fn tab_title(tab: TabId) -> String {
    i18n::t(tab_title_key(tab))
}

/// Indice de la pestana en la fila de [`TABS`] y en el vector perezoso de modulos.
fn tab_index(tab: TabId) -> Option<usize> {
    TABS.iter().position(|candidate| *candidate == tab)
}

/// Anclaje de la superposicion de Rendimiento al HUD de plataforma.
fn hud_anchor(anchor: OverlayAnchor) -> Anchor {
    match anchor {
        OverlayAnchor::TopCenter => Anchor::TopCenter,
        OverlayAnchor::TopRight => Anchor::TopRight,
        OverlayAnchor::BottomRight => Anchor::BottomRight,
        OverlayAnchor::BottomLeft => Anchor::BottomLeft,
    }
}

/// Nombre de pestana aceptado por `--tab` (diagnostico).
fn parse_tab(name: &str) -> Option<TabId> {
    match name.trim().to_ascii_lowercase().as_str() {
        "home" | "inicio" => Some(TabId::Home),
        "running" | "tasks" | "tareas" => Some(TabId::Running),
        "tools" | "herramientas" => Some(TabId::Tools),
        "notes" | "notas" => Some(TabId::Notes),
        "calendar" | "calendario" => Some(TabId::Calendar),
        "search" | "buscar" => Some(TabId::Search),
        "music" | "musica" => Some(TabId::Music),
        "performance" | "rendimiento" => Some(TabId::Performance),
        "downloads" | "descargas" => Some(TabId::Downloads),
        "screentime" | "tiempo" => Some(TabId::ScreenTime),
        "ports" | "puertos" => Some(TabId::Ports),
        _ => None,
    }
}

fn task_items(tasks: &TaskManager) -> Vec<TaskItem> {
    let mut items: Vec<TaskItem> = tasks
        .active()
        .into_iter()
        .map(|task| TaskItem {
            id: task.id.0,
            title: task.title,
            fraction: task.fraction,
            message: task.message,
        })
        .collect();
    // La tarea más reciente va primero: es la que resume la pill cerrada.
    items.reverse();
    items
}

/// Valor fijo para un indicador sin dato.
const SUMMARY_DASH: &str = "—";
/// Nombres largos de los días de la semana (0 = lunes) como respaldo en español.
const WEEKDAYS_LONG: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];
/// Nombres largos de los meses (1 = enero) como respaldo en español.
const MONTHS_LONG: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// Combinación que debe estar registrada como atajo global: `None` si está desactivado.
fn hotkey_shortcut_for(hotkeys: &HotkeysConfig) -> Option<HotkeyShortcut> {
    hotkeys
        .global_open
        .then(|| effective_open_shortcut(hotkeys))
}

/// Modificadores (con `MOD_NOREPEAT`) y tecla virtual para `RegisterHotKey`.
fn hotkey_registration(shortcut: HotkeyShortcut) -> (u32, u32) {
    (shortcut.register_modifiers(), shortcut.vk)
}

/// Bloques de Inicio que se muestran y refrescan con la configuración vigente: los
/// desactivados en Ajustes y los que dependen de un ajuste apagado no cuentan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct HomeBlocks {
    summary: bool,
    weather: bool,
    events: bool,
    tasks: bool,
}

/// Bloques efectivos de Inicio: Clima exige Varios, Próximos eventos Calendario y
/// Tareas la pestaña Tareas (Apartados).
fn home_blocks(config: &AppConfig) -> HomeBlocks {
    let disabled = |key: &str| config.tabs.disabled.iter().any(|item| item == key);
    HomeBlocks {
        summary: config.home.show_summary,
        weather: config.home.show_weather && config.extras.weather_enabled,
        events: config.home.show_events && !disabled("calendar"),
        tasks: config.home.show_tasks && !disabled("running"),
    }
}

/// Cadencia de `TIMER_HOME`: 1 s si el resumen se muestrea, el TTL de los eventos si
/// solo hay eventos que releer, y `None` si no hay nada que refrescar. Solo con Inicio
/// abierto y visible.
fn home_timer_ms(visible_home: bool, blocks: HomeBlocks) -> Option<u32> {
    if !visible_home {
        return None;
    }
    if blocks.summary {
        Some(HOME_REFRESH_MS)
    } else if blocks.events {
        Some(HOME_EVENTS_TTL_MS as u32)
    } else {
        None
    }
}

/// Saludo de Inicio con el nombre opcional: «Buenas tardes» o «Buenas tardes, Juan».
fn greeting_with_name(greeting: &str, name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        greeting.to_string()
    } else {
        format!("{greeting}, {name}")
    }
}

/// Clave i18n del saludo según la hora local (0..=23).
fn greeting_key(hour: u32) -> &'static str {
    match hour % 24 {
        6..=11 => "island.home.morning",
        12..=19 => "island.home.afternoon",
        _ => "island.home.evening",
    }
}

/// Saludo traducido según la hora local.
fn greeting_text(hour: u32) -> String {
    match greeting_key(hour) {
        "island.home.morning" => text_or("island.home.morning", "Buenos días"),
        "island.home.afternoon" => text_or("island.home.afternoon", "Buenas tardes"),
        _ => text_or("island.home.evening", "Buenas noches"),
    }
}

/// Fecha larga de Inicio: "viernes, 26 de diciembre" (`weekday_index` 0 = lunes).
fn long_date_text(weekday_index: usize, day: u32, month: u32) -> String {
    let weekday_index = weekday_index % 7;
    let weekday = text_or(
        &format!("date.weekday.long.{weekday_index}"),
        WEEKDAYS_LONG[weekday_index],
    );
    let month_index = ((month.max(1) - 1) % 12) as usize;
    let month_name = text_or(
        &format!("date.month.long.{}", month_index + 1),
        MONTHS_LONG[month_index],
    );
    let pattern = text_or("island.home.date_format", "{weekday}, {day} de {month}");
    pattern
        .replace("{weekday}", &weekday)
        .replace("{month}", &month_name)
        .replace("{day}", &day.to_string())
}

/// Fecha larga de hoy en hora local.
fn long_date_now() -> String {
    let now = chrono::Local::now();
    long_date_text(
        now.weekday().num_days_from_monday() as usize,
        now.day(),
        now.month(),
    )
}

/// Porcentaje entero de un indicador ("24%") o "—" si no hay dato.
fn format_summary_percent(value: Option<f32>) -> String {
    match value.filter(|value| value.is_finite()) {
        Some(value) => format!("{}%", value.round().clamp(0.0, 100.0) as i32),
        None => SUMMARY_DASH.to_string(),
    }
}

/// Velocidad de red o disco legible: "512 KB/s", "1.2 MB/s", "123 MB/s" o "—" sin dato.
fn format_summary_speed(mbps: Option<f32>) -> String {
    let Some(value) = mbps.filter(|value| value.is_finite()) else {
        return SUMMARY_DASH.to_string();
    };
    let value = value.max(0.0);
    if value < 1.0 {
        format!("{} KB/s", (value * 1024.0).round() as i64)
    } else if value < 100.0 {
        let text = format!("{value:.1}");
        let text = text.strip_suffix(".0").unwrap_or(&text);
        format!("{text} MB/s")
    } else {
        format!("{} MB/s", value.round() as i64)
    }
}

/// Construye los cinco indicadores de Inicio (CPU, memoria, disco, red y GPU) a partir
/// del resumen; sin datos cada uno muestra "—".
fn home_summary_tiles(summary: Option<&MetricsSummary>) -> Vec<SummaryTile> {
    let empty = MetricsSummary::default();
    let summary = summary.unwrap_or(&empty);
    let percent_tile =
        |label_key: &str, fallback: &str, value: Option<f32>, note: Option<String>| {
            let finite = value.filter(|value| value.is_finite());
            SummaryTile {
                label: text_or(label_key, fallback),
                value: TileValue::Percent {
                    text: format_summary_percent(finite),
                    fraction: finite.map(|value| (value / 100.0).clamp(0.0, 1.0)),
                    note,
                    missing: finite.is_none(),
                },
            }
        };
    let cpu = percent_tile("island.home.metric.cpu", "CPU", summary.cpu, None);
    let memory = percent_tile(
        "island.home.metric.memory",
        "Memoria",
        summary.ram,
        summary
            .ram_detail
            .clone()
            .filter(|text| !text.trim().is_empty()),
    );
    let disk = match summary.disk.filter(|value| value.is_finite()) {
        Some(value) => percent_tile("island.home.metric.disk", "Disco", Some(value), None),
        None => {
            // Sin porcentaje de uso se muestra la E/S total (lectura + escritura).
            let read = summary.disk_read.filter(|value| value.is_finite());
            let write = summary.disk_write.filter(|value| value.is_finite());
            let total = match (read, write) {
                (None, None) => None,
                (read, write) => Some(read.unwrap_or(0.0) + write.unwrap_or(0.0)),
            };
            SummaryTile {
                label: text_or("island.home.metric.disk", "Disco"),
                value: match total {
                    Some(total) => TileValue::Rate {
                        text: format_summary_speed(Some(total)),
                        missing: false,
                    },
                    None => TileValue::Rate {
                        text: SUMMARY_DASH.to_string(),
                        missing: true,
                    },
                },
            }
        }
    };
    let network = SummaryTile {
        label: text_or("island.home.metric.network", "Red"),
        value: TileValue::Net {
            down: summary
                .net_down
                .filter(|value| value.is_finite())
                .map(|value| format_summary_speed(Some(value))),
            up: summary
                .net_up
                .filter(|value| value.is_finite())
                .map(|value| format_summary_speed(Some(value))),
        },
    };
    let gpu = percent_tile("island.home.metric.gpu", "GPU", summary.gpu, None);
    vec![cpu, memory, disk, network, gpu]
}

/// Selecciona los próximos eventos desde `now_ms`: incluye recurrencias, descarta los que
/// ya empezaron (o quedan fuera de 30 días), ordena por inicio y guarda hasta 3.
fn upcoming_events(events: &[CalendarEvent], now_ms: i64) -> Vec<UpcomingEvent> {
    let occurrences = expand_range(
        events,
        now_ms,
        now_ms.saturating_add(HOME_EVENTS_HORIZON_MS),
    );
    let mut upcoming: Vec<UpcomingEvent> = occurrences
        .into_iter()
        .filter(|occurrence| occurrence.start >= now_ms)
        .filter_map(|occurrence| {
            let event = events
                .iter()
                .find(|event| event.id == occurrence.event_id)?;
            Some(UpcomingEvent {
                title: event.title.clone(),
                start_ms: occurrence.start,
                all_day: occurrence.all_day,
            })
        })
        .collect();
    upcoming.sort_by(|a, b| {
        a.start_ms
            .cmp(&b.start_ms)
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.all_day.cmp(&b.all_day))
    });
    upcoming.truncate(HOME_EVENTS_MAX);
    upcoming
}

/// Etiqueta relativa de un evento: "Hoy 18:00", "Mañana 09:30", "lun 10:00" (o con
/// "6:00 PM" en formato de 12 h); en eventos de día completo solo "Hoy", "Mañana" o el
/// día de la semana.
fn event_when_label(start_ms: i64, now_ms: i64, all_day: bool, clock: ClockFormat) -> String {
    let Some(start) = chrono::Local.timestamp_millis_opt(start_ms).single() else {
        return String::new();
    };
    let Some(now) = chrono::Local.timestamp_millis_opt(now_ms).single() else {
        return String::new();
    };
    let days = (start.date_naive() - now.date_naive()).num_days();
    let day_name = match days {
        0 => text_or("island.home.today", "Hoy"),
        1 => text_or("island.home.tomorrow", "Mañana"),
        _ => i18n::t(&format!(
            "date.weekday.{}",
            start.weekday().num_days_from_monday()
        )),
    };
    if all_day {
        day_name
    } else {
        format!("{day_name} {}", clock.format(start.hour(), start.minute()))
    }
}

/// Clima compacto a partir de los datos ya cargados por Varios (sin red).
fn weather_item_from(panel: &ExtrasPanel) -> Option<WeatherItem> {
    if !panel.weather_enabled() {
        return None;
    }
    weather_item_from_data(panel.weather_data()?)
}

/// Convierte los datos del clima en la tarjeta compacta de Inicio; `None` si no son válidos.
fn weather_item_from_data(data: &WeatherData) -> Option<WeatherItem> {
    if !data.temp_c.is_finite() {
        return None;
    }
    let rounded = data.temp_c.round();
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let city = data.city.trim();
    let city = if city.is_empty() {
        text_or("extras.weather.auto_location", "Ubicación automática")
    } else {
        city.to_string()
    };
    Some(WeatherItem {
        temp: format!("{rounded:.0}°"),
        city,
        condition: WeatherCondition::from_code(data.code).label(),
    })
}

/// Hora local corta "HH:MM" de una marca Unix en milisegundos.
fn clock_hhmm(at_ms: i64) -> String {
    match chrono::Local.timestamp_millis_opt(at_ms).single() {
        Some(time) => format!("{:02}:{:02}", time.hour(), time.minute()),
        None => String::new(),
    }
}

/// Ficha de Recientes a partir de un evento de tarea; `None` si no es terminal.
fn recent_from_event(event: &TaskEvent, title: &str, at_ms: i64) -> Option<RecentItem> {
    let (status, detail) = match event {
        TaskEvent::Finished { summary, .. } => {
            let detail = summary
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| text_or("island.tasks.state.finished", "Completada"));
            (RecentStatus::Finished, detail)
        }
        TaskEvent::Failed { error, .. } => {
            let detail = if error.trim().is_empty() {
                text_or("island.tasks.state.failed", "Fallida")
            } else {
                error.trim().to_string()
            };
            (RecentStatus::Failed, detail)
        }
        TaskEvent::Cancelled { .. } => (
            RecentStatus::Cancelled,
            text_or("island.tasks.state.cancelled", "Cancelada"),
        ),
        TaskEvent::Started { .. } | TaskEvent::Progress { .. } => return None,
    };
    Some(RecentItem {
        id: event.id().0,
        title: title.to_string(),
        status,
        time: clock_hhmm(at_ms),
        detail: Some(detail),
    })
}

/// Guarda un trabajo reciente al principio y recorta al tope `RECENT_MAX`.
fn push_recent(queue: &mut VecDeque<RecentItem>, item: RecentItem) {
    queue.push_front(item);
    while queue.len() > RECENT_MAX {
        queue.pop_back();
    }
}

/// Tamaño del área de contenido de una pestaña a partir de su forma.
fn content_size_for(tab: TabId) -> (f32, f32) {
    let shape = Shape::for_tab(tab);
    (
        (shape.width - pill::CONTENT_X * 2.0).max(0.0),
        (shape.height - pill::CONTENT_Y - 10.0).max(0.0),
    )
}

/// Nuevo desplazamiento de la lista de Tareas tras una tecla de navegación; `None` si la
/// tecla no aplica o el desplazamiento no cambia ( up/down: un paso; RePág/AvPág: una
/// página; Inicio/Fin: extremos).
fn running_scroll_after(scroll: f32, vk: u32, layout: &pill::RunningLayout) -> Option<f32> {
    let current = if scroll.is_finite() {
        scroll.clamp(0.0, layout.max_scroll)
    } else {
        0.0
    };
    let page = (layout.viewport_h - pill::RUNNING_SCROLL_STEP).max(pill::RUNNING_SCROLL_STEP);
    let target = match vk {
        VK_UP => current - pill::RUNNING_SCROLL_STEP,
        VK_DOWN => current + pill::RUNNING_SCROLL_STEP,
        VK_PRIOR => current - page,
        VK_NEXT => current + page,
        VK_HOME => 0.0,
        VK_END => layout.max_scroll,
        _ => return None,
    };
    let next = target.clamp(0.0, layout.max_scroll);
    ((next - current).abs() > f32::EPSILON).then_some(next)
}

/// Textos ya traducidos de Inicio y Tareas, agrupados para construir `Texts` una vez.
struct HomeTexts {
    home: String,
    tasks: String,
    no_tasks: String,
    all_done_hint: String,
    view_tasks: String,
    cancel_all: String,
    active_tasks: String,
    running_now: String,
    recent: String,
    clear: String,
    all_done: String,
    go_search: String,
    go_tools: String,
    summary: String,
    events: String,
    no_events: String,
    running_hint: String,
    empty_title: String,
    empty_hint: String,
    open_settings: String,
}

impl HomeTexts {
    fn load(active_count: usize) -> Self {
        let no_tasks = i18n::t("island.tasks.empty");
        let active_tasks = match active_count {
            0 => no_tasks.clone(),
            1 => i18n::t("island.tasks.active_one"),
            count => i18n::t("island.tasks.active").replace("{n}", &count.to_string()),
        };
        let running_now = text_or("island.tasks.running", "{n} en curso")
            .replace("{n}", &active_count.to_string());
        Self {
            home: i18n::t("island.tabs.home"),
            tasks: i18n::t("island.tasks.title"),
            no_tasks,
            all_done_hint: text_or("island.home.all_done_hint", "Nada pendiente ahora mismo"),
            view_tasks: i18n::t("island.tasks.view"),
            cancel_all: i18n::t("island.tasks.cancel_all"),
            active_tasks,
            running_now,
            recent: text_or("island.tasks.recent", "Recientes"),
            clear: text_or("island.tasks.clear_recent", "Limpiar"),
            all_done: text_or("island.home.all_done", "Todo al día"),
            go_search: text_or("island.home.go_search", "Buscar"),
            go_tools: text_or("island.home.go_tools", "Herramientas"),
            summary: text_or("island.home.summary", "Resumen del sistema"),
            events: text_or("island.home.events", "Próximos eventos"),
            no_events: text_or("island.home.no_events", "Sin eventos próximos"),
            running_hint: text_or(
                "island.tasks.empty_hint",
                "Las descargas y conversiones aparecen aquí mientras se ejecutan",
            ),
            empty_title: text_or("island.home.empty_title", "Sin bloques en Inicio"),
            empty_hint: text_or("island.home.empty_hint", "Actívalos en Ajustes."),
            open_settings: text_or("island.home.open_settings", "Abrir Ajustes"),
        }
    }

    fn texts(&self) -> Texts<'_> {
        Texts {
            home: &self.home,
            tasks: &self.tasks,
            no_tasks: &self.no_tasks,
            all_done_hint: &self.all_done_hint,
            view_tasks: &self.view_tasks,
            cancel_all: &self.cancel_all,
            active_tasks: &self.active_tasks,
            running_now: &self.running_now,
            recent: &self.recent,
            clear: &self.clear,
            all_done: &self.all_done,
            go_search: &self.go_search,
            go_tools: &self.go_tools,
            summary: &self.summary,
            events: &self.events,
            no_events: &self.no_events,
            running_hint: &self.running_hint,
            empty_title: &self.empty_title,
            empty_hint: &self.empty_hint,
            open_settings: &self.open_settings,
        }
    }
}

fn menu_entries() -> Vec<MenuEntry> {
    vec![
        MenuEntry::item(CMD_SETTINGS, i18n::t("menu.settings"), false),
        MenuEntry::separator(),
        MenuEntry::item(CMD_QUIT, i18n::t("menu.quit"), false),
    ]
}

fn theme_now() -> Theme {
    Theme::for_system(appearance::system_uses_light_theme())
}

fn phase_now() -> f32 {
    let millis = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0);
    (millis % PULSE_PERIOD_MS) as f32 / PULSE_PERIOD_MS as f32
}

fn band_half_px(scale: f32) -> i32 {
    (BAND_HALF_DIP * scale).round() as i32
}

fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Poda avisos antiguos, marca los nuevos como avisados y devuelve el texto del
/// último pendiente (si caen varios en el mismo tick, prevalece el más tardío).
fn collect_reminder_toasts(
    reminded: &mut HashSet<(String, i64)>,
    reminders: &[CalendarReminder],
    now_ms: i64,
) -> Option<String> {
    reminded.retain(|(_, at_ms)| *at_ms >= now_ms.saturating_sub(REMIND_KEEP_MS));
    let mut toast = None;
    for reminder in reminders {
        let key = (reminder.event_id.clone(), reminder.at_ms);
        if reminded.insert(key) {
            toast = Some(format!(
                "{}: {}",
                i18n::t("calendar.reminder.toast"),
                reminder.title
            ));
        }
    }
    toast
}

fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn current_clock(format: ClockFormat) -> String {
    let now = chrono::Local::now();
    format.format(now.hour(), now.minute())
}

/// Fecha corta para la pill cerrada, por ejemplo "lun 24 dic".
fn date_text() -> String {
    let now = chrono::Local::now();
    let weekday = i18n::t(&format!(
        "date.weekday.{}",
        now.weekday().num_days_from_monday()
    ));
    let month = i18n::t(&format!("date.month.{}", now.month()));
    format!("{weekday} {} {month}", now.day())
}

/// Milisegundos hasta el próximo cambio de minuto, con un margen para no despertar antes de tiempo.
fn ms_to_next_minute() -> u32 {
    let now = chrono::Local::now();
    let remaining = (60 - now.second() as i64) * 1000 - now.timestamp_subsec_millis() as i64;
    (remaining.clamp(1, 60_000) as u32).saturating_add(25)
}

fn run(smoke: bool, demo: bool, initial_tab: Option<TabId>) -> AnyResult<u8> {
    startup::enable_dpi_awareness().map_err(|e| format!("DPI awareness: {e}"))?;

    // Si ya hay otra instancia, esta sale sin ruido con código 0.
    let Some(_instance) =
        startup::SingleInstance::acquire().map_err(|e| format!("instancia única: {e}"))?
    else {
        if smoke {
            eprintln!("dux: ya hay otra instancia en ejecución");
        }
        return Ok(0);
    };

    let paths = Paths::from_env();
    logging::init(&paths);
    logging::info("DUX iniciando");

    if smoke {
        eprintln!(
            "dux: build {} (Windows 11: {})",
            winver::build(),
            winver::is_win11()
        );
    }

    let config_path = paths.config_file();
    let mut config = ConfigStore::open(&config_path);
    if !config_path.exists() {
        // Primera ejecución: deja config.toml en disco para poder ajustarlo.
        if let Err(error) = config.set(config.current().clone()) {
            logging::warn(&format!("no se pudo crear config.toml: {error}"));
        }
    }
    if let Some(error) = config.last_error() {
        logging::warn(&format!("config.toml inválido al iniciar: {error}"));
    }
    // El registro es la fuente de verdad de "Iniciar con Windows": el instalador o el
    // propio usuario pueden haberlo cambiado sin pasar por Ajustes.
    if let Some(next) =
        synced_start_with_windows(config.current(), appearance::start_with_windows())
        && let Err(error) = config.set(next)
    {
        logging::warn(&format!(
            "no se pudo sincronizar el inicio con Windows: {error}"
        ));
    }
    let config_mtime = mtime(&config_path);
    i18n::set_language(&config.current().general.language);

    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let mut overlay = Overlay::create().map_err(|e| format!("ventana overlay: {e}"))?;
    // Ventana de la isla con un viewport fijo de la cota máxima: la superficie se reserva
    // una sola vez y los morphs solo cambian la región visible, sin recrear superficies ni
    // redimensionar la ventana (nada de fotogramas en blanco ni saltos de posición).
    if let Err(error) =
        overlay.set_viewport(pill::MAX_WIDTH_DIP, pill::MAX_HEIGHT_DIP + TOP_MARGIN_DIP)
    {
        logging::warn(&format!(
            "no se pudo preparar el viewport de la isla: {error}"
        ));
    }

    // Las tareas corren en hilos propios; este hilo solo despierta a la UI cuando hay eventos.
    let (tasks, receiver) = TaskManager::new();
    let task_events: Arc<Mutex<Vec<TaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let queue = Arc::clone(&task_events);
        let waker = overlay.waker();
        let _ = thread::Builder::new()
            .name("dux-tasks-pump".into())
            .spawn(move || {
                while let Ok(event) = receiver.recv() {
                    if let Ok(mut events) = queue.lock() {
                        events.push(event);
                    }
                    waker.wake_tasks();
                }
            });
    }

    let mut tray = Tray::new(overlay.hwnd());
    tray.set_visible(config.current().general.show_tray_icon);
    let tools_registry = Arc::new(ToolRegistry::with_builtin());
    let screentime_enabled = config.current().screentime.enabled;
    let screentime = Arc::new(ScreenTimeService::new(
        paths.module_file("screentime"),
        screentime_enabled,
    ));
    screentime.set_hidden_apps(config.current().screentime.hidden_apps.clone());
    screentime.start();
    let home_summary_on = home_blocks(config.current()).summary;
    let mut app = App::new(
        theme_now(),
        overlay.device(),
        config,
        config_mtime,
        tray,
        tasks,
        task_events,
        smoke,
        overlay.scale(),
        paths.clone(),
        tools_registry,
        Arc::clone(&screentime),
    );
    app.home_worker = Some(start_home_worker(overlay.waker()));
    if home_summary_on {
        app.sample_home();
    }
    if demo {
        app.spawn_demo();
    }
    // Varios se crea desde el arranque para que cronometro, recordatorios y apagado
    // sigan corriendo aunque la isla este cerrada o en otra pestana.
    app.ensure_extras(&mut overlay);
    app.apply_hotkeys(&overlay);
    if let Some(tab) = initial_tab {
        // Diagnostico (`--tab`): abre la isla directamente en la pestana indicada.
        app.active = tab;
        app.expanded = true;
        app.shape = Shape::for_tab(tab);
    }

    let mut failed = false;
    let code = overlay.run(|overlay, event| {
        if let Err(err) = app.on_event(overlay, event) {
            eprintln!("dux: {err}");
            logging::error(&format!("error en la isla: {err}"));
            failed = true;
            overlay.close();
        }
    });
    app.settings = None;
    app.taskmanager = None;
    app.hud = None;
    app.home_worker = None;
    app.tabs.clear();
    app.tools_task = None;
    app.tasks.cancel_all();
    let _ = app.tasks.wait_idle(Duration::from_millis(1200));
    // Espera a un trabajo de FPS en curso (si lo hay) y apaga la captura para no dejar sidecars.
    if let Some(handle) = app.fps_worker.take() {
        let _ = handle.join();
    }
    dux_sensors::stop_fps_capture();
    screentime.stop();
    logging::info(&format!("DUX cerrado (código {code})"));

    if failed {
        return Ok(1);
    }
    if smoke && code == 0 {
        eprintln!("dux: smoke ok");
    }
    Ok(code.clamp(0, 255) as u8)
}

fn variant(path: &Path, suffix: &str) -> PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("dux");
    let name = format!("{stem}{suffix}.png");
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(name),
        _ => PathBuf::from(name),
    }
}

/// `--snapshot <ruta.png> [--lang en]`: dibuja la isla fuera de pantalla (Inicio, Tareas,
/// Herramientas, Buscar, Puertos, pill, reducida y muescas) en el idioma indicado.
fn snapshot_to(path: &Path, lang: &str) -> AnyResult<()> {
    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let dwrite = dwrite_factory().map_err(|e| format!("DirectWrite: {e}"))?;
    i18n::set_language(lang);
    let theme = Theme::dark();
    let scale = 2.0;

    let home_texts = HomeTexts::load(2);
    let texts = home_texts.texts();
    // Los datos de ejemplo no salen de i18n: se traducen según el idioma de la captura.
    let en = lang == "en";
    let sample = [
        TaskItem {
            id: 1,
            title: if en {
                "Convert video"
            } else {
                "Convertir vídeo"
            }
            .into(),
            fraction: Some(0.62),
            message: Some(if en { "Processing" } else { "Procesando" }.into()),
        },
        TaskItem {
            id: 2,
            title: if en {
                "Download music"
            } else {
                "Descargar música"
            }
            .into(),
            fraction: None,
            message: None,
        },
    ];
    // Datos simulados de Inicio: resumen del sistema, clima, eventos y recientes.
    let summary = MetricsSummary {
        cpu: Some(24.0),
        ram: Some(63.0),
        ram_detail: Some("10.1 GB / 16 GB".into()),
        disk: Some(41.0),
        disk_read: Some(10.5),
        disk_write: Some(2.2),
        net_down: Some(1.2),
        net_up: Some(0.5),
        gpu: Some(18.0),
    };
    let summary_tiles = home_summary_tiles(Some(&summary));
    let weather = WeatherItem {
        temp: "23°".into(),
        city: "Miami".into(),
        condition: WeatherCondition::from_code(0).label(),
    };
    let events = [
        EventItem {
            title: if en {
                "Team meeting"
            } else {
                "Reunión de equipo"
            }
            .into(),
            when: if en { "Today 18:00" } else { "Hoy 18:00" }.into(),
        },
        EventItem {
            title: if en {
                "Dentist appointment"
            } else {
                "Cita con el dentista"
            }
            .into(),
            when: if en {
                "Tomorrow 09:30"
            } else {
                "Mañana 09:30"
            }
            .into(),
        },
    ];
    let recent = [
        RecentItem {
            id: 4,
            title: if en { "Compress PDF" } else { "Comprimir PDF" }.into(),
            status: RecentStatus::Finished,
            time: "16:32".into(),
            detail: Some(
                if en {
                    "Done: contract.pdf"
                } else {
                    "Listo: contrato.pdf"
                }
                .into(),
            ),
        },
        RecentItem {
            id: 3,
            title: if en {
                "Download music"
            } else {
                "Descargar música"
            }
            .into(),
            status: RecentStatus::Failed,
            time: "16:20".into(),
            detail: Some(
                if en {
                    "No connection to the server"
                } else {
                    "Sin conexión con el servidor"
                }
                .into(),
            ),
        },
        RecentItem {
            id: 2,
            title: if en { "Join videos" } else { "Unir vídeos" }.into(),
            status: RecentStatus::Cancelled,
            time: "16:05".into(),
            detail: Some(if en { "Cancelled" } else { "Cancelada" }.into()),
        },
    ];
    // Inicio con el nombre de ejemplo para que `--snapshot` muestre el saludo completo.
    let greeting = greeting_with_name(&greeting_text(15), "EDAKZIN");
    let long_date = long_date_text(4, 26, 12);
    let short_date = format!(
        "{} 26 {}",
        i18n::t("date.weekday.4"),
        i18n::t("date.month.12")
    );
    let save = |shape: Shape, content: Content, view: &View<'_>, file: &Path| -> AnyResult<()> {
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
        target
            .draw(|render_target| {
                dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                    pill::draw(painter, &theme, shape, content, view)
                })
            })
            .map_err(|e| format!("dibujo: {e}"))?;
        target
            .save_png(file)
            .map_err(|e| format!("PNG {}: {e}", file.display()))?;
        Ok(())
    };

    let home_view = View {
        clock: "16:37",
        date: &short_date,
        tab: Tab::Home,
        tasks: &sample,
        toast: None,
        phase: 0.4,
        bar_progress: None,
        texts,
        greeting: &greeting,
        long_date: &long_date,
        summary: &summary_tiles,
        weather: Some(&weather),
        events: &events,
        recent: &recent,
        running_scroll: 0.0,
        show_summary: true,
        show_weather: true,
        show_events: true,
        show_tasks: true,
    };
    let tasks_view = View {
        tab: Tab::Tasks,
        ..home_view
    };
    let pill_view = View {
        tasks: &[],
        toast: None,
        ..home_view
    };
    let slim_view = View {
        toast: None,
        ..pill_view
    };

    save(
        Shape::for_tab(TabId::Home),
        Content::Expanded,
        &home_view,
        path,
    )?;
    let tasks_path = variant(path, "-tasks");
    save(
        Shape::for_tab(TabId::Running),
        Content::Expanded,
        &tasks_view,
        &tasks_path,
    )?;
    let pill_path = variant(path, "-pill");
    save(Shape::COLLAPSED, Content::Collapsed, &pill_view, &pill_path)?;
    let slim_path = variant(path, "-slim");
    save(Shape::SLIM, Content::Slim, &slim_view, &slim_path)?;
    // Muesca de pantalla completa: con tarea activa (barra) y en reposo (punto).
    let notch_path = variant(path, "-notch");
    let notch_view = View {
        tasks: &sample,
        ..pill_view
    };
    save(Shape::NOTCH, Content::Notch, &notch_view, &notch_path)?;
    let notch_idle_path = variant(path, "-notch-idle");
    save(Shape::NOTCH, Content::Notch, &pill_view, &notch_idle_path)?;

    // Captura compuesta de una pestana embebida (Buscar) para comprobar el modo compacto.
    let search_path = variant(path, "-search");
    {
        let registry = ToolRegistry::with_builtin();
        let mut panel = SearchPanel::new(build_search_service(&registry));
        let shape = Shape::for_tab(TabId::Search);
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let accent_theme = theme.with_accent(TabId::Search.accent(theme.is_light));
        let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
        target
            .draw(|render_target| {
                dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                    let title = tab_title(TabId::Search);
                    let mut shell = ShellView::new(TabId::Search);
                    shell.title = &title;
                    shell.title_anim = 1.0;
                    let area = pill::draw_shell(painter, &theme, shape, &shell)?;
                    painter.push_clip(area);
                    let result = painter.with_translate(area.x, area.y, |painter| {
                        panel.draw_embedded(painter, &accent_theme, (area.w, area.h))
                    });
                    painter.pop_clip();
                    result
                })
            })
            .map_err(|e| format!("dibujo de busqueda: {e}"))?;
        target
            .save_png(&search_path)
            .map_err(|e| format!("PNG {}: {e}", search_path.display()))?;
    }

    // Captura compuesta de la pestana embebida de Puertos.
    let ports_path = variant(path, "-ports");
    {
        let mut panel = PortsPanel::new();
        let shape = Shape::for_tab(TabId::Ports);
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let accent_theme = theme.with_accent(TabId::Ports.accent(theme.is_light));
        let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
        target
            .draw(|render_target| {
                dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                    let title = tab_title(TabId::Ports);
                    let mut shell = ShellView::new(TabId::Ports);
                    shell.title = &title;
                    shell.title_anim = 1.0;
                    let area = pill::draw_shell(painter, &theme, shape, &shell)?;
                    painter.push_clip(area);
                    let result = painter.with_translate(area.x, area.y, |painter| {
                        panel.draw_embedded(painter, &accent_theme, (area.w, area.h))
                    });
                    painter.pop_clip();
                    result
                })
            })
            .map_err(|e| format!("dibujo de puertos: {e}"))?;
        target
            .save_png(&ports_path)
            .map_err(|e| format!("PNG {}: {e}", ports_path.display()))?;
    }

    // Captura compuesta de la pestana embebida de Herramientas.
    let tools_path = variant(path, "-tools");
    {
        let registry = ToolRegistry::with_builtin();
        let mut panel = ToolsPanel::new(
            &registry,
            Vec::new(),
            std::env::temp_dir().join("dux-snapshot-tools-recent.json"),
            None,
        );
        let shape = Shape::for_tab(TabId::Tools);
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let accent_theme = theme.with_accent(TabId::Tools.accent(theme.is_light));
        let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
        target
            .draw(|render_target| {
                dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                    let title = tab_title(TabId::Tools);
                    let mut shell = ShellView::new(TabId::Tools);
                    shell.title = &title;
                    shell.title_anim = 1.0;
                    let area = pill::draw_shell(painter, &theme, shape, &shell)?;
                    painter.push_clip(area);
                    let result = painter.with_translate(area.x, area.y, |painter| {
                        panel.draw_embedded(painter, &accent_theme, (area.w, area.h))
                    });
                    painter.pop_clip();
                    result
                })
            })
            .map_err(|e| format!("dibujo de herramientas: {e}"))?;
        target
            .save_png(&tools_path)
            .map_err(|e| format!("PNG {}: {e}", tools_path.display()))?;
    }

    // Dibuja un panel embebido dentro del marco de la isla (cabecera y contenido) y lo
    // guarda como PNG, igual que lo pinta la app en ese apartado.
    macro_rules! tab_snapshot {
        ($tab:expr, $panel:expr, $file:expr, $what:expr) => {{
            let shape = Shape::for_tab($tab);
            let width = (shape.width * scale).round() as u32;
            let height = (shape.height * scale).round() as u32;
            let accent_theme = theme.with_accent($tab.accent(theme.is_light));
            let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
            target
                .draw(|render_target| {
                    dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                        let title = tab_title($tab);
                        let mut shell = ShellView::new($tab);
                        shell.title = &title;
                        shell.title_anim = 1.0;
                        let area = pill::draw_shell(painter, &theme, shape, &shell)?;
                        painter.push_clip(area);
                        let result = painter.with_translate(area.x, area.y, |painter| {
                            $panel.draw_embedded(painter, &accent_theme, (area.w, area.h))
                        });
                        painter.pop_clip();
                        result
                    })
                })
                .map_err(|e| format!("dibujo de {}: {e}", $what))?;
            target
                .save_png(&$file)
                .map_err(|e| format!("PNG {}: {e}", $file.display()))?;
        }};
    }

    // Notas de ejemplo en un almacen temporal (nunca el del usuario).
    let notes_path = variant(path, "-notes");
    {
        let store_path = std::env::temp_dir().join("dux-snapshot-notes.json");
        let _ = std::fs::remove_file(&store_path);
        let mut store = NoteStore::open(&store_path);
        let examples: [(&str, &str); 3] = if en {
            [
                (
                    "Ideas for DUX",
                    "Island\n- Smoother animations\n- New widgets on Home\n- Meeting reminders",
                ),
                ("Grocery list", "Coffee, bread, fruit and milk"),
                (
                    "Monday meeting",
                    "Check the calendar and prepare the presentation",
                ),
            ]
        } else {
            [
                (
                    "Ideas para DUX",
                    "Isla\n- Animaciones más suaves\n- Nuevos widgets en Inicio\n- Recordatorios de reuniones",
                ),
                ("Lista de la compra", "Café, pan, fruta y leche"),
                (
                    "Reunión del lunes",
                    "Revisar el calendario y preparar la presentación",
                ),
            ]
        };
        // La lista ordena por edicion descendente: se guardan de la mas vieja a la mas nueva.
        let mut stamp = 1_766_000_000_000i64;
        for (title, body) in examples.into_iter().rev() {
            let _ = store.add(title, body, stamp);
            stamp += 3_600_000;
        }
        let mut panel = NotesPanel::new(store);
        panel.select(0);
        tab_snapshot!(TabId::Notes, panel, notes_path, "notas");
    }

    // Calendario de ejemplo con eventos relativos a hoy en un almacen temporal.
    let calendar_path = variant(path, "-calendar");
    {
        let store_path = std::env::temp_dir().join("dux-snapshot-calendar.json");
        let _ = std::fs::remove_file(&store_path);
        let mut store = CalendarStore::open(&store_path);
        let today = chrono::Local::now().date_naive();
        let at = |hour: u32, minute: u32| {
            today
                .and_hms_opt(hour, minute, 0)
                .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
                .map(|dt| dt.timestamp_millis())
                .unwrap_or(0)
        };
        let day_start = at(0, 0);
        let mut deadline = CalendarEvent::new(
            if en {
                "Project deadline"
            } else {
                "Entrega del proyecto"
            },
            day_start,
            day_start + 86_400_000,
        );
        deadline.all_day = true;
        let _ = store.add(deadline);
        let _ = store.add(CalendarEvent::new(
            if en {
                "Team meeting"
            } else {
                "Reunión de equipo"
            },
            at(10, 0),
            at(11, 0),
        ));
        let _ = store.add(CalendarEvent::new(
            if en {
                "Dentist appointment"
            } else {
                "Cita con el dentista"
            },
            at(16, 30),
            at(17, 15),
        ));
        let mut panel = CalendarPanel::new(store);
        panel.set_clock_format(ClockFormat::H24);
        panel.select_today();
        tab_snapshot!(TabId::Calendar, panel, calendar_path, "calendario");
    }

    // Descargas de ejemplo: historial temporal con entradas terminadas, pausada y fallida.
    let downloads_path = variant(path, "-downloads");
    {
        let store_path = std::env::temp_dir().join("dux-snapshot-downloads.json");
        // Ruta ficticia para que la captura no muestre carpetas del perfil real.
        let download_dir = PathBuf::from(r"C:\Descargas");
        let history = if en {
            r#"{"entries":[
{"id":4,"url":"https://example.com/video","kind":"video","format_label":"1080p MP4","output_dir":"C:\\Descargas","file_path":"C:\\Descargas\\dux-demo.mp4","state":"completed","fraction":1.0,"downloaded_bytes":48234496,"total_bytes":48234496,"speed_bps":null,"error":null,"title":"How DUX works","backend":"yt-dlp","format_id":"137","extension":"mp4","part_path":null,"created_at":"2026-12-29T15:40:00Z","updated_at":"2026-12-29T15:42:10Z"},
{"id":3,"url":"https://example.com/project","kind":"video","format_label":"1080p MP4","output_dir":"C:\\Descargas","file_path":null,"state":"paused","fraction":0.62,"downloaded_bytes":62495129,"total_bytes":100798595,"speed_bps":null,"error":null,"title":"Project video","backend":"yt-dlp","format_id":"137","extension":"mp4","part_path":null,"created_at":"2026-12-29T15:20:00Z","updated_at":"2026-12-29T15:30:00Z"},
{"id":2,"url":"https://example.com/playlist","kind":"audio","format_label":"MP3 320","output_dir":"C:\\Descargas","file_path":null,"state":"failed","fraction":null,"downloaded_bytes":0,"total_bytes":null,"speed_bps":null,"error":"No connection to the server","title":"Playlist","backend":"yt-dlp","format_id":"","extension":"mp3","part_path":null,"created_at":"2026-12-29T15:10:00Z","updated_at":"2026-12-29T15:10:30Z"},
{"id":1,"url":"https://example.com/files","kind":"file","format_label":"ZIP","output_dir":"C:\\Descargas","file_path":"C:\\Descargas\\project-files.zip","state":"completed","fraction":1.0,"downloaded_bytes":18350080,"total_bytes":18350080,"speed_bps":null,"error":null,"title":"Project files","backend":"direct","format_id":"","extension":"zip","part_path":null,"created_at":"2026-12-29T14:50:00Z","updated_at":"2026-12-29T14:52:00Z"}
]}"#
        } else {
            r#"{"entries":[
{"id":4,"url":"https://example.com/video","kind":"video","format_label":"1080p MP4","output_dir":"C:\\Descargas","file_path":"C:\\Descargas\\dux-demo.mp4","state":"completed","fraction":1.0,"downloaded_bytes":48234496,"total_bytes":48234496,"speed_bps":null,"error":null,"title":"Cómo funciona DUX","backend":"yt-dlp","format_id":"137","extension":"mp4","part_path":null,"created_at":"2026-12-29T15:40:00Z","updated_at":"2026-12-29T15:42:10Z"},
{"id":3,"url":"https://example.com/project","kind":"video","format_label":"1080p MP4","output_dir":"C:\\Descargas","file_path":null,"state":"paused","fraction":0.62,"downloaded_bytes":62495129,"total_bytes":100798595,"speed_bps":null,"error":null,"title":"Vídeo del proyecto","backend":"yt-dlp","format_id":"137","extension":"mp4","part_path":null,"created_at":"2026-12-29T15:20:00Z","updated_at":"2026-12-29T15:30:00Z"},
{"id":2,"url":"https://example.com/playlist","kind":"audio","format_label":"MP3 320","output_dir":"C:\\Descargas","file_path":null,"state":"failed","fraction":null,"downloaded_bytes":0,"total_bytes":null,"speed_bps":null,"error":"Sin conexión con el servidor","title":"Lista de reproducción","backend":"yt-dlp","format_id":"","extension":"mp3","part_path":null,"created_at":"2026-12-29T15:10:00Z","updated_at":"2026-12-29T15:10:30Z"},
{"id":1,"url":"https://example.com/files","kind":"file","format_label":"ZIP","output_dir":"C:\\Descargas","file_path":"C:\\Descargas\\archivos-del-proyecto.zip","state":"completed","fraction":1.0,"downloaded_bytes":18350080,"total_bytes":18350080,"speed_bps":null,"error":null,"title":"Archivos del proyecto","backend":"direct","format_id":"","extension":"zip","part_path":null,"created_at":"2026-12-29T14:50:00Z","updated_at":"2026-12-29T14:52:00Z"}
]}"#
        };
        let _ = std::fs::write(&store_path, history);
        let (engine, events) = Engine::new(store_path, download_dir, 2);
        let mut panel = DownloadsPanel::new(engine, events);
        tab_snapshot!(TabId::Downloads, panel, downloads_path, "descargas");
    }

    eprintln!(
        "dux: capturas en {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {} y {}",
        path.display(),
        tasks_path.display(),
        pill_path.display(),
        slim_path.display(),
        notch_path.display(),
        notch_idle_path.display(),
        search_path.display(),
        ports_path.display(),
        tools_path.display(),
        notes_path.display(),
        calendar_path.display(),
        downloads_path.display()
    );
    Ok(())
}

/// `--snapshot-settings <ruta.png> [--lang en]`: dibuja la ventana de ajustes (General,
/// Isla, Inicio, Atajos, Apartados, Varios, Tiempo de pantalla y Acerca de) en el idioma
/// indicado.
fn snapshot_settings_to(path: &Path, lang: &str) -> AnyResult<()> {
    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let dwrite = dwrite_factory().map_err(|e| format!("DirectWrite: {e}"))?;
    i18n::set_language(lang);
    let theme = theme_now();
    let config = AppConfig::default();
    let (width_dip, height_dip) = SETTINGS_SIZE;
    let scale = 2.0;
    let save = |view: &SettingsView, file: &Path| -> AnyResult<()> {
        let width = (width_dip * scale).round() as u32;
        let height = (height_dip * scale).round() as u32;
        let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
        target
            .draw(|render_target| {
                dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                    view.draw(painter, &theme, (width_dip, height_dip))
                })
            })
            .map_err(|e| format!("dibujo: {e}"))?;
        target
            .save_png(file)
            .map_err(|e| format!("PNG {}: {e}", file.display()))?;
        Ok(())
    };

    let general = SettingsView::new(&config);
    save(&general, path)?;
    let mut island = SettingsView::new(&config);
    island.click(dux_settings::NAV_ISLAND);
    let island_path = variant(path, "-island");
    save(&island, &island_path)?;
    let mut screentime = SettingsView::new(&config);
    screentime.click(dux_settings::NAV_SCREENTIME);
    let screentime_path = variant(path, "-screentime");
    save(&screentime, &screentime_path)?;
    let mut about = SettingsView::new(&config);
    about.click(dux_settings::NAV_ABOUT);
    let about_path = variant(path, "-about");
    save(&about, &about_path)?;
    let mut home = SettingsView::new(&config);
    home.click(dux_settings::NAV_HOME);
    let home_path = variant(path, "-home");
    save(&home, &home_path)?;
    let mut hotkeys = SettingsView::new(&config);
    hotkeys.click(dux_settings::NAV_HOTKEYS);
    let hotkeys_path = variant(path, "-hotkeys");
    save(&hotkeys, &hotkeys_path)?;
    let mut tabs = SettingsView::new(&config);
    tabs.click(dux_settings::NAV_TABS);
    let tabs_path = variant(path, "-tabs");
    save(&tabs, &tabs_path)?;
    let mut extras = SettingsView::new(&config);
    extras.click(dux_settings::NAV_EXTRAS);
    let extras_path = variant(path, "-extras");
    save(&extras, &extras_path)?;
    eprintln!(
        "dux: capturas en {}, {}, {}, {}, {}, {}, {} y {}",
        path.display(),
        island_path.display(),
        screentime_path.display(),
        about_path.display(),
        home_path.display(),
        hotkeys_path.display(),
        tabs_path.display(),
        extras_path.display()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|index| args.get(index + 1))
            .map(PathBuf::from)
    };
    let smoke = flag("--smoke");
    let demo = flag("--demo-task");
    let initial_tab = args
        .iter()
        .position(|arg| arg == "--tab")
        .and_then(|index| args.get(index + 1))
        .and_then(|name| parse_tab(name));
    let snapshot = value("--snapshot");
    let snapshot_settings = value("--snapshot-settings");
    // Idioma de las capturas; la app normal usa el de config.toml.
    let snapshot_lang = args
        .iter()
        .position(|arg| arg == "--lang")
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
        .unwrap_or("es");
    if smoke || snapshot.is_some() || snapshot_settings.is_some() {
        // Sin consola propia, enlaza stderr a la consola que lanzó el proceso para poder diagnosticar.
        startup::attach_parent_console();
    }
    let result = match (snapshot, snapshot_settings) {
        (Some(path), _) => snapshot_to(&path, snapshot_lang).map(|()| 0),
        (None, Some(path)) => snapshot_settings_to(&path, snapshot_lang).map(|()| 0),
        (None, None) => run(smoke, demo, initial_tab),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("dux: error de arranque: {err}");
            logging::error(&format!("error de arranque: {err}"));
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/main_tests.rs"]
mod tests;

#![windows_subsystem = "windows"]

//! Punto de entrada de DUX: isla con pestañas, tareas, avisos, ajustes y paneles de módulos.

mod tools_panel;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use chrono::{Datelike, Timelike};
use dux_calendar::{CalendarPanel, CalendarStore};
use dux_contracts::download::DownloadFormat;
use dux_contracts::task::{CancelToken, TaskEvent, TaskId};
use dux_contracts::tool::ToolOutput;
use dux_core::clock::ClockFormat;
use dux_core::config::{AppConfig, ConfigStore};
use dux_core::i18n;
use dux_core::island::{self, Presence, ScreenState};
use dux_core::logging;
use dux_core::paths::Paths;
use dux_core::tasks::TaskManager;
use dux_downloads::{DownloadsPanel, Engine};
use dux_music::{MusicPanel, SystemMedia};
use dux_notes::{NoteStore, NotesPanel};
use dux_performance::{Monitor, PerformancePanel, PerformanceSettings};
use dux_platform::gfx::{BitmapTarget, Device, dwrite_factory};
use dux_platform::tray::{self, MenuEntry, Tray};
use dux_platform::window::{Panel, PanelEvent};
use dux_platform::{Event, Overlay, appearance, clipboard, foreground, shell, startup, winver};
use dux_screentime::{ScreenTimePanel, ScreenTimeService};
use dux_search::SearchPanel;
use dux_search::apps::AppsProvider;
use dux_search::calculator::CalculatorProvider;
use dux_search::files::FilesProvider;
use dux_search::search::SearchService;
use dux_search::settings::{SettingEntry, SettingsProvider};
use dux_search::tools::{ToolEntry, ToolNameProvider};
use dux_search::web::WebProvider;
use dux_sensors::WindowsSensors;
use dux_settings::{SettingsView, TOGGLE_START_WITH_WINDOWS};
use dux_taskmanager::TaskManagerPanel;
use dux_todo::{TodoPanel, TodoStore};
use dux_tools::ToolRegistry;
use dux_ui::pill::{self, Content, ModuleEntry, Shape, Tab, TaskItem, Texts, View};
use dux_ui::{HitMap, Theme};
use tools_panel::{ToolsAction, ToolsPanel};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

const TIMER_ANIM: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_SMOKE: usize = 3;
const TIMER_CONFIG: usize = 4;
const TIMER_FOREGROUND: usize = 5;
const TIMER_PULSE: usize = 6;
const TIMER_MODULE: usize = 7;
const ANIM_MS: u64 = 180;
const SMOKE_MS: u32 = 1000;
const CONFIG_POLL_MS: u32 = 1000;
/// Espera tras el último aviso de primer plano para reevaluar con el estado ya asentado.
const FOREGROUND_SETTLE_MS: u32 = 320;
/// Cadencia del pulso de actividad y de las barras indeterminadas.
const PULSE_MS: u32 = 250;
const PULSE_PERIOD_MS: u64 = 1600;
const TOAST_MS: u64 = 4000;
const DEMO_STEPS: u32 = 24;
const SETTINGS_SIZE: (f32, f32) = dux_settings::SIZE;
const MODULE_SIZE: (f32, f32) = (820.0, 560.0);
const VK_C: u32 = 0x43;
const VK_V: u32 = 0x56;

/// Comandos del menú contextual.
const CMD_SETTINGS: u32 = 1;
const CMD_QUIT: u32 = 2;

/// Mitad de la franja superior central que se vigila, en DIPs (isla colapsada más margen).
const BAND_HALF_DIP: f32 = 90.0;

struct Animation {
    from: Shape,
    to: Shape,
    start: Instant,
}

struct Toast {
    text: String,
    until: Instant,
}

struct SettingsWindow {
    panel: Panel,
    view: SettingsView,
    hits: HitMap,
}

/// Modulos que se pueden abrir desde la pestana Modulos de la isla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModuleKind {
    Tools,
    Notes,
    Todo,
    Calendar,
    Search,
    Music,
    Performance,
    Downloads,
    ScreenTime,
    TaskManager,
}

impl ModuleKind {
    const ALL: [Self; 10] = [
        Self::Tools,
        Self::Notes,
        Self::Todo,
        Self::Calendar,
        Self::Search,
        Self::Music,
        Self::Performance,
        Self::Downloads,
        Self::ScreenTime,
        Self::TaskManager,
    ];

    fn title_key(self) -> &'static str {
        match self {
            Self::Tools => "modules.tools",
            Self::Notes => "modules.notes",
            Self::Todo => "modules.todo",
            Self::Calendar => "modules.calendar",
            Self::Search => "modules.search",
            Self::Music => "modules.music",
            Self::Performance => "modules.performance",
            Self::Downloads => "modules.downloads",
            Self::ScreenTime => "modules.screentime",
            Self::TaskManager => "modules.taskmanager",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Notes => "notes",
            Self::Todo => "todo",
            Self::Calendar => "calendar",
            Self::Search => "search",
            Self::Music => "music",
            Self::Performance => "performance",
            Self::Downloads => "downloads",
            Self::ScreenTime => "screentime",
            Self::TaskManager => "taskmanager",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Tools => "\u{E90F}",
            Self::Notes => "\u{E70B}",
            Self::Todo => "\u{E8FD}",
            Self::Calendar => "\u{E787}",
            Self::Search => "\u{E721}",
            Self::Music => "\u{E8D6}",
            Self::Performance => "\u{E9D2}",
            Self::Downloads => "\u{E896}",
            Self::ScreenTime => "\u{E916}",
            Self::TaskManager => "\u{E7C4}",
        }
    }
}

/// Resultado del analisis de un enlace de descarga.
type ProbeOutcome = Result<Vec<DownloadFormat>, String>;

/// Panel de un modulo envuelto para la ventana flotante.
#[allow(clippy::large_enum_variant)]
enum Module {
    Tools(ToolsPanel),
    Notes(NotesPanel),
    Todo(TodoPanel),
    Calendar(CalendarPanel),
    Search(SearchPanel),
    Music(MusicPanel),
    TaskManager(TaskManagerPanel),
    ScreenTime(ScreenTimePanel),
    Performance(PerformancePanel),
    Downloads(DownloadsPanel),
}

/// Accion de un panel de modulo que la app debe ejecutar.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ModuleAction {
    Copy(String),
    Open(String),
}

/// Ventana de un modulo y estado auxiliar de analisis de descargas.
struct ModuleWindow {
    panel: Panel,
    module: Module,
    probe_result: Arc<Mutex<Option<ProbeOutcome>>>,
}

impl Module {
    fn draw(
        &mut self,
        painter: &mut dux_ui::Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> dux_ui::Result<()> {
        match self {
            Module::Tools(panel) => panel.draw(painter, theme, size),
            Module::Notes(panel) => panel.draw(painter, theme, size),
            Module::Todo(panel) => panel.draw(painter, theme, size),
            Module::Calendar(panel) => panel.draw(painter, theme, size),
            Module::Search(panel) => panel.draw(painter, theme, size),
            Module::Music(panel) => panel.draw(painter, theme, size),
            Module::TaskManager(panel) => panel.draw(painter, theme, size),
            Module::ScreenTime(panel) => panel.draw(painter, theme, size),
            Module::Performance(panel) => panel.draw(painter, theme, size),
            Module::Downloads(panel) => panel.draw(painter, theme, size),
        }
    }
}

impl ModuleWindow {
    fn new(panel: Panel, module: Module) -> Self {
        Self {
            panel,
            module,
            probe_result: Arc::new(Mutex::new(None)),
        }
    }

    fn click(&mut self, x: f32, y: f32) -> Option<ModuleAction> {
        match &mut self.module {
            Module::Tools(panel) => panel.click(x, y).map(|action| match action {
                ToolsAction::Copy(text) => ModuleAction::Copy(text),
                ToolsAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Notes(panel) => panel.click(x, y).map(|action| match action {
                dux_notes::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_notes::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Todo(panel) => panel.click(x, y).map(|action| match action {
                dux_todo::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_todo::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Calendar(panel) => panel.click(x, y).map(|action| match action {
                dux_calendar::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_calendar::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Search(panel) => panel.click(x, y).map(|action| match action {
                dux_search::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_search::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::Music(panel) => panel.click(x, y).map(|action| match action {
                dux_music::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_music::PanelAction::Open(target) => ModuleAction::Open(target),
            }),
            Module::TaskManager(panel) => panel.click(x, y).map(|action| match action {
                dux_taskmanager::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_taskmanager::PanelAction::Open(target) => ModuleAction::Open(target),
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
            }),
        }
    }

    fn take_action(&mut self) -> Option<ModuleAction> {
        if let Module::Search(panel) = &mut self.module {
            panel.take_action().map(|action| match action {
                dux_search::PanelAction::Copy(text) => ModuleAction::Copy(text),
                dux_search::PanelAction::Open(target) => ModuleAction::Open(target),
            })
        } else {
            None
        }
    }

    fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match &mut self.module {
            Module::Tools(panel) => panel.key(vk, ctrl, shift),
            Module::Notes(panel) => panel.key(vk, ctrl, shift),
            Module::Todo(panel) => panel.key(vk, ctrl, shift),
            Module::Calendar(panel) => panel.key(vk, ctrl, shift),
            Module::Search(panel) => panel.key(vk, ctrl, shift),
            Module::Music(panel) => panel.key(vk, ctrl, shift),
            Module::TaskManager(panel) => panel.key(vk, ctrl, shift),
            Module::ScreenTime(panel) => panel.key(vk, ctrl, shift),
            Module::Performance(panel) => panel.key(vk, ctrl, shift),
            Module::Downloads(panel) => panel.key(vk, ctrl, shift),
        }
    }

    fn char_input(&mut self, ch: char) -> bool {
        match &mut self.module {
            Module::Tools(panel) => panel.char_input(ch),
            Module::Notes(panel) => panel.char_input(ch),
            Module::Todo(panel) => panel.char_input(ch),
            Module::Calendar(panel) => panel.char_input(ch),
            Module::Search(panel) => panel.char_input(ch),
            Module::Music(panel) => panel.char_input(ch),
            Module::TaskManager(panel) => panel.char_input(ch),
            Module::ScreenTime(panel) => panel.char_input(ch),
            Module::Performance(panel) => panel.char_input(ch),
            Module::Downloads(panel) => panel.char_input(ch),
        }
    }

    fn wheel(&mut self, delta: i32) -> bool {
        match &mut self.module {
            Module::Tools(panel) => panel.wheel(delta),
            Module::Notes(panel) => panel.wheel(delta),
            Module::Todo(panel) => panel.wheel(delta),
            Module::Calendar(panel) => panel.wheel(delta),
            Module::Search(panel) => panel.wheel(delta),
            Module::Music(panel) => panel.wheel(delta),
            Module::TaskManager(panel) => panel.wheel(delta),
            Module::ScreenTime(panel) => panel.wheel(delta),
            Module::Performance(panel) => panel.wheel(delta),
            Module::Downloads(panel) => panel.wheel(delta),
        }
    }

    fn paste(&mut self, text: &str) -> bool {
        match &mut self.module {
            Module::Tools(panel) => panel.paste(text),
            Module::Notes(panel) => panel.paste(text),
            Module::Todo(panel) => panel.paste(text),
            Module::Calendar(panel) => panel.paste(text),
            Module::Search(panel) => panel.paste(text),
            Module::Music(panel) => panel.paste(text),
            Module::TaskManager(panel) => panel.paste(text),
            Module::ScreenTime(panel) => panel.paste(text),
            Module::Performance(panel) => panel.paste(text),
            Module::Downloads(panel) => panel.paste(text),
        }
    }

    fn copy(&self) -> Option<String> {
        match &self.module {
            Module::Tools(panel) => panel.copy(),
            Module::Notes(panel) => panel.copy(),
            Module::Todo(panel) => panel.copy(),
            Module::Calendar(panel) => panel.copy(),
            Module::Search(panel) => panel.copy(),
            Module::Music(panel) => panel.copy(),
            Module::TaskManager(panel) => panel.copy(),
            Module::ScreenTime(panel) => panel.copy(),
            Module::Performance(panel) => panel.copy(),
            Module::Downloads(panel) => panel.copy(),
        }
    }

    fn wants_ticks(&self) -> bool {
        match &self.module {
            Module::Tools(panel) => panel.wants_ticks(),
            Module::TaskManager(panel) => panel.wants_ticks(),
            Module::ScreenTime(panel) => panel.wants_ticks(),
            Module::Performance(panel) => panel.wants_ticks(),
            Module::Downloads(panel) => panel.wants_ticks(),
            _ => false,
        }
    }

    fn tick(&mut self) {
        match &mut self.module {
            Module::Tools(panel) => panel.tick(),
            Module::TaskManager(panel) => panel.tick(),
            Module::ScreenTime(panel) => panel.tick(),
            Module::Performance(panel) => panel.tick(),
            Module::Downloads(panel) => panel.tick(),
            _ => {}
        }
    }

    fn is_music(&self) -> bool {
        matches!(self.module, Module::Music(_))
    }

    fn title_key(&self) -> &'static str {
        match &self.module {
            Module::Tools(_) => ModuleKind::Tools.title_key(),
            Module::Notes(_) => ModuleKind::Notes.title_key(),
            Module::Todo(_) => ModuleKind::Todo.title_key(),
            Module::Calendar(_) => ModuleKind::Calendar.title_key(),
            Module::Search(_) => ModuleKind::Search.title_key(),
            Module::Music(_) => ModuleKind::Music.title_key(),
            Module::TaskManager(_) => ModuleKind::TaskManager.title_key(),
            Module::ScreenTime(_) => ModuleKind::ScreenTime.title_key(),
            Module::Performance(_) => ModuleKind::Performance.title_key(),
            Module::Downloads(_) => ModuleKind::Downloads.title_key(),
        }
    }

    fn pointer_move(&mut self, x: f32, y: f32) {
        if let Module::Tools(panel) = &mut self.module {
            panel.mouse_move(x, y);
        }
    }

    fn take_tool_run(&mut self) -> Option<tools_panel::ToolRunRequest> {
        if let Module::Tools(panel) = &mut self.module {
            panel.take_run_request()
        } else {
            None
        }
    }

    fn take_tool_favorites(&mut self) -> Option<Vec<String>> {
        if let Module::Tools(panel) = &mut self.module {
            panel.take_favorites_change()
        } else {
            None
        }
    }

    fn set_tool_progress(&mut self, fraction: Option<f32>, message: Option<String>) {
        if let Module::Tools(panel) = &mut self.module {
            panel.set_progress(fraction, message);
        }
    }

    fn set_tool_result(&mut self, result: Result<ToolOutput, String>) {
        if let Module::Tools(panel) = &mut self.module {
            panel.set_result(result);
        }
    }

    fn select_tool(&mut self, id: &str) -> bool {
        if let Module::Tools(panel) = &mut self.module {
            panel.select_tool(id)
        } else {
            false
        }
    }

    fn take_pending_probe(&mut self) -> Option<String> {
        if let Module::Downloads(panel) = &mut self.module {
            panel.pending_probe()
        } else {
            None
        }
    }

    fn set_probe_result(&mut self, result: Result<Vec<DownloadFormat>, String>) {
        if let Module::Downloads(panel) = &mut self.module {
            panel.set_probe_result(result);
        }
    }
}

/// Ejecucion de una herramienta en curso.
struct ToolsRun {
    task_id: TaskId,
    receiver: Receiver<Result<ToolOutput, String>>,
}

/// Estado de la isla: forma animada, reloj, tareas, ajustes abiertos, configuración y presencia.
struct App {
    theme: Theme,
    device: Arc<Device>,
    config: ConfigStore,
    config_mtime: Option<SystemTime>,
    tray: Tray,
    tasks: TaskManager,
    task_events: Arc<Mutex<Vec<TaskEvent>>>,
    presence: Presence,
    shape: Shape,
    expanded: bool,
    tab: Tab,
    animation: Option<Animation>,
    clock: String,
    hits: HitMap,
    toast: Option<Toast>,
    pulse_on: bool,
    settings: Option<SettingsWindow>,
    module: Option<ModuleWindow>,
    tools_task: Option<ToolsRun>,
    paths: Paths,
    tools_registry: Arc<ToolRegistry>,
    screentime: Arc<ScreenTimeService>,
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
            presence: Presence::Normal,
            shape: Shape::COLLAPSED,
            expanded: false,
            tab: Tab::Home,
            animation: None,
            clock: String::new(),
            hits: HitMap::default(),
            toast: None,
            pulse_on: false,
            settings: None,
            module: None,
            tools_task: None,
            paths,
            tools_registry,
            screentime,
            started: false,
            smoke,
        };
        app.clock = current_clock(app.clock_format());
        app.presence = app.screen_presence(scale);
        if app.presence == Presence::Slim {
            app.shape = Shape::SLIM;
        }
        app
    }

    fn clock_format(&self) -> ClockFormat {
        self.config.current().general.clock_format
    }

    /// Presencia según la ventana en primer plano y la configuración de la isla.
    fn screen_presence(&self, scale: f32) -> Presence {
        let probe = foreground::probe(band_half_px(scale));
        island::presence(
            ScreenState {
                fullscreen: probe.fullscreen,
                covered: probe.covered,
            },
            &self.config.current().island,
        )
    }

    fn rest_shape(&self) -> Shape {
        if self.presence == Presence::Slim {
            Shape::SLIM
        } else {
            Shape::COLLAPSED
        }
    }

    fn target_shape(&self) -> Shape {
        if self.expanded {
            Shape::EXPANDED
        } else {
            self.rest_shape()
        }
    }

    fn on_event(&mut self, overlay: &mut Overlay, event: Event) -> AnyResult<()> {
        match event {
            Event::Paint => {
                self.render(overlay)?;
                self.start(overlay);
            }
            Event::Click { x, y } => self.click_island(overlay, x, y)?,
            Event::ContextMenu | Event::TrayMenu => self.open_menu(overlay)?,
            Event::TaskbarCreated => self.tray.readd(),
            Event::ForegroundChanged => {
                // Histéresis: se espera a que la secuencia de cambios se asiente para no
                // parpadear entre modos al pasar de una ventana a otra.
                overlay.set_timer(TIMER_FOREGROUND, FOREGROUND_SETTLE_MS);
            }
            Event::Timer(TIMER_FOREGROUND) => {
                overlay.clear_timer(TIMER_FOREGROUND);
                self.refresh_presence(overlay)?;
            }
            Event::Timer(TIMER_ANIM) => self.step_animation(overlay)?,
            Event::Timer(TIMER_CLOCK) => {
                overlay.clear_timer(TIMER_CLOCK);
                self.clock = current_clock(self.clock_format());
                if self.presence != Presence::Hidden {
                    self.render(overlay)?;
                }
                overlay.set_timer(TIMER_CLOCK, ms_to_next_minute());
            }
            Event::Timer(TIMER_CONFIG) => {
                overlay.clear_timer(TIMER_CONFIG);
                self.check_config(overlay)?;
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
            Event::Timer(TIMER_MODULE) => {
                overlay.clear_timer(TIMER_MODULE);
                let mut keep = false;
                if let Some(win) = &mut self.module {
                    keep = win.wants_ticks() || win.is_music();
                    if keep {
                        win.tick();
                    }
                }
                if keep {
                    self.paint_module()?;
                }
                if self
                    .module
                    .as_ref()
                    .is_some_and(|win| win.wants_ticks() || win.is_music())
                {
                    overlay.set_timer(TIMER_MODULE, 1000);
                }
            }
            Event::Timer(_) => {}
            Event::Escape => overlay.close(),
            Event::DpiChanged => {
                self.refresh_presence(overlay)?;
                if self.presence != Presence::Hidden {
                    overlay.set_size(self.shape.width, self.shape.height)?;
                    self.render(overlay)?;
                }
            }
            Event::Tasks => self.handle_tasks(overlay)?,
            Event::Panel => self.handle_panel_events(overlay)?,
            Event::ThemeChanged => self.retheme(overlay)?,
        }
        Ok(())
    }

    /// Arma los temporizadores de larga vida una sola vez, tras el primer dibujo.
    fn start(&mut self, overlay: &Overlay) {
        if self.started {
            return;
        }
        self.started = true;
        overlay.set_timer(TIMER_CLOCK, ms_to_next_minute());
        overlay.set_timer(TIMER_CONFIG, CONFIG_POLL_MS);
        if self.smoke {
            overlay.set_timer(TIMER_SMOKE, SMOKE_MS);
        }
    }

    fn click_island(&mut self, overlay: &mut Overlay, x: f32, y: f32) -> AnyResult<()> {
        let Some(region) = self.hits.hit_region(x, y) else {
            return Ok(());
        };
        match region.id {
            pill::TOGGLE => {
                if self.presence != Presence::Hidden {
                    self.toggle(overlay)?;
                }
            }
            pill::COLLAPSE => {
                if self.expanded {
                    self.expanded = false;
                    let to = self.target_shape();
                    self.animate_to(overlay, to)?;
                }
            }
            pill::TAB_HOME => {
                if self.tab != Tab::Home {
                    self.tab = Tab::Home;
                    self.render(overlay)?;
                }
            }
            pill::TAB_TASKS | pill::VIEW_TASKS => {
                if self.tab != Tab::Tasks {
                    self.tab = Tab::Tasks;
                    self.render(overlay)?;
                }
            }
            pill::TAB_MODULES => {
                if self.tab != Tab::Modules {
                    self.tab = Tab::Modules;
                    self.render(overlay)?;
                }
            }
            pill::MODULE => {
                if let Some(kind) = ModuleKind::ALL.get(region.extra as usize).copied() {
                    self.open_module(overlay, kind, None)?;
                    self.expanded = false;
                    self.tab = Tab::Home;
                    self.animate_to(overlay, self.target_shape())?;
                }
            }
            pill::OPEN_SETTINGS => self.open_settings(overlay)?,
            pill::TASK_CANCEL => {
                self.tasks.cancel(TaskId(region.extra));
                self.render(overlay)?;
            }
            pill::CANCEL_ALL => {
                self.tasks.cancel_all();
                self.render(overlay)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn toggle(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if self.presence == Presence::Hidden {
            return Ok(());
        }
        self.expanded = !self.expanded;
        let to = self.target_shape();
        self.animate_to(overlay, to)
    }

    fn animate_to(&mut self, overlay: &mut Overlay, to: Shape) -> AnyResult<()> {
        if self.shape == to {
            self.animation = None;
            overlay.clear_timer(TIMER_ANIM);
            return self.render(overlay);
        }
        self.animation = Some(Animation {
            from: self.shape,
            to,
            start: Instant::now(),
        });
        overlay.set_timer(TIMER_ANIM, 16);
        self.step_animation(overlay)
    }

    fn step_animation(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let Some(animation) = self.animation.as_ref() else {
            overlay.clear_timer(TIMER_ANIM);
            return Ok(());
        };
        let t =
            (animation.start.elapsed().as_secs_f32() / (ANIM_MS as f32 / 1000.0)).clamp(0.0, 1.0);
        let (from, to) = (animation.from, animation.to);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.shape = Shape::lerp(from, to, eased);
        if t >= 1.0 {
            self.shape = to;
            self.animation = None;
            // Sin animación en curso no queda ningún timer de 16 ms vivo.
            overlay.clear_timer(TIMER_ANIM);
        }
        self.render(overlay)
    }

    /// El contenido cambia a mitad de la animación de apertura o cierre.
    fn show_expanded(&self) -> bool {
        match &self.animation {
            Some(animation) => {
                let t = (animation.start.elapsed().as_secs_f32() / (ANIM_MS as f32 / 1000.0))
                    .clamp(0.0, 1.0);
                self.expanded == (t >= 0.5)
            }
            None => self.expanded,
        }
    }

    fn content(&self) -> Content {
        if self.show_expanded() {
            return Content::Expanded;
        }
        let slim = match &self.animation {
            Some(animation) => animation.to == Shape::SLIM,
            None => self.presence == Presence::Slim,
        };
        if slim {
            Content::Slim
        } else {
            Content::Collapsed
        }
    }

    /// Arma o quita el pulso de 250 ms según haya tareas activas o un aviso visible.
    fn sync_pulse(&mut self, overlay: &Overlay) {
        let need = !self.tasks.active().is_empty() || self.toast.is_some();
        if need != self.pulse_on {
            self.pulse_on = need;
            if need {
                overlay.set_timer(TIMER_PULSE, PULSE_MS);
            } else {
                overlay.clear_timer(TIMER_PULSE);
            }
        }
    }

    fn render(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.sync_pulse(overlay);
        if self.presence == Presence::Hidden {
            if overlay.is_visible() {
                overlay.set_visible(false);
            }
            return Ok(());
        }
        overlay
            .set_size(self.shape.width, self.shape.height)
            .map_err(|e| format!("tamaño de ventana: {e}"))?;
        // Primero se coloca al tamaño final y luego se muestra, para no parpadear.
        if !overlay.is_visible() {
            overlay.set_visible(true);
        }

        let config = self.config.current();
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
        let items = task_items(&self.tasks);
        let home = i18n::t("island.tabs.home");
        let tasks_tab = i18n::t("island.tasks.title");
        let no_tasks = i18n::t("island.tasks.empty");
        let empty_hint = i18n::t("island.home.empty_hint");
        let view_tasks = i18n::t("island.tasks.view");
        let cancel_all = i18n::t("island.tasks.cancel_all");
        let active_tasks = match items.len() {
            0 => no_tasks.clone(),
            1 => i18n::t("island.tasks.active_one"),
            count => i18n::t("island.tasks.active").replace("{n}", &count.to_string()),
        };
        let modules_label = i18n::t("modules.title");
        let module_labels: Vec<String> = ModuleKind::ALL
            .iter()
            .map(|kind| i18n::t(kind.title_key()))
            .collect();
        let module_entries: Vec<ModuleEntry<'_>> = ModuleKind::ALL
            .iter()
            .zip(module_labels.iter())
            .map(|(kind, label)| ModuleEntry {
                glyph: kind.glyph(),
                label: label.as_str(),
                id: kind.id(),
            })
            .collect();
        let texts = Texts {
            home: &home,
            tasks: &tasks_tab,
            modules: &modules_label,
            no_tasks: &no_tasks,
            empty_hint: &empty_hint,
            view_tasks: &view_tasks,
            cancel_all: &cancel_all,
            active_tasks: &active_tasks,
        };
        let toast_text = self.toast.as_ref().map(|toast| toast.text.clone());
        let view = View {
            clock: &clock,
            date: &date,
            tab: self.tab,
            modules: &module_entries,
            tasks: &items,
            toast: toast_text.as_deref(),
            phase: phase_now(),
            texts,
        };
        let theme = self.theme;
        let shape = self.shape;
        let content = self.content();
        let hits = dux_ui::paint(
            overlay.surface(),
            overlay.dwrite(),
            overlay.scale(),
            |painter| pill::draw(painter, &theme, shape, content, &view),
        )
        .map_err(|e| format!("dibujo: {e}"))?;
        self.hits = hits;
        Ok(())
    }

    /// Reevalúa lo que tapa la isla y ajusta visibilidad y forma.
    fn refresh_presence(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let next = self.screen_presence(overlay.scale());
        if next == self.presence {
            return Ok(());
        }
        let was_hidden = self.presence == Presence::Hidden;
        self.presence = next;
        if next == Presence::Hidden {
            self.expanded = false;
            self.animation = None;
            overlay.clear_timer(TIMER_ANIM);
            self.shape = Shape::COLLAPSED;
            if overlay.is_visible() {
                overlay.set_visible(false);
            }
            return Ok(());
        }
        if next == Presence::Slim && self.expanded {
            // Una ventana maximizada delante colapsa la isla.
            self.expanded = false;
            self.tab = Tab::Home;
        }
        if was_hidden {
            // Al reaparecer tras pantalla completa se parte de la pill colapsada.
            self.shape = Shape::COLLAPSED;
        }
        self.animate_to(overlay, self.target_shape())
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
        self.tray.set_visible(config.general.show_tray_icon);
        self.clock = current_clock(config.general.clock_format);
        if let Some(win) = &mut self.settings {
            win.view.set_config(&config);
            win.panel.set_title(&i18n::t("settings.title"));
        }
        if let Some(win) = &self.module {
            win.panel.set_title(&i18n::t(win.title_key()));
        }
        if self.settings.is_some() {
            self.paint_settings()?;
        }
        if self.module.is_some() {
            self.paint_module()?;
        }
        self.refresh_presence(overlay)?;
        if self.presence != Presence::Hidden {
            self.render(overlay)?;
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
        if let Some(win) = &self.module {
            win.panel.set_dark_title(!theme.is_light);
        }
        self.paint_settings()?;
        self.paint_module()?;
        if self.presence != Presence::Hidden {
            self.render(overlay)?;
        }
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
                // Cierra ventanas y cancela las tareas antes de terminar el bucle de mensajes.
                self.settings = None;
                self.module = None;
                self.tools_task = None;
                overlay.clear_timer(TIMER_MODULE);
                self.tasks.cancel_all();
                overlay.close();
            }
            _ => {}
        }
        Ok(())
    }

    fn open_settings(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        if let Some(win) = &self.settings {
            win.panel.focus();
            return Ok(());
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
                self.settings = Some(SettingsWindow {
                    panel,
                    view: SettingsView::new(self.config.current()),
                    hits: HitMap::default(),
                });
                self.paint_settings()?;
            }
            Err(error) => logging::warn(&format!("no se pudo abrir ajustes: {error}")),
        }
        Ok(())
    }

    fn paint_settings(&mut self) -> AnyResult<()> {
        let device = Arc::clone(&self.device);
        let theme = self.theme;
        let Some(win) = self.settings.as_mut() else {
            return Ok(());
        };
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
        Ok(())
    }

    fn handle_panel_events(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.handle_settings_events(overlay)?;
        self.handle_module_events(overlay)?;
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
                PanelEvent::Paint | PanelEvent::DpiChanged => repaint = true,
                PanelEvent::CloseRequested | PanelEvent::Escape => {
                    self.settings = None;
                    return Ok(());
                }
                PanelEvent::Click { x, y } => {
                    let Some(region) = self
                        .settings
                        .as_ref()
                        .and_then(|win| win.hits.hit_region(x, y))
                    else {
                        continue;
                    };
                    let next = match &mut self.settings {
                        Some(win) => win.view.click(region.id),
                        None => None,
                    };
                    if let Some(next) = next {
                        let mut accepted = true;
                        if region.id == TOGGLE_START_WITH_WINDOWS
                            && let Err(error) =
                                appearance::set_start_with_windows(next.general.start_with_windows)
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
                                    logging::warn(&format!(
                                        "no se pudo guardar config.toml: {error}"
                                    ));
                                    if let Some(win) = &mut self.settings {
                                        win.view.set_config(self.config.current());
                                    }
                                }
                            }
                        } else if let Some(win) = &mut self.settings {
                            win.view.set_config(self.config.current());
                        }
                    }
                    repaint = true;
                }
                PanelEvent::ThemeChanged => self.retheme(overlay)?,
                _ => {}
            }
        }
        if repaint {
            self.paint_settings()?;
        }
        Ok(())
    }

    fn handle_module_events(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let events = match &self.module {
            Some(win) => win.panel.drain_events(),
            None => return Ok(()),
        };
        if events.is_empty() {
            return Ok(());
        }
        let mut repaint = false;
        for event in events {
            if self.module.is_none() {
                break;
            }
            match event {
                PanelEvent::Paint | PanelEvent::DpiChanged => repaint = true,
                PanelEvent::ThemeChanged => self.retheme(overlay)?,
                PanelEvent::CloseRequested | PanelEvent::Escape => {
                    self.close_module(overlay);
                    return Ok(());
                }
                PanelEvent::Click { x, y } => {
                    let action = self.module.as_mut().and_then(|win| win.click(x, y));
                    self.handle_module_action(overlay, action)?;
                    self.after_module_interaction(overlay)?;
                    repaint = true;
                }
                PanelEvent::MouseMove { x, y } => {
                    if let Some(win) = &mut self.module {
                        win.pointer_move(x, y);
                    }
                }
                PanelEvent::Wheel { delta } => {
                    if let Some(win) = &mut self.module {
                        win.wheel(delta);
                    }
                    repaint = true;
                }
                PanelEvent::Key { vk, ctrl, shift } => {
                    if ctrl && vk == VK_C {
                        if let Some(text) = self.module.as_ref().and_then(|win| win.copy()) {
                            clipboard::set_text(&text);
                        }
                    } else if ctrl && vk == VK_V {
                        if let Some(text) = clipboard::get_text()
                            && let Some(win) = &mut self.module
                        {
                            win.paste(&text);
                        }
                    } else if let Some(win) = &mut self.module {
                        win.key(vk, ctrl, shift);
                    }
                    let action = self.module.as_mut().and_then(|win| win.take_action());
                    self.handle_module_action(overlay, action)?;
                    self.after_module_interaction(overlay)?;
                    repaint = true;
                }
                PanelEvent::Char(ch) => {
                    if let Some(win) = &mut self.module {
                        win.char_input(ch);
                    }
                    self.after_module_interaction(overlay)?;
                    repaint = true;
                }
            }
        }
        if repaint {
            self.paint_module()?;
        }
        self.arm_module_timer(overlay);
        Ok(())
    }

    fn handle_module_action(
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
                if let Some(rest) = target.strip_prefix("setting:") {
                    self.open_settings(overlay)?;
                    let nav = match rest {
                        "island" => Some(dux_settings::NAV_ISLAND),
                        "general" => Some(dux_settings::NAV_GENERAL),
                        _ => None,
                    };
                    if let Some(nav) = nav
                        && let Some(win) = &mut self.settings
                    {
                        win.view.click(nav);
                        self.paint_settings()?;
                    }
                } else if let Some(tool_id) = target.strip_prefix("tool:") {
                    self.open_module(overlay, ModuleKind::Tools, Some(tool_id))?;
                } else if !shell::open(&target) {
                    logging::warn(&format!("no se pudo abrir: {target}"));
                }
            }
        }
        Ok(())
    }

    fn after_module_interaction(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let favorites = self
            .module
            .as_mut()
            .and_then(|win| win.take_tool_favorites());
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
        let request = self.module.as_mut().and_then(|win| win.take_tool_run());
        if let Some(request) = request {
            self.start_tool_run(request);
        }
        self.launch_pending_probe(overlay.waker());
        self.arm_module_timer(overlay);
        Ok(())
    }

    fn start_tool_run(&mut self, request: tools_panel::ToolRunRequest) {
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
        self.tools_task = Some(ToolsRun { task_id, receiver });
    }

    fn launch_pending_probe(&mut self, waker: dux_platform::Waker) {
        let Some(win) = &mut self.module else {
            return;
        };
        let Some(url) = win.take_pending_probe() else {
            return;
        };
        let slot = Arc::clone(&win.probe_result);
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

    fn handle_tasks(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let events = self.drain_task_events();

        if let (Some(run), Some(win)) = (&self.tools_task, self.module.as_mut()) {
            for event in &events {
                if event.id() == run.task_id
                    && let TaskEvent::Progress {
                        fraction, message, ..
                    } = event
                {
                    win.set_tool_progress(*fraction, message.clone());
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
            if let Some(win) = &mut self.module {
                win.set_tool_result(result);
            }
            self.tools_task = None;
        }

        let probe_result = if let Some(win) = &self.module
            && matches!(&win.module, Module::Downloads(_))
        {
            win.probe_result
                .lock()
                .ok()
                .and_then(|mut slot| slot.take())
        } else {
            None
        };
        if let Some(result) = probe_result
            && let Some(win) = &mut self.module
        {
            win.set_probe_result(result);
        }

        if self.module.is_some() {
            self.paint_module()?;
            self.arm_module_timer(overlay);
        }
        self.render(overlay)?;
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
        for event in &events {
            let text = match event {
                TaskEvent::Finished { id, .. } => Some(format!(
                    "{}: {}",
                    i18n::t("island.tasks.finished"),
                    self.task_title(*id)
                )),
                TaskEvent::Failed { id, .. } => Some(format!(
                    "{}: {}",
                    i18n::t("island.tasks.failed"),
                    self.task_title(*id)
                )),
                TaskEvent::Cancelled { id } => Some(format!(
                    "{}: {}",
                    i18n::t("island.tasks.cancelled"),
                    self.task_title(*id)
                )),
                TaskEvent::Started { .. } | TaskEvent::Progress { .. } => None,
            };
            if let Some(text) = text {
                self.toast = Some(Toast {
                    text,
                    until: Instant::now() + Duration::from_millis(TOAST_MS),
                });
            }
        }
        events
    }

    /// Abre una ventana de modulo; sustituye a la que hubiera abierta.
    fn open_module(
        &mut self,
        overlay: &mut Overlay,
        kind: ModuleKind,
        select_tool: Option<&str>,
    ) -> AnyResult<()> {
        self.close_module(overlay);
        let title = i18n::t(kind.title_key());
        let panel = match Panel::create(
            Arc::clone(&self.device),
            overlay.hwnd(),
            &title,
            MODULE_SIZE.0,
            MODULE_SIZE.1,
        ) {
            Ok(panel) => panel,
            Err(error) => {
                logging::warn(&format!("no se pudo abrir {title}: {error}"));
                return Ok(());
            }
        };
        panel.set_dark_title(!self.theme.is_light);
        let owner = Some(panel.hwnd());
        let module = match kind {
            ModuleKind::Tools => {
                let favorites = self.config.current().tools.favorites.clone();
                Module::Tools(ToolsPanel::new(
                    &self.tools_registry,
                    favorites,
                    self.paths.module_file("tools_recent"),
                    owner,
                ))
            }
            ModuleKind::Notes => Module::Notes(NotesPanel::new(NoteStore::open(
                self.paths.module_file("notes"),
            ))),
            ModuleKind::Todo => Module::Todo(TodoPanel::new(TodoStore::open(
                self.paths.module_file("todo"),
            ))),
            ModuleKind::Calendar => Module::Calendar(CalendarPanel::new(CalendarStore::open(
                self.paths.module_file("calendar"),
            ))),
            ModuleKind::Search => {
                Module::Search(SearchPanel::new(build_search_service(&self.tools_registry)))
            }
            ModuleKind::Music => {
                let waker = overlay.waker();
                match SystemMedia::start(Box::new(move || waker.wake_tasks())) {
                    Ok(media) => Module::Music(MusicPanel::new(media)),
                    Err(error) => {
                        logging::warn(&format!("no se pudo iniciar la musica: {error}"));
                        self.toast = Some(Toast {
                            text: i18n::t("modules.music_error"),
                            until: Instant::now() + Duration::from_millis(TOAST_MS),
                        });
                        drop(panel);
                        if self.presence != Presence::Hidden {
                            self.render(overlay)?;
                        }
                        return Ok(());
                    }
                }
            }
            ModuleKind::TaskManager => Module::TaskManager(TaskManagerPanel::new()),
            ModuleKind::ScreenTime => {
                Module::ScreenTime(ScreenTimePanel::new(Arc::clone(&self.screentime)))
            }
            ModuleKind::Performance => {
                let path = self.paths.module_file("performance");
                let sensors = match WindowsSensors::new() {
                    Ok(sensors) => sensors,
                    Err(error) => {
                        logging::warn(&format!(
                            "no se pudieron abrir los sensores de rendimiento: {error}"
                        ));
                        drop(panel);
                        return Ok(());
                    }
                };
                let settings = PerformanceSettings::load(&path);
                let monitor = Monitor::new(Box::new(sensors), settings);
                Module::Performance(PerformancePanel::new(monitor, Some(path)))
            }
            ModuleKind::Downloads => {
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
        };
        let mut window = ModuleWindow::new(panel, module);
        if let Some(tool_id) = select_tool {
            window.select_tool(tool_id);
        }
        self.module = Some(window);
        self.paint_module()?;
        self.arm_module_timer(overlay);
        Ok(())
    }

    fn close_module(&mut self, overlay: &Overlay) {
        if matches!(
            self.module.as_ref().map(|win| &win.module),
            Some(Module::Tools(_))
        ) && let Some(run) = self.tools_task.take()
        {
            self.tasks.cancel(run.task_id);
        }
        self.module = None;
        overlay.clear_timer(TIMER_MODULE);
    }

    fn arm_module_timer(&self, overlay: &Overlay) {
        let keep = self
            .module
            .as_ref()
            .is_some_and(|win| win.wants_ticks() || win.is_music());
        if keep {
            overlay.set_timer(TIMER_MODULE, 1000);
        } else {
            overlay.clear_timer(TIMER_MODULE);
        }
    }

    fn paint_module(&mut self) -> AnyResult<()> {
        let device = Arc::clone(&self.device);
        let theme = self.theme;
        let Some(win) = self.module.as_mut() else {
            return Ok(());
        };
        let ModuleWindow { panel, module, .. } = win;
        panel
            .sync_size()
            .map_err(|e| format!("tamaño del modulo: {e}"))?;
        let size = panel.size_dip();
        let scale = panel.scale();
        dux_ui::paint(panel.surface(), device.dwrite(), scale, |painter| {
            module.draw(painter, &theme, size)
        })
        .map_err(|e| format!("dibujo del modulo: {e}"))?;
        Ok(())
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

/// Proveedores de la busqueda unificada.
fn build_search_service(registry: &ToolRegistry) -> SearchService {
    let mut service = SearchService::new();
    service.register(Box::new(CalculatorProvider::new()));
    service.register(Box::new(SettingsProvider::new(vec![
        SettingEntry::new("general", "settings.general", "settings:general"),
        SettingEntry::new("island", "settings.island", "settings:island"),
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
    service.register(Box::new(AppsProvider::new()));
    service.register(Box::new(FilesProvider::new(user_search_roots())));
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

fn run(smoke: bool, demo: bool) -> AnyResult<u8> {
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
    let config_mtime = mtime(&config_path);
    i18n::set_language(&config.current().general.language);

    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let mut overlay = Overlay::create().map_err(|e| format!("ventana overlay: {e}"))?;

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
    let screentime = Arc::new(ScreenTimeService::new(
        paths.module_file("screentime"),
        true,
    ));
    screentime.start();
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
    if demo {
        app.spawn_demo();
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
    app.module = None;
    app.tools_task = None;
    app.tasks.cancel_all();
    let _ = app.tasks.wait_idle(Duration::from_millis(1200));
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

/// `--snapshot <ruta.png>`: dibuja la isla fuera de pantalla (Inicio, Tareas, pill y reducida).
fn snapshot_to(path: &Path) -> AnyResult<()> {
    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let dwrite = dwrite_factory().map_err(|e| format!("DirectWrite: {e}"))?;
    i18n::set_language("es");
    let theme = Theme::dark();
    let scale = 2.0;

    let home = i18n::t("island.tabs.home");
    let tasks_label = i18n::t("island.tasks.title");
    let no_tasks = i18n::t("island.tasks.empty");
    let empty_hint = i18n::t("island.home.empty_hint");
    let view_tasks = i18n::t("island.tasks.view");
    let cancel_all = i18n::t("island.tasks.cancel_all");
    let active_tasks = i18n::t("island.tasks.active").replace("{n}", "2");
    let modules_title = i18n::t("modules.title");
    let module_labels: Vec<String> = ModuleKind::ALL
        .iter()
        .map(|kind| i18n::t(kind.title_key()))
        .collect();
    let module_entries: Vec<ModuleEntry<'_>> = ModuleKind::ALL
        .iter()
        .zip(module_labels.iter())
        .map(|(kind, label)| ModuleEntry {
            glyph: kind.glyph(),
            label: label.as_str(),
            id: kind.id(),
        })
        .collect();
    let texts = Texts {
        home: &home,
        tasks: &tasks_label,
        modules: &modules_title,
        no_tasks: &no_tasks,
        empty_hint: &empty_hint,
        view_tasks: &view_tasks,
        cancel_all: &cancel_all,
        active_tasks: &active_tasks,
    };
    let sample = [
        TaskItem {
            id: 1,
            title: "Convertir vídeo".into(),
            fraction: Some(0.62),
            message: Some("Procesando".into()),
        },
        TaskItem {
            id: 2,
            title: "Descargar música".into(),
            fraction: None,
            message: None,
        },
    ];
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
        date: "lun 24 dic",
        tab: Tab::Home,
        modules: &module_entries,
        tasks: &sample,
        toast: Some("Tarea completada: Convertir vídeo"),
        phase: 0.4,
        texts,
    };
    let tasks_view = View {
        tab: Tab::Tasks,
        ..home_view
    };
    let modules_view = View {
        tab: Tab::Modules,
        toast: None,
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

    save(Shape::EXPANDED, Content::Expanded, &home_view, path)?;
    let tasks_path = variant(path, "-tasks");
    save(Shape::EXPANDED, Content::Expanded, &tasks_view, &tasks_path)?;
    let modules_path = variant(path, "-modules");
    save(
        Shape::EXPANDED,
        Content::Expanded,
        &modules_view,
        &modules_path,
    )?;
    let pill_path = variant(path, "-pill");
    save(Shape::COLLAPSED, Content::Collapsed, &pill_view, &pill_path)?;
    let slim_path = variant(path, "-slim");
    save(Shape::SLIM, Content::Slim, &slim_view, &slim_path)?;

    eprintln!(
        "dux: capturas en {}, {}, {}, {} y {}",
        path.display(),
        tasks_path.display(),
        modules_path.display(),
        pill_path.display(),
        slim_path.display()
    );
    Ok(())
}

/// `--snapshot-settings <ruta.png>`: dibuja la ventana de ajustes (General y `-island`).
fn snapshot_settings_to(path: &Path) -> AnyResult<()> {
    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let dwrite = dwrite_factory().map_err(|e| format!("DirectWrite: {e}"))?;
    i18n::set_language("es");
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
    eprintln!(
        "dux: capturas en {} y {}",
        path.display(),
        island_path.display()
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
    let snapshot = value("--snapshot");
    let snapshot_settings = value("--snapshot-settings");
    if smoke || snapshot.is_some() || snapshot_settings.is_some() {
        // Sin consola propia, enlaza stderr a la consola que lanzó el proceso para poder diagnosticar.
        startup::attach_parent_console();
    }
    let result = match (snapshot, snapshot_settings) {
        (Some(path), _) => snapshot_to(&path).map(|()| 0),
        (None, Some(path)) => snapshot_settings_to(&path).map(|()| 0),
        (None, None) => run(smoke, demo),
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

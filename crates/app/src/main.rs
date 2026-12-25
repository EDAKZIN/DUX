#![windows_subsystem = "windows"]

//! Punto de entrada de DUX: isla con pestañas, tareas, avisos y ventana de ajustes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use chrono::{Datelike, Timelike};
use dux_contracts::task::{TaskEvent, TaskId};
use dux_core::clock::ClockFormat;
use dux_core::config::{AppConfig, ConfigStore};
use dux_core::i18n;
use dux_core::island::{self, Presence, ScreenState};
use dux_core::logging;
use dux_core::paths::Paths;
use dux_core::tasks::TaskManager;
use dux_platform::gfx::{BitmapTarget, Device, dwrite_factory};
use dux_platform::tray::{self, MenuEntry, Tray};
use dux_platform::window::{Panel, PanelEvent};
use dux_platform::{Event, Overlay, appearance, foreground, startup, winver};
use dux_settings::{SettingsView, TOGGLE_START_WITH_WINDOWS};
use dux_ui::pill::{self, Content, Shape, Tab, TaskItem, Texts, View};
use dux_ui::{HitMap, Theme};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

const TIMER_ANIM: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_SMOKE: usize = 3;
const TIMER_CONFIG: usize = 4;
const TIMER_FOREGROUND: usize = 5;
const TIMER_PULSE: usize = 6;
const ANIM_MS: u64 = 180;
const SMOKE_MS: u32 = 1000;
const CONFIG_POLL_MS: u32 = 1000;
/// Espera tras el último aviso de primer plano para reevaluar con el estado ya asentado.
const FOREGROUND_SETTLE_MS: u32 = 150;
/// Cadencia del pulso de actividad y de las barras indeterminadas.
const PULSE_MS: u32 = 250;
const PULSE_PERIOD_MS: u64 = 1600;
const TOAST_MS: u64 = 4000;
const DEMO_STEPS: u32 = 24;
const SETTINGS_SIZE: (f32, f32) = dux_settings::SIZE;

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
                self.refresh_presence(overlay)?;
                // El cambio de primer plano puede tardar en reflejarse; se revalida al asentarse.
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
            Event::Timer(_) => {}
            Event::Escape => overlay.close(),
            Event::DpiChanged => {
                self.refresh_presence(overlay)?;
                if self.presence != Presence::Hidden {
                    overlay.set_size(self.shape.width, self.shape.height)?;
                    self.render(overlay)?;
                }
            }
            Event::Tasks => {
                self.drain_task_events();
                self.render(overlay)?;
            }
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
        let texts = Texts {
            home: &home,
            tasks: &tasks_tab,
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
        if self.settings.is_some() {
            self.paint_settings()?;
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
        self.paint_settings()?;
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
                // Cierra ajustes y cancela las tareas antes de terminar el bucle de mensajes.
                self.settings = None;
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

    fn drain_task_events(&mut self) {
        let events: Vec<TaskEvent> = {
            let mut queue = self
                .task_events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            std::mem::take(&mut *queue)
        };
        for event in events {
            let text = match &event {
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
    app.tasks.cancel_all();
    let _ = app.tasks.wait_idle(Duration::from_millis(1200));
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
    let texts = Texts {
        home: &home,
        tasks: &tasks_label,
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
        tasks: &sample,
        toast: Some("Tarea completada: Convertir vídeo"),
        phase: 0.4,
        texts,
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

    save(Shape::EXPANDED, Content::Expanded, &home_view, path)?;
    let tasks_path = variant(path, "-tasks");
    save(Shape::EXPANDED, Content::Expanded, &tasks_view, &tasks_path)?;
    let pill_path = variant(path, "-pill");
    save(Shape::COLLAPSED, Content::Collapsed, &pill_view, &pill_path)?;
    let slim_path = variant(path, "-slim");
    save(Shape::SLIM, Content::Slim, &slim_view, &slim_path)?;

    eprintln!(
        "dux: capturas en {}, {}, {} y {}",
        path.display(),
        tasks_path.display(),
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

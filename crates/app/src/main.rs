#![windows_subsystem = "windows"]

//! Punto de entrada de DUX: isla con hora, configuración, bandeja y menú contextual.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime};

use chrono::Timelike;
use dux_core::clock::ClockFormat;
use dux_core::config::{AppConfig, ConfigStore};
use dux_core::i18n;
use dux_core::island::{self, Presence, ScreenState};
use dux_core::logging;
use dux_core::paths::Paths;
use dux_platform::foreground;
use dux_platform::gfx::{BitmapTarget, dwrite_factory};
use dux_platform::tray::{self, MenuEntry, Tray};
use dux_platform::{Event, Overlay, startup, winver};
use dux_ui::pill::{self, Content, Shape};
use dux_ui::{HitMap, Theme};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

const TIMER_ANIM: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_SMOKE: usize = 3;
const TIMER_CONFIG: usize = 4;
const TIMER_FOREGROUND: usize = 5;
const ANIM_MS: u64 = 180;
const SMOKE_MS: u32 = 1000;
const CONFIG_POLL_MS: u32 = 1000;
/// Espera tras el último aviso de primer plano para reevaluar con el estado ya asentado.
const FOREGROUND_SETTLE_MS: u32 = 150;

/// Comandos del menú contextual.
const CMD_CLOCK_12H: u32 = 1;
const CMD_SHRINK: u32 = 2;
const CMD_HIDE_FULLSCREEN: u32 = 3;
const CMD_QUIT: u32 = 4;

/// Mitad de la franja superior central que se vigila, en DIPs (isla colapsada más margen).
const BAND_HALF_DIP: f32 = 90.0;

struct Animation {
    from: Shape,
    to: Shape,
    start: Instant,
}

/// Estado de la isla: forma animada, reloj, región clicable, configuración y presencia.
struct App {
    theme: Theme,
    config: ConfigStore,
    config_mtime: Option<SystemTime>,
    tray: Tray,
    presence: Presence,
    shape: Shape,
    expanded: bool,
    animation: Option<Animation>,
    clock: String,
    hits: HitMap,
    started: bool,
    smoke: bool,
}

impl App {
    fn new(
        theme: Theme,
        config: ConfigStore,
        config_mtime: Option<SystemTime>,
        tray: Tray,
        smoke: bool,
        scale: f32,
    ) -> Self {
        let mut app = Self {
            theme,
            config,
            config_mtime,
            tray,
            presence: Presence::Normal,
            shape: Shape::COLLAPSED,
            expanded: false,
            animation: None,
            clock: String::new(),
            hits: HitMap::default(),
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
            Event::Click { x, y } => {
                if self.presence != Presence::Hidden && self.hits.hit(x, y) == Some(pill::TOGGLE) {
                    self.toggle(overlay)?;
                }
            }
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
            Event::Timer(TIMER_SMOKE) => {
                overlay.clear_timer(TIMER_SMOKE);
                overlay.close();
            }
            Event::Timer(_) => {}
            Event::Escape => overlay.close(),
            Event::DpiChanged => {
                // La nueva escala ya está en `overlay.scale()`; se reevalúa la presencia y se redibuja.
                self.refresh_presence(overlay)?;
                if self.presence != Presence::Hidden {
                    overlay.set_size(self.shape.width, self.shape.height)?;
                    self.render(overlay)?;
                }
            }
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

    fn render(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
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
        let theme = self.theme;
        let shape = self.shape;
        let content = self.content();
        let clock = self.clock.as_str();
        let hits = dux_ui::paint(
            overlay.surface(),
            overlay.dwrite(),
            overlay.scale(),
            |painter| pill::draw(painter, &theme, shape, content, clock),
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
        let config = self.config.current();
        i18n::set_language(&config.general.language);
        self.tray.set_visible(config.general.show_tray_icon);
        self.clock = current_clock(config.general.clock_format);
        self.refresh_presence(overlay)?;
        if self.presence != Presence::Hidden {
            self.render(overlay)?;
        }
        Ok(())
    }

    fn open_menu(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        self.check_config(overlay)?;
        let entries = menu_entries(self.config.current());
        if let Some(command) = tray::show_menu(overlay.hwnd(), &entries) {
            self.run_command(command, overlay)?;
        }
        Ok(())
    }

    fn run_command(&mut self, command: u32, overlay: &mut Overlay) -> AnyResult<()> {
        match command {
            CMD_CLOCK_12H | CMD_SHRINK | CMD_HIDE_FULLSCREEN => {
                let mut config = self.config.current().clone();
                match command {
                    CMD_CLOCK_12H => {
                        config.general.clock_format = match config.general.clock_format {
                            ClockFormat::H24 => ClockFormat::H12,
                            ClockFormat::H12 => ClockFormat::H24,
                        };
                    }
                    CMD_SHRINK => {
                        config.island.shrink_on_maximized = !config.island.shrink_on_maximized;
                    }
                    CMD_HIDE_FULLSCREEN => {
                        config.island.hide_in_fullscreen = !config.island.hide_in_fullscreen;
                    }
                    _ => {}
                }
                match self.config.set(config) {
                    Ok(()) => {
                        self.config_mtime = mtime(self.config.path());
                        self.apply_config(overlay)?;
                    }
                    Err(error) => {
                        logging::warn(&format!("no se pudo guardar config.toml: {error}"))
                    }
                }
            }
            CMD_QUIT => overlay.close(),
            _ => {}
        }
        Ok(())
    }
}

fn menu_entries(config: &AppConfig) -> Vec<MenuEntry> {
    vec![
        MenuEntry::item(
            CMD_CLOCK_12H,
            i18n::t("menu.clock_12h"),
            config.general.clock_format == ClockFormat::H12,
        ),
        MenuEntry::item(
            CMD_SHRINK,
            i18n::t("menu.shrink_on_maximized"),
            config.island.shrink_on_maximized,
        ),
        MenuEntry::item(
            CMD_HIDE_FULLSCREEN,
            i18n::t("menu.hide_in_fullscreen"),
            config.island.hide_in_fullscreen,
        ),
        MenuEntry::separator(),
        MenuEntry::item(CMD_QUIT, i18n::t("menu.quit"), false),
    ]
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

/// Milisegundos hasta el próximo cambio de minuto, con un margen para no despertar antes de tiempo.
fn ms_to_next_minute() -> u32 {
    let now = chrono::Local::now();
    let remaining = (60 - now.second() as i64) * 1000 - now.timestamp_subsec_millis() as i64;
    (remaining.clamp(1, 60_000) as u32).saturating_add(25)
}

fn run(smoke: bool) -> AnyResult<u8> {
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
    let mut tray = Tray::new(overlay.hwnd());
    tray.set_visible(config.current().general.show_tray_icon);
    let mut app = App::new(
        Theme::dark(),
        config,
        config_mtime,
        tray,
        smoke,
        overlay.scale(),
    );
    let mut failed = false;
    let code = overlay.run(|overlay, event| {
        if let Err(err) = app.on_event(overlay, event) {
            eprintln!("dux: {err}");
            logging::error(&format!("error en la isla: {err}"));
            failed = true;
            overlay.close();
        }
    });
    logging::info(&format!("DUX cerrado (código {code})"));

    if failed {
        return Ok(1);
    }
    if smoke && code == 0 {
        eprintln!("dux: smoke ok");
    }
    Ok(code.clamp(0, 255) as u8)
}

/// `--snapshot <ruta.png>`: dibuja la isla fuera de pantalla y guarda la vista expandida
/// en `<ruta.png>`, la pill cerrada en `<ruta>-pill.png` y la reducida en `<ruta>-slim.png`.
fn snapshot_to(path: &Path) -> AnyResult<()> {
    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let dwrite = dwrite_factory().map_err(|e| format!("DirectWrite: {e}"))?;
    let theme = Theme::dark();
    let clock = current_clock(ClockFormat::H24);
    let scale = 2.0;

    let save = |shape: Shape, content: Content, file: &Path| -> AnyResult<()> {
        let width = (shape.width * scale).round() as u32;
        let height = (shape.height * scale).round() as u32;
        let target = BitmapTarget::new(width, height).map_err(|e| format!("bitmap: {e}"))?;
        target
            .draw(|render_target| {
                dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
                    pill::draw(painter, &theme, shape, content, &clock)
                })
            })
            .map_err(|e| format!("dibujo: {e}"))?;
        target
            .save_png(file)
            .map_err(|e| format!("PNG {}: {e}", file.display()))?;
        Ok(())
    };

    let variant = |suffix: &str| -> PathBuf {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("dux");
        let name = format!("{stem}{suffix}.png");
        match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join(name),
            _ => PathBuf::from(name),
        }
    };

    save(Shape::EXPANDED, Content::Expanded, path)?;
    let pill_path = variant("-pill");
    save(Shape::COLLAPSED, Content::Collapsed, &pill_path)?;
    let slim_path = variant("-slim");
    save(Shape::SLIM, Content::Slim, &slim_path)?;

    eprintln!(
        "dux: capturas en {}, {} y {}",
        path.display(),
        pill_path.display(),
        slim_path.display()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let smoke = args.iter().any(|arg| arg == "--smoke");
    let snapshot = args
        .iter()
        .position(|arg| arg == "--snapshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    if smoke {
        // Sin consola propia, enlaza stderr a la consola que lanzó el proceso para poder diagnosticar.
        startup::attach_parent_console();
    }
    let result = match snapshot {
        Some(path) => snapshot_to(&path).map(|()| 0),
        None => run(smoke),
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

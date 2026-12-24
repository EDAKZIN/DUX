#![windows_subsystem = "windows"]

//! Punto de entrada de DUX: overlay con la hora local (Hito H1).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use chrono::Timelike;
use dux_platform::gfx::{BitmapTarget, dwrite_factory};
use dux_platform::{Event, Overlay, startup, winver};
use dux_ui::pill::{self, Content, Shape};
use dux_ui::{HitMap, Theme};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

const TIMER_ANIM: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_SMOKE: usize = 3;
const ANIM_MS: u64 = 180;
const SMOKE_MS: u32 = 1000;

struct Animation {
    from: Shape,
    to: Shape,
    start: Instant,
}

/// Estado de la isla: forma animada, reloj, región clicable y temporizadores.
struct App {
    theme: Theme,
    shape: Shape,
    expanded: bool,
    animation: Option<Animation>,
    clock: String,
    hits: HitMap,
    started: bool,
    smoke: bool,
}

impl App {
    fn new(theme: Theme, smoke: bool) -> Self {
        Self {
            theme,
            shape: Shape::COLLAPSED,
            expanded: false,
            animation: None,
            clock: current_clock(),
            hits: HitMap::default(),
            started: false,
            smoke,
        }
    }

    fn on_event(&mut self, overlay: &mut Overlay, event: Event) -> AnyResult<()> {
        match event {
            Event::Paint => {
                self.render(overlay)?;
                self.start(overlay);
            }
            Event::Click { x, y } => {
                if self.hits.hit(x, y) == Some(pill::TOGGLE) {
                    self.toggle(overlay)?;
                }
            }
            Event::Timer(TIMER_ANIM) => self.step_animation(overlay)?,
            Event::Timer(TIMER_CLOCK) => {
                overlay.clear_timer(TIMER_CLOCK);
                self.clock = current_clock();
                self.render(overlay)?;
                overlay.set_timer(TIMER_CLOCK, ms_to_next_minute());
            }
            Event::Timer(TIMER_SMOKE) => {
                overlay.clear_timer(TIMER_SMOKE);
                overlay.close();
            }
            Event::Timer(_) => {}
            Event::Escape => overlay.close(),
            Event::DpiChanged => {
                // `set_size` ve la nueva escala y redimensiona superficie y ventana.
                overlay.set_size(self.shape.width, self.shape.height)?;
                self.render(overlay)?;
            }
            Event::ForegroundChanged
            | Event::ContextMenu
            | Event::TrayMenu
            | Event::TaskbarCreated => {}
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
        if self.smoke {
            overlay.set_timer(TIMER_SMOKE, SMOKE_MS);
        }
    }

    fn toggle(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        let to = if self.expanded {
            Shape::COLLAPSED
        } else {
            Shape::EXPANDED
        };
        self.expanded = !self.expanded;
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

    /// El contenido cambia a mitad de la animación, cuando la forma ya casi ocupa su destino.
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

    fn render(&mut self, overlay: &mut Overlay) -> AnyResult<()> {
        overlay
            .set_size(self.shape.width, self.shape.height)
            .map_err(|e| format!("tamaño de ventana: {e}"))?;
        let theme = self.theme;
        let shape = self.shape;
        let content = if self.show_expanded() {
            Content::Expanded
        } else {
            Content::Collapsed
        };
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
}

fn current_clock() -> String {
    let now = chrono::Local::now();
    format!("{:02}:{:02}", now.hour(), now.minute())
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

    if smoke {
        eprintln!(
            "dux: build {} (Windows 11: {})",
            winver::build(),
            winver::is_win11()
        );
    }

    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let mut overlay = Overlay::create().map_err(|e| format!("ventana overlay: {e}"))?;
    let mut app = App::new(Theme::dark(), smoke);
    let mut failed = false;
    let code = overlay.run(|overlay, event| {
        if let Err(err) = app.on_event(overlay, event) {
            eprintln!("dux: {err}");
            failed = true;
            overlay.close();
        }
    });

    if failed {
        return Ok(1);
    }
    if smoke && code == 0 {
        eprintln!("dux: smoke ok");
    }
    Ok(code.clamp(0, 255) as u8)
}

/// `--snapshot <ruta.png>`: dibuja la isla fuera de pantalla y guarda la vista expandida
/// en `<ruta.png>` y la pill cerrada en `<ruta>-pill.png`.
fn snapshot_to(path: &Path) -> AnyResult<()> {
    let _queue = startup::ui_thread().map_err(|e| format!("hilo de UI: {e}"))?;
    let dwrite = dwrite_factory().map_err(|e| format!("DirectWrite: {e}"))?;
    let theme = Theme::dark();
    let clock = current_clock();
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

    save(Shape::EXPANDED, Content::Expanded, path)?;

    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("dux");
    let pill_name = format!("{stem}-pill.png");
    let pill_path = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(pill_name),
        _ => PathBuf::from(pill_name),
    };
    save(Shape::COLLAPSED, Content::Collapsed, &pill_path)?;

    eprintln!(
        "dux: capturas en {} y {}",
        path.display(),
        pill_path.display()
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
            ExitCode::from(1)
        }
    }
}

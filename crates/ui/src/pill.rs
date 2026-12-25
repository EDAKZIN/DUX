//! Shell de la isla y contenido de Inicio y Tareas en curso.
//!
//! [`draw_shell`] pinta el vidrio de la isla, el título del apartado activo, la fila de
//! pestañas de iconos y los botones de ajustes y colapsar, y devuelve el área de contenido
//! donde la app dibuja el panel activo. [`draw_home`] y [`draw_running`] dibujan dentro de
//! esa área en coordenadas locales (0, 0); la app las llama dentro de
//! `Painter::with_translate`.
//!
//! La isla no guarda estado: la app rellena las vistas con textos ya traducidos y llama
//! a las funciones de dibujo; las regiones se consultan con el `HitMap`.

use windows::core::Result;

use crate::accents::ModuleAccent;
use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::{Rgba, Theme};
use crate::widgets;

/// Región que alterna entre pill cerrada y expandida (solo en Collapsed y Slim).
pub const TOGGLE: &str = "toggle";
/// Pestaña de la fila superior; su región lleva el índice en [`TABS`] como `extra`.
pub const TAB: &str = "tab";
/// Botón de ajustes de la cabecera de la isla.
pub const SETTINGS: &str = "settings";
/// Botón de cerrar (volver a la pill) de la isla.
pub const COLLAPSE: &str = "collapse";
/// Botón "Ver tareas" de la tarjeta activa de Inicio.
pub const VIEW_TASKS: &str = "home.tasks";
/// Botón de cancelar una tarea; su región lleva el id de la tarea en `extra`.
pub const TASK_CANCEL: &str = "task.cancel";
/// Botón "Cancelar todas" de la pestaña Tareas.
pub const CANCEL_ALL: &str = "task.cancel_all";

// Glifos de Segoe Fluent Icons / Segoe MDL2 Assets.
const ICON_SETTINGS: &str = "\u{E713}";
const ICON_CLOSE: &str = "\u{E711}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_INFO: &str = "\u{E946}";
const ICON_RIGHT: &str = "\u{E76C}";

/// Margen horizontal del área de contenido bajo la cabecera.
pub const CONTENT_X: f32 = 16.0;
/// Borde superior del área de contenido bajo la cabecera.
pub const CONTENT_Y: f32 = 64.0;

// Fila superior del título del apartado activo.
const TITLE_Y: f32 = 4.0;
const TITLE_H: f32 = 18.0;
const TITLE_SIZE: f32 = 11.5;
const TITLE_WEIGHT: u16 = 600;
/// Deslizamiento vertical del título cuando la animación aún no termina.
const TITLE_SLIDE: f32 = 3.0;

// Fila de pestañas de la cabecera.
const ROW_Y: f32 = 24.0;
const ROW_H: f32 = 34.0;
const SIDE_LEFT: f32 = 44.0;
const SIDE_RIGHT: f32 = 84.0;
const TAB_STEP_MAX: f32 = 32.0;
const TAB_BOX_W: f32 = 26.0;
const TAB_BOX_H: f32 = 24.0;
const TAB_BOX_Y: f32 = 25.0;
const TAB_BOX_R: f32 = 9.0;
const TAB_ICON_Y: f32 = 24.0;
const TAB_ICON_H: f32 = 26.0;
const TAB_ICON_SIZE: f32 = 15.0;
const TAB_DOT: f32 = 4.0;
const TAB_DOT_Y: f32 = 53.0;
const TAB_ACTIVE_ALPHA: u8 = 46;
const BUTTON_SIZE: f32 = 32.0;
const BUTTON_Y: f32 = 24.0;
const BUTTON_R: f32 = 10.0;
const BUTTON_RIGHT: f32 = 14.0;
const BUTTON_GAP: f32 = 8.0;

// Contenido local de Inicio y Tareas en curso.
const MAX_TASK_ROWS: usize = 3;
const CARD_H: f32 = 46.0;
const CARD_GAP: f32 = 5.0;
const HOME_CARD_H: f32 = 112.0;
const HOME_TOAST_GAP: f32 = 10.0;
const TOAST_H: f32 = 40.0;
const FOOTER_H: f32 = 26.0;
const FOOTER_GAP: f32 = 6.0;

/// Tamaño mínimo de la isla por pestaña.
const MIN_TAB_WIDTH: f32 = 460.0;
const MIN_TAB_HEIGHT: f32 = 278.0;
/// Radio de la isla expandida.
const TAB_RADIUS: f32 = 28.0;

/// Pestañas de la isla en el orden de la fila superior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabId {
    Home,
    Running,
    Tools,
    Notes,
    Todo,
    Calendar,
    Search,
    Music,
    Performance,
    Downloads,
    ScreenTime,
}

/// Orden de las pestañas en la fila de iconos.
pub const TABS: &[TabId] = &[
    TabId::Home,
    TabId::Running,
    TabId::Tools,
    TabId::Notes,
    TabId::Todo,
    TabId::Calendar,
    TabId::Search,
    TabId::Music,
    TabId::Performance,
    TabId::Downloads,
    TabId::ScreenTime,
];

impl TabId {
    /// Glifo Segoe Fluent Icons / MDL2 de la pestaña.
    pub const fn glyph(self) -> &'static str {
        match self {
            TabId::Home => "\u{E80F}",
            TabId::Running => "\u{E8FD}",
            TabId::Tools => "\u{E90F}",
            TabId::Notes => "\u{E70B}",
            TabId::Todo => "\u{E73A}",
            TabId::Calendar => "\u{E787}",
            TabId::Search => "\u{E721}",
            TabId::Music => "\u{E8D6}",
            TabId::Performance => "\u{E9D2}",
            TabId::Downloads => "\u{E896}",
            TabId::ScreenTime => "\u{E916}",
        }
    }

    /// Acento del módulo en la paleta de acentos.
    pub const fn accent_kind(self) -> ModuleAccent {
        match self {
            TabId::Home => ModuleAccent::Home,
            TabId::Running => ModuleAccent::Running,
            TabId::Tools => ModuleAccent::Tools,
            TabId::Notes => ModuleAccent::Notes,
            TabId::Todo => ModuleAccent::Todo,
            TabId::Calendar => ModuleAccent::Calendar,
            TabId::Search => ModuleAccent::Search,
            TabId::Music => ModuleAccent::Music,
            TabId::Performance => ModuleAccent::Performance,
            TabId::Downloads => ModuleAccent::Downloads,
            TabId::ScreenTime => ModuleAccent::ScreenTime,
        }
    }

    /// Color de acento de la pestaña para tema oscuro o claro.
    pub const fn accent(self, is_light: bool) -> Rgba {
        crate::accents::module_accent(self.accent_kind(), is_light)
    }

    /// Tamaño de la isla (ancho, alto) en DIPs cuando la pestaña está activa.
    pub const fn size(self) -> (f32, f32) {
        match self {
            TabId::Home => (460.0, 288.0),
            TabId::Running => (480.0, 298.0),
            TabId::Tools => (680.0, 398.0),
            TabId::Notes => (620.0, 338.0),
            TabId::Todo => (600.0, 358.0),
            TabId::Calendar => (700.0, 398.0),
            TabId::Search => (560.0, 318.0),
            TabId::Music => (600.0, 278.0),
            TabId::Performance => (660.0, 398.0),
            TabId::Downloads => (660.0, 378.0),
            TabId::ScreenTime => (560.0, 318.0),
        }
    }
}

/// Tamaño y radio de la isla o pill en DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Shape {
    pub const fn new(width: f32, height: f32, radius: f32) -> Self {
        Self {
            width,
            height,
            radius,
        }
    }

    pub const COLLAPSED: Self = Self {
        width: 150.0,
        height: 34.0,
        radius: 17.0,
    };
    /// Tamaño de compatibilidad para `--snapshot` y tests; el shell usa [`Shape::for_tab`].
    pub const EXPANDED: Self = Self {
        width: 380.0,
        height: 250.0,
        radius: 28.0,
    };
    /// Pill pequeña y translúcida: único modo cerrado de la isla.
    pub const SLIM: Self = Self {
        width: 96.0,
        height: 24.0,
        radius: 12.0,
    };
    /// Muesca que cuelga del borde superior en pantalla completa (sin regiones).
    pub const NOTCH: Self = Self {
        width: 84.0,
        height: 10.0,
        radius: 6.0,
    };
    /// Tamaño de la isla para la pestaña: ancho y alto de la tabla, radio 28,
    /// con mínimo 460×278.
    pub fn for_tab(tab: TabId) -> Self {
        let (width, height) = tab.size();
        Self {
            width: width.max(MIN_TAB_WIDTH),
            height: height.max(MIN_TAB_HEIGHT),
            radius: TAB_RADIUS,
        }
    }

    /// Interpolación lineal componente a componente; `t` se limita a 0..=1.
    pub fn lerp(from: Self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            width: from.width + (to.width - from.width) * t,
            height: from.height + (to.height - from.height) * t,
            radius: from.radius + (to.radius - from.radius) * t,
        }
    }

    /// Radio efectivo sin pasar de media anchura ni media altura.
    pub fn corner_radius(&self) -> f32 {
        self.radius.min(self.width / 2.0).min(self.height / 2.0)
    }
}

/// Qué contenido dibuja [`draw`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Collapsed,
    Expanded,
    Slim,
    Notch,
}

/// Pestaña de la vista de contenido integrada para `draw` y `--snapshot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Tasks,
}

impl Tab {
    /// Equivalente en la fila de pestañas del shell.
    pub const fn tab_id(self) -> TabId {
        match self {
            Tab::Home => TabId::Home,
            Tab::Tasks => TabId::Running,
        }
    }
}

/// Tarea en curso tal como la muestra la isla.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskItem {
    /// Id de la tarea (se devuelve como `extra` en la región `TASK_CANCEL`).
    pub id: u64,
    pub title: String,
    /// Fracción 0..=1 o `None` si el avance es indeterminado.
    pub fraction: Option<f32>,
    /// Mensaje de estado opcional.
    pub message: Option<String>,
}

/// Textos ya traducidos que la app pasa a la isla.
#[derive(Clone, Copy, Debug)]
pub struct Texts<'a> {
    /// Etiqueta de la pestaña Inicio ("Inicio").
    pub home: &'a str,
    /// Etiqueta de la pestaña Tareas ("Tareas").
    pub tasks: &'a str,
    /// Texto cuando no hay tareas ("No hay tareas en curso").
    pub no_tasks: &'a str,
    /// Frase de apoyo cuando no hay tareas ni avisos.
    pub empty_hint: &'a str,
    /// Etiqueta del botón "Ver tareas" de la pestaña Inicio.
    pub view_tasks: &'a str,
    /// Etiqueta del botón para cancelar todas ("Cancelar todas").
    pub cancel_all: &'a str,
    /// Resumen de tareas activas ya formateado ("2 tareas activas").
    pub active_tasks: &'a str,
}

/// Datos de un fotograma para [`draw`], [`draw_home`] y [`draw_running`].
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// Hora formateada según la configuración.
    pub clock: &'a str,
    /// Fecha corta ("lun 24 dic") que acompaña a la hora en la pill cerrada.
    pub date: &'a str,
    /// Pestaña activa en la vista de compatibilidad (`draw`).
    pub tab: Tab,
    /// Tareas activas, de la más reciente a la más antigua; la primera es la que
    /// resume la pill cerrada.
    pub tasks: &'a [TaskItem],
    /// Aviso interno que sustituye a la hora en Collapsed/Slim y sale como tarjeta en Home.
    pub toast: Option<&'a str>,
    /// Fase 0..=1 para las barras indeterminadas.
    pub phase: f32,
    /// Fracción suavizada 0..=1 de la primera tarea para la barra cerrada; `None`
    /// usa la fracción cruda de la tarea (indeterminada si tampoco la tiene).
    pub bar_progress: Option<f32>,
    pub texts: Texts<'a>,
}

/// Estado visual de la cabecera del shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellView<'a> {
    /// Pestaña activa.
    pub active: TabId,
    /// Pestaña bajo el puntero (hover), si la hay.
    pub hover: Option<TabId>,
    /// Título del apartado activo, ya traducido.
    pub title: &'a str,
    /// Progreso 0..=1 de la animación de entrada del título.
    pub title_anim: f32,
}

impl<'a> ShellView<'a> {
    pub const fn new(active: TabId) -> Self {
        Self {
            active,
            hover: None,
            title: "",
            title_anim: 1.0,
        }
    }
}

/// Opacidad 0..=255 del título para un progreso 0..=1; valores no finitos se tratan como 1.
fn title_alpha(anim: f32) -> u8 {
    let anim = if anim.is_finite() {
        anim.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (anim * 255.0).round() as u8
}

/// Rect del título centrado en la fila superior; al entrar baja hasta 3 DIP.
fn title_rect(shape_width: f32, anim: f32) -> Rect {
    let anim = if anim.is_finite() {
        anim.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let x = CONTENT_X.min(shape_width / 2.0);
    let w = (shape_width - x * 2.0).max(0.0);
    Rect::new(x, TITLE_Y + (1.0 - anim) * TITLE_SLIDE, w, TITLE_H)
}

/// Devuelve `(x_inicial, paso)` de la fila de pestañas. La fila se centra en el
/// espacio libre entre el margen izquierdo (44) y el reservado a los botones (84).
fn tab_row(shape_width: f32) -> (f32, f32) {
    let count = TABS.len() as f32;
    let free = (shape_width - SIDE_LEFT - SIDE_RIGHT).max(0.0);
    let step = (free / count).min(TAB_STEP_MAX);
    let start = SIDE_LEFT + (free - step * count).max(0.0) / 2.0;
    (start, step)
}

/// Área de contenido de la isla debajo de la cabecera.
fn content_area(shape: Shape) -> Rect {
    Rect::new(
        CONTENT_X,
        CONTENT_Y,
        (shape.width - CONTENT_X * 2.0).max(0.0),
        (shape.height - CONTENT_Y - 10.0).max(0.0),
    )
}

/// La forma reducida (`SLIM`) usa el vidrio más apagado.
fn is_slim(shape: Shape) -> bool {
    shape.width <= Shape::SLIM.width + 1.0 && shape.height <= Shape::SLIM.height + 1.0
}

/// Fondo de vidrio: borde de 1 DIP, degradado vertical y brillo superior.
fn draw_island_glass(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    dim: bool,
) -> Result<()> {
    if shape.width <= 0.0 || shape.height <= 0.0 {
        return Ok(());
    }
    let bounds = Rect::new(0.0, 0.0, shape.width, shape.height);
    let radius = shape.corner_radius();
    let (top, bottom, border) = if dim {
        (
            theme.surface_top.with_alpha(150),
            theme.surface_bottom.with_alpha(136),
            theme
                .border
                .with_alpha(theme.border.3.saturating_sub(14).max(18)),
        )
    } else {
        (theme.surface_top, theme.surface_bottom, theme.border)
    };
    painter.rounded_rect(bounds, radius, border)?;
    let inset = 1.0_f32
        .min(radius)
        .min(shape.width / 2.0)
        .min(shape.height / 2.0);
    let inner = Rect::new(
        inset,
        inset,
        (shape.width - inset * 2.0).max(0.0),
        (shape.height - inset * 2.0).max(0.0),
    );
    if inner.w > 0.0 && inner.h > 0.0 {
        let inner_radius = (radius - inset).max(0.0);
        painter.linear_gradient(inner, inner_radius, &[(0.0, top), (1.0, bottom)])?;
        widgets::sheen(painter, inner, inner_radius)?;
    }
    Ok(())
}

/// Dibuja la cabecera completa de la isla (vidrio, título del apartado, pestañas y
/// botones) y devuelve el área de contenido del panel activo, en coordenadas de la isla.
///
/// La app dibuja el panel con `push_clip(area)` y
/// `with_translate(area.x, area.y, ...)`; las regiones registradas dentro quedan en
/// coordenadas de la isla.
pub fn draw_shell(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &ShellView<'_>,
) -> Result<Rect> {
    draw_island_glass(painter, theme, shape, is_slim(shape))?;
    draw_title(painter, theme, shape, view)?;
    draw_tab_row(painter, theme, shape, view)?;
    draw_buttons(painter, theme, shape)?;
    Ok(content_area(shape))
}

/// Título del apartado activo en la fila superior; aparece con opacidad y un leve
/// deslizamiento según `title_anim`. No registra región.
fn draw_title(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &ShellView<'_>,
) -> Result<()> {
    let text = view.title.trim();
    let alpha = title_alpha(view.title_anim);
    if text.is_empty() || alpha == 0 {
        return Ok(());
    }
    let rect = title_rect(shape.width, view.title_anim);
    if rect.w <= 0.0 {
        return Ok(());
    }
    let fitted = fit_text(painter, text, TITLE_SIZE, TITLE_WEIGHT, rect.w);
    painter.text(
        &fitted,
        rect,
        TextStyle::new(
            TITLE_SIZE,
            TITLE_WEIGHT,
            theme.text.with_alpha(alpha),
            Align::Center,
        ),
    )
}

fn draw_tab_row(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &ShellView<'_>,
) -> Result<()> {
    let (start_x, step) = tab_row(shape.width);
    if step <= 0.0 {
        return Ok(());
    }
    for (index, tab) in TABS.iter().enumerate() {
        let x = start_x + step * index as f32;
        let cell = Rect::new(x, ROW_Y, step, ROW_H);
        let active = *tab == view.active;
        let hovered = view.hover == Some(*tab);
        let accent = tab.accent(theme.is_light);
        let box_w = TAB_BOX_W.min(step);
        let bx = x + (step - box_w) / 2.0;
        let icon_rect = Rect::new(x, TAB_ICON_Y, step, TAB_ICON_H);
        if active {
            painter.rounded_rect(
                Rect::new(bx, TAB_BOX_Y, box_w, TAB_BOX_H),
                TAB_BOX_R,
                accent.with_alpha(TAB_ACTIVE_ALPHA),
            )?;
            let glyph_color = if hovered { theme.text } else { accent };
            painter.icon(
                tab.glyph(),
                icon_rect,
                TAB_ICON_SIZE,
                glyph_color,
                Align::Center,
            )?;
            painter.rounded_rect(
                Rect::new(x + (step - TAB_DOT) / 2.0, TAB_DOT_Y, TAB_DOT, TAB_DOT),
                TAB_DOT / 2.0,
                accent,
            )?;
        } else {
            if hovered {
                painter.rounded_rect(
                    Rect::new(bx, TAB_BOX_Y, box_w, TAB_BOX_H),
                    TAB_BOX_R,
                    theme.glass_hover,
                )?;
            }
            let glyph_color = if hovered { theme.text } else { theme.muted };
            painter.icon(
                tab.glyph(),
                icon_rect,
                TAB_ICON_SIZE,
                glyph_color,
                Align::Center,
            )?;
        }
        painter.region_with(TAB, cell, index as u64);
    }
    Ok(())
}

fn draw_buttons(painter: &mut Painter<'_>, theme: &Theme, shape: Shape) -> Result<()> {
    let close = Rect::new(
        shape.width - BUTTON_RIGHT - BUTTON_SIZE,
        BUTTON_Y,
        BUTTON_SIZE,
        BUTTON_SIZE,
    );
    let settings = Rect::new(
        close.x - BUTTON_GAP - BUTTON_SIZE,
        BUTTON_Y,
        BUTTON_SIZE,
        BUTTON_SIZE,
    );
    draw_icon_button(painter, theme, SETTINGS, settings, ICON_SETTINGS)?;
    draw_icon_button(painter, theme, COLLAPSE, close, ICON_CLOSE)?;
    Ok(())
}

fn draw_icon_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
) -> Result<()> {
    painter.rounded_rect(rect, BUTTON_R, theme.glass)?;
    painter.icon(glyph, rect, 14.0, theme.muted, Align::Center)?;
    painter.region(id, rect);
    Ok(())
}

/// Dibuja la isla con `--snapshot` y pruebas: pill compacta (`Slim`), muesca,
/// pill heredada (`Collapsed`) o vista expandida con Inicio/Tareas dentro del shell.
pub fn draw(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    content: Content,
    view: &View<'_>,
) -> Result<()> {
    match content {
        Content::Expanded => draw_expanded(painter, theme, shape, view),
        Content::Notch => draw_notch(painter, theme, shape, view),
        Content::Collapsed | Content::Slim => {
            let slim = content == Content::Slim || is_slim(shape);
            draw_island_glass(painter, theme, shape, slim)?;
            let accent = theme.load;
            if content == Content::Slim {
                draw_slim(painter, theme, shape, view, accent)?;
            } else {
                draw_collapsed(painter, theme, shape, view, accent)?;
            }
            painter.region(TOGGLE, Rect::new(0.0, 0.0, shape.width, shape.height));
            Ok(())
        }
    }
}

fn draw_expanded(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    let title = match view.tab {
        Tab::Home => view.texts.home,
        Tab::Tasks => view.texts.tasks,
    };
    let shell = ShellView {
        active: view.tab.tab_id(),
        hover: None,
        title,
        title_anim: 1.0,
    };
    let area = draw_shell(painter, theme, shape, &shell)?;
    if area.w <= 0.0 || area.h <= 0.0 {
        return Ok(());
    }
    painter.push_clip(area);
    let result = painter.with_translate(area.x, area.y, |painter| match view.tab {
        Tab::Home => draw_home(painter, theme, (area.w, area.h), view),
        Tab::Tasks => draw_running(painter, theme, (area.w, area.h), view),
    });
    painter.pop_clip();
    result
}

/// Porcentaje legible de una fracción 0..=1.
fn percent_label(fraction: f32) -> String {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    format!("{}%", (fraction * 100.0).round() as i32)
}

/// Recorta `text` con puntos suspensivos si no cabe en `max_width` con el estilo dado.
fn fit_text(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text(&candidate, size, weight) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted: String = chars[..low].iter().collect();
    fitted.push('…');
    fitted
}

/// Mensaje no vacío de una tarea, si lo tiene.
fn task_message(task: &TaskItem) -> Option<&str> {
    task.message.as_deref().filter(|text| !text.is_empty())
}

/// Resumen "+N" cuando hay más tareas que filas visibles.
fn hidden_tasks(total: usize, visible: usize) -> Option<String> {
    (total > visible).then(|| format!("+{}", total - visible))
}

/// Franja inferior fina recortada por las esquinas redondeadas de la pill.
fn bottom_bar_rect(shape: Shape, thickness: f32) -> Rect {
    let h = thickness.clamp(0.0, shape.height);
    let radius = shape.corner_radius();
    let dy = (radius - h).max(0.0);
    let half = (radius * radius - dy * dy).max(0.0).sqrt();
    let inset = (radius - half).max(0.0);
    Rect::new(
        inset,
        shape.height - h,
        (shape.width - inset * 2.0).max(0.0),
        h,
    )
}

/// Fracción de la barra inferior: la suavizada por la app si la hay; si no, la cruda.
fn bar_fraction(view: &View<'_>, task: &TaskItem) -> Option<f32> {
    view.bar_progress.or(task.fraction)
}

/// Barra de progreso translúcida de la pill: rellena o deslizante sin fracción.
fn bar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    fraction: Option<f32>,
    phase: f32,
    color: Rgba,
) -> Result<()> {
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.glass_strong)?;
    let (start, len) = match fraction {
        Some(value) => (
            0.0,
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            },
        ),
        None => {
            let w = 0.34;
            let p = if phase.is_finite() {
                phase.rem_euclid(1.0)
            } else {
                0.0
            };
            (p * (1.0 + w) - w, w)
        }
    };
    if len <= 0.0 {
        return Ok(());
    }
    let x = rect.x + rect.w * start.max(0.0);
    let end = rect.x + rect.w * (start + len).min(1.0);
    let w = (end - x).max(0.0);
    if w > 0.4 {
        let r = radius.min(w / 2.0).min(rect.h / 2.0);
        painter.rounded_rect(Rect::new(x, rect.y, w, rect.h), r, color)?;
    }
    Ok(())
}

fn draw_collapsed(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
    accent: Rgba,
) -> Result<()> {
    let width = shape.width;
    let h = shape.height;
    match view.toast.filter(|text| !text.is_empty()) {
        Some(toast) => {
            let layout = Rect::new(12.0, 0.0, (width - 24.0).max(0.0), h);
            let text = fit_text(painter, toast, 12.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(12.5, 600, theme.text, Align::Center),
            )?;
        }
        None => {
            let has_clock = !view.clock.is_empty();
            let has_date = !view.date.is_empty();
            if has_clock && has_date {
                // Hora y fecha centradas como un solo grupo.
                let clock_size = 14.5;
                let date_size = 11.5;
                let w_clock = painter.measure_text(view.clock, clock_size, 600);
                let w_date = painter.measure_text(view.date, date_size, 500);
                let gap = 8.0;
                let total = w_clock + gap + w_date;
                let x = ((width - total) / 2.0).max(8.0);
                painter.text(
                    view.clock,
                    Rect::new(x, 0.0, w_clock + 2.0, h),
                    TextStyle::new(clock_size, 600, theme.text, Align::Left),
                )?;
                painter.text(
                    view.date,
                    Rect::new(x + w_clock + gap, 0.0, w_date + 2.0, h),
                    TextStyle::new(date_size, 500, theme.muted, Align::Left),
                )?;
            } else if has_clock {
                painter.text(
                    view.clock,
                    Rect::new(0.0, 0.0, width, h),
                    TextStyle::new(14.5, 600, theme.text, Align::Center),
                )?;
            } else if has_date {
                painter.text(
                    view.date,
                    Rect::new(0.0, 0.0, width, h),
                    TextStyle::new(11.5, 500, theme.muted, Align::Center),
                )?;
            }
        }
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            bar_fraction(view, task),
            view.phase,
            accent,
        )?;
    }
    Ok(())
}

/// Rectángulos de la muesca: exterior, relleno interior y radio efectivo.
/// Ambos rectángulos se extienden por encima del borde (y negativa) para que las
/// esquinas superiores queden rectas y solo se redondeen las inferiores.
fn notch_rects(shape: Shape) -> (Rect, Rect, f32) {
    let r = shape.corner_radius();
    let outer = Rect::new(0.0, -r, shape.width, shape.height + r);
    let inset = 0.8_f32
        .min(r)
        .min(shape.width / 2.0)
        .min(shape.height / 2.0);
    let inner = Rect::new(
        inset,
        -r - 1.0,
        (shape.width - inset * 2.0).max(0.0),
        shape.height + r + 1.0 - inset,
    );
    (outer, inner, (r - inset).max(0.0))
}

/// Muesca pegada al borde superior en pantalla completa: vidrio plano, borde
/// fino y, debajo, barra de carga o punto. No registra regiones y ignora el aviso.
fn draw_notch(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
) -> Result<()> {
    if shape.width <= 0.0 || shape.height <= 0.0 {
        return Ok(());
    }
    let r = shape.corner_radius();
    let (outer, inner, inner_radius) = notch_rects(shape);
    painter.rounded_rect(outer, r, theme.border)?;
    if inner.w > 0.0 && inner.h > 0.0 {
        painter.rounded_rect(inner, inner_radius, theme.surface_top)?;
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            bar_fraction(view, task),
            view.phase,
            theme.load,
        )?;
    } else {
        let dot = 4.0_f32.min(shape.width).min(shape.height);
        painter.rounded_rect(
            Rect::new(
                (shape.width - dot) / 2.0,
                (shape.height - dot) / 2.0,
                dot,
                dot,
            ),
            dot / 2.0,
            theme.muted,
        )?;
    }
    Ok(())
}

fn draw_slim(
    painter: &mut Painter<'_>,
    theme: &Theme,
    shape: Shape,
    view: &View<'_>,
    accent: Rgba,
) -> Result<()> {
    let width = shape.width;
    let h = shape.height;
    let clock_style = TextStyle::new(11.5, 500, theme.text.with_alpha(220), Align::Center);
    match view.toast.filter(|text| !text.is_empty()) {
        Some(toast) => {
            let layout = Rect::new(4.0, 0.0, (width - 8.0).max(0.0), shape.height);
            let text = fit_text(painter, toast, 10.5, 600, layout.w);
            painter.text(
                &text,
                layout,
                TextStyle::new(10.5, 600, theme.text, Align::Center),
            )?;
        }
        None => {
            let has_clock = !view.clock.is_empty();
            let has_date = !view.date.is_empty();
            let clock_size = 11.5;
            let date_size = 9.5;
            let gap = 4.0;
            let w_clock = if has_clock {
                painter.measure_text(view.clock, clock_size, 500)
            } else {
                0.0
            };
            let w_date = if has_date {
                painter.measure_text(view.date, date_size, 500)
            } else {
                0.0
            };
            if has_clock && has_date && w_clock + gap + w_date <= Shape::SLIM.width - 8.0 {
                // Hora y fecha centradas como un solo grupo.
                let total = w_clock + gap + w_date;
                let x = ((width - total) / 2.0).max(4.0);
                painter.text(
                    view.clock,
                    Rect::new(x, 0.0, w_clock + 2.0, h),
                    TextStyle::new(clock_size, 500, theme.text.with_alpha(220), Align::Left),
                )?;
                painter.text(
                    view.date,
                    Rect::new(x + w_clock + gap, 0.0, w_date + 2.0, h),
                    TextStyle::new(date_size, 500, theme.muted, Align::Left),
                )?;
            } else if has_clock {
                painter.text(view.clock, Rect::new(0.0, 0.0, width, h), clock_style)?;
            } else if has_date {
                painter.text(
                    view.date,
                    Rect::new(0.0, 0.0, width, h),
                    TextStyle::new(date_size, 500, theme.muted, Align::Center),
                )?;
            }
        }
    }
    if let Some(task) = view.tasks.first() {
        bar(
            painter,
            theme,
            bottom_bar_rect(shape, 2.0),
            bar_fraction(view, task),
            view.phase,
            accent,
        )?;
    }
    Ok(())
}

/// Pestaña Inicio dibujada en coordenadas locales dentro del área de contenido.
///
/// Muestra la primera tarea activa sobre una tarjeta de vidrio (o el estado vacío),
/// el aviso interno como tarjeta y registra `VIEW_TASKS` en el botón "Ver tareas".
pub fn draw_home(
    painter: &mut Painter<'_>,
    theme: &Theme,
    size: (f32, f32),
    view: &View<'_>,
) -> Result<()> {
    let (width, height) = size;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Ok(());
    }
    let accent = theme.load;
    let card_h = HOME_CARD_H.min(height);
    let card = Rect::new(0.0, 0.0, width, card_h);
    widgets::glass_card(painter, theme, card, 14.0, None)?;
    if let Some(task) = view.tasks.first() {
        let pct = task
            .fraction
            .filter(|value| value.is_finite())
            .map(percent_label)
            .unwrap_or_else(|| "…".to_string());
        let inner_w = (width - 32.0).max(0.0);
        let pct_w = 64.0_f32.min(inner_w);
        let title_w = (inner_w - pct_w - 8.0).max(0.0);
        let title = fit_text(painter, &task.title, 15.0, 600, title_w);
        painter.text(
            &title,
            Rect::new(16.0, 14.0, title_w, 26.0),
            TextStyle::new(15.0, 600, theme.text, Align::Left),
        )?;
        painter.text(
            &pct,
            Rect::new(width - 16.0 - pct_w, 14.0, pct_w, 26.0),
            TextStyle::new(14.0, 700, accent, Align::Right),
        )?;
        bar(
            painter,
            theme,
            Rect::new(16.0, 48.0, inner_w, 6.0),
            task.fraction,
            view.phase,
            accent,
        )?;
        let label = view.texts.view_tasks;
        let button_w = (painter.measure_text(label, 12.0, 600) + 46.0)
            .max(104.0)
            .min(inner_w);
        let button_h = 28.0_f32.min((card_h - 66.0).max(0.0));
        let button = Rect::new(
            (width - 16.0 - button_w).max(0.0),
            66.0_f32.min((card_h - button_h).max(0.0)),
            button_w,
            button_h,
        );
        let info_w = (width - 32.0 - button_w - 8.0).max(0.0);
        painter.text(
            view.texts.active_tasks,
            Rect::new(16.0, button.y, info_w, button.h),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
        if button.w > 0.0 && button.h > 0.0 {
            let radius = button.h / 2.0;
            painter.rounded_rect(button, radius, theme.glass_strong)?;
            widgets::sheen(painter, button, radius)?;
            painter.round_rect_stroke(button, radius, 1.0, theme.border)?;
            painter.text(
                label,
                Rect::new(button.x, button.y, (button.w - 14.0).max(0.0), button.h),
                TextStyle::new(12.0, 600, theme.text, Align::Center),
            )?;
            painter.icon(
                ICON_RIGHT,
                Rect::new(button.x + button.w - 26.0, button.y, 14.0, button.h),
                10.0,
                theme.text,
                Align::Center,
            )?;
            painter.region(VIEW_TASKS, button);
        }
    } else {
        let side = 38.0_f32.min(card_h);
        let circle = Rect::new(18.0_f32.min(width), (card_h - side) / 2.0, side, side);
        painter.rounded_rect(circle, side / 2.0, accent.with_alpha(46))?;
        painter.icon(ICON_CHECK, circle, 16.0, accent, Align::Center)?;
        let text_x = 70.0_f32.min(width);
        let text_w = (width - text_x - 16.0).max(0.0);
        painter.text(
            view.texts.no_tasks,
            Rect::new(text_x, card_h / 2.0 - 21.0, text_w, 24.0),
            TextStyle::new(15.0, 600, theme.text, Align::Left),
        )?;
        let hint = fit_text(painter, view.texts.empty_hint, 11.5, 500, text_w);
        painter.text(
            &hint,
            Rect::new(text_x, card_h / 2.0 + 5.0, text_w, 18.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
    }

    if let Some(toast) = view.toast.filter(|text| !text.is_empty()) {
        let y = card_h + HOME_TOAST_GAP;
        if y + TOAST_H <= height + 0.5 {
            let toast_card = Rect::new(0.0, y, width, TOAST_H);
            widgets::glass_card(painter, theme, toast_card, 14.0, None)?;
            painter.icon(
                ICON_INFO,
                Rect::new(14.0, y, 16.0, TOAST_H),
                13.0,
                theme.accent,
                Align::Left,
            )?;
            let text_w = (width - 38.0 - 14.0).max(0.0);
            let fitted = fit_text(painter, toast, 12.5, 600, text_w);
            painter.text(
                &fitted,
                Rect::new(38.0, y, text_w, TOAST_H),
                TextStyle::new(12.5, 600, theme.text, Align::Left),
            )?;
        }
    }
    Ok(())
}

/// Pestaña Tareas en curso dibujada en coordenadas locales dentro del área de contenido.
///
/// Cada tarea es una tarjeta de vidrio con porcentaje y barra en el acento turquesa de
/// Running, botón de cancelar (`TASK_CANCEL`, `extra = id`) y pie con `CANCEL_ALL`.
pub fn draw_running(
    painter: &mut Painter<'_>,
    theme: &Theme,
    size: (f32, f32),
    view: &View<'_>,
) -> Result<()> {
    let (width, height) = size;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Ok(());
    }
    let accent = theme.load;
    if view.tasks.is_empty() {
        let card_h = 148.0_f32.min(height);
        let card = Rect::new(0.0, 0.0, width, card_h);
        widgets::glass_card(painter, theme, card, 14.0, None)?;
        let side = 38.0_f32.min(card_h);
        let circle = Rect::new(
            ((width - side) / 2.0).max(0.0),
            (card_h - 96.0).max(0.0) / 2.0 + 8.0,
            side,
            side,
        );
        painter.rounded_rect(circle, side / 2.0, accent.with_alpha(46))?;
        painter.icon(ICON_CHECK, circle, 16.0, accent, Align::Center)?;
        let no_tasks_y = (circle.y + side + 8.0).min((card_h - 44.0).max(0.0));
        painter.text(
            view.texts.no_tasks,
            Rect::new(12.0, no_tasks_y, (width - 24.0).max(0.0), 22.0),
            TextStyle::new(15.0, 600, theme.text, Align::Center),
        )?;
        let hint = fit_text(
            painter,
            view.texts.empty_hint,
            11.5,
            500,
            (width - 40.0).max(0.0),
        );
        painter.text(
            &hint,
            Rect::new(20.0, no_tasks_y + 24.0, (width - 40.0).max(0.0), 18.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Center),
        )?;
        return Ok(());
    }

    let footer_y = (height - FOOTER_H).max(0.0);
    let available = (footer_y - FOOTER_GAP).max(0.0);
    let fit_rows = (((available + CARD_GAP) / (CARD_H + CARD_GAP)).floor() as usize).max(1);
    let rows = view.tasks.len().min(MAX_TASK_ROWS).min(fit_rows);
    for (index, task) in view.tasks.iter().take(rows).enumerate() {
        let y = index as f32 * (CARD_H + CARD_GAP);
        let card = Rect::new(0.0, y, width, CARD_H);
        widgets::glass_card(painter, theme, card, 14.0, None)?;
        let right_w = 24.0 + 8.0 + 44.0;
        let text_w = (width - 12.0 - 12.0 - right_w - 6.0).max(0.0);
        let title = fit_text(painter, &task.title, 13.0, 600, text_w);
        painter.text(
            &title,
            Rect::new(12.0, y + 4.0, text_w, 21.0),
            TextStyle::new(13.0, 600, theme.text, Align::Left),
        )?;
        if let Some(fraction) = task.fraction.filter(|value| value.is_finite()) {
            let pct = percent_label(fraction);
            painter.text(
                &pct,
                Rect::new(width - 12.0 - right_w, y + 4.0, 44.0, 21.0),
                TextStyle::new(11.5, 600, accent, Align::Right),
            )?;
        }
        let cancel = Rect::new(width - 12.0 - 24.0, y + 4.0, 24.0, 24.0);
        painter.rounded_rect(cancel, 8.0, theme.glass_strong)?;
        painter.icon(ICON_CLOSE, cancel, 10.5, theme.muted, Align::Center)?;
        painter.region_with(TASK_CANCEL, cancel, task.id);
        if let Some(message) = task_message(task) {
            let sub = fit_text(painter, message, 11.0, 500, text_w);
            painter.text(
                &sub,
                Rect::new(12.0, y + 23.0, text_w, 16.0),
                TextStyle::new(11.0, 500, theme.muted, Align::Left),
            )?;
        }
        bar(
            painter,
            theme,
            Rect::new(12.0, y + CARD_H - 5.0, (width - 24.0).max(0.0), 2.5),
            task.fraction,
            view.phase,
            accent,
        )?;
    }

    let button_w = (painter.measure_text(view.texts.cancel_all, 12.0, 600) + 34.0)
        .max(100.0)
        .min(width);
    let button = Rect::new(0.0, footer_y, button_w, FOOTER_H);
    painter.rounded_rect(button, FOOTER_H / 2.0, theme.glass)?;
    painter.round_rect_stroke(button, FOOTER_H / 2.0, 1.0, theme.border)?;
    painter.text(
        view.texts.cancel_all,
        button,
        TextStyle::new(12.0, 600, theme.danger, Align::Center),
    )?;
    painter.region(CANCEL_ALL, button);
    if let Some(more) = hidden_tasks(view.tasks.len(), rows) {
        painter.text(
            &more,
            Rect::new((width - 50.0).max(0.0), footer_y, 50.0, FOOTER_H),
            TextStyle::new(11.5, 600, theme.muted, Align::Right),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formas_base() {
        assert_eq!(Shape::COLLAPSED.width, 150.0);
        assert_eq!(Shape::COLLAPSED.height, 34.0);
        assert_eq!(Shape::COLLAPSED.corner_radius(), 17.0);
        assert_eq!(Shape::SLIM.width, 96.0);
        assert_eq!(Shape::SLIM.height, 24.0);
        assert_eq!(Shape::SLIM.corner_radius(), 12.0);
        assert_eq!(Shape::NOTCH.width, 84.0);
        assert_eq!(Shape::NOTCH.height, 10.0);
        assert_eq!(Shape::NOTCH.radius, 6.0);
        // El radio efectivo se limita a media altura (5).
        assert_eq!(Shape::NOTCH.corner_radius(), 5.0);
        assert_eq!(Shape::EXPANDED.width, 380.0);
        assert_eq!(Shape::EXPANDED.height, 250.0);
        assert_eq!(Shape::EXPANDED.corner_radius(), 28.0);
    }

    #[test]
    fn shape_for_tab_usa_la_tabla_y_minimos() {
        let esperados = [
            (TabId::Home, 460.0, 288.0),
            (TabId::Running, 480.0, 298.0),
            (TabId::Tools, 680.0, 398.0),
            (TabId::Notes, 620.0, 338.0),
            (TabId::Todo, 600.0, 358.0),
            (TabId::Calendar, 700.0, 398.0),
            (TabId::Search, 560.0, 318.0),
            (TabId::Music, 600.0, 278.0),
            (TabId::Performance, 660.0, 398.0),
            (TabId::Downloads, 660.0, 378.0),
            (TabId::ScreenTime, 560.0, 318.0),
        ];
        for (tab, width, height) in esperados {
            assert_eq!(tab.size(), (width, height), "{tab:?}");
            let shape = Shape::for_tab(tab);
            assert_eq!(shape.width, width.max(460.0), "{tab:?}");
            assert_eq!(shape.height, height.max(MIN_TAB_HEIGHT), "{tab:?}");
            assert_eq!(shape.radius, 28.0, "{tab:?}");
            assert_eq!(shape.corner_radius(), 28.0, "{tab:?}");
            assert!(shape.width >= 460.0 && shape.height >= MIN_TAB_HEIGHT);
        }
    }

    #[test]
    fn tabs_completas_con_glifo_y_acento() {
        assert_eq!(TABS.len(), 11);
        let mut unicos = std::collections::HashSet::new();
        let mut glifos = std::collections::HashSet::new();
        let mut acentos = std::collections::HashSet::new();
        for tab in TABS {
            assert!(unicos.insert(*tab));
            let glyph = tab.glyph();
            assert_eq!(glyph.chars().count(), 1, "{tab:?}");
            assert!(
                glyph
                    .chars()
                    .all(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch))
            );
            assert!(glifos.insert(glyph), "glifo repetido en {tab:?}");
            assert_ne!(tab.accent(false), tab.accent(true), "{tab:?}");
            assert_eq!(tab.accent(false).3, 255);
            assert!(acentos.insert(tab.accent_kind()));
            assert_eq!(
                tab.accent(false),
                crate::accents::module_accent(tab.accent_kind(), false)
            );
        }
        // Ajustes no es pestaña de la fila.
        assert!(!acentos.contains(&ModuleAccent::Settings));
        assert_eq!(Tab::Home.tab_id(), TabId::Home);
        assert_eq!(Tab::Tasks.tab_id(), TabId::Running);
    }

    #[test]
    fn fila_de_pestanas_cabe_entre_margenes_y_botones() {
        let count = TABS.len() as f32;
        for tab in TABS {
            let shape = Shape::for_tab(*tab);
            let (start, step) = tab_row(shape.width);
            // El paso coincide con la fórmula del informe.
            let esperado = ((shape.width - 44.0 - 84.0) / count).min(32.0);
            assert!((step - esperado).abs() < 0.001);
            assert!(step > 28.0, "{tab:?}: paso {step}");
            // Las cajas de 26 de cada celda no pisan el botón de ajustes.
            let settings_x = shape.width - 14.0 - 32.0 - 8.0 - 32.0;
            let last = start + step * (count - 1.0);
            let box_right = last + (step - step.min(TAB_BOX_W)) / 2.0 + step.min(TAB_BOX_W);
            assert!(
                box_right <= settings_x,
                "{tab:?}: {box_right} > {settings_x}"
            );
            assert!(start >= 44.0 - 0.001);
        }
        // Fila de 34 DIP desde y = 24, con la caja y el punto dentro de la celda.
        const {
            assert!(TITLE_Y + TITLE_H <= ROW_Y);
            assert!(ROW_Y + ROW_H < CONTENT_Y);
            assert!(TAB_DOT_Y + TAB_DOT <= ROW_Y + ROW_H);
            assert!(TAB_BOX_Y + TAB_BOX_H <= ROW_Y + ROW_H);
        }
    }

    #[test]
    fn area_de_contenido() {
        assert_eq!(CONTENT_X, 16.0);
        assert_eq!(CONTENT_Y, 64.0);
        let home = content_area(Shape::for_tab(TabId::Home));
        assert_eq!(home, Rect::new(16.0, 64.0, 428.0, 214.0));
        let music = content_area(Shape::for_tab(TabId::Music));
        assert_eq!(music, Rect::new(16.0, 64.0, 568.0, 204.0));
        let cal = content_area(Shape::for_tab(TabId::Calendar));
        assert_eq!(cal, Rect::new(16.0, 64.0, 668.0, 324.0));
        let tiny = content_area(Shape::new(20.0, 40.0, 10.0));
        assert_eq!(tiny.w, 0.0);
        assert_eq!(tiny.h, 0.0);
    }

    #[test]
    fn titulo_animado_y_sin_region() {
        assert_eq!(title_alpha(0.0), 0);
        assert_eq!(title_alpha(0.5), 128);
        assert_eq!(title_alpha(1.0), 255);
        assert_eq!(title_alpha(-2.0), 0);
        assert_eq!(title_alpha(3.0), 255);
        assert_eq!(title_alpha(f32::NAN), 255);
        let final_rect = title_rect(460.0, 1.0);
        assert_eq!(final_rect, Rect::new(16.0, 4.0, 428.0, 18.0));
        let inicio = title_rect(460.0, 0.0);
        assert_eq!(inicio.y, 7.0);
        assert!(inicio.y > final_rect.y);
        assert_eq!(title_rect(460.0, 0.5).y, 5.5);
        // El título queda por encima de las pestañas y del contenido.
        assert!(final_rect.y + final_rect.h <= ROW_Y);
        const {
            assert!(ROW_Y + ROW_H <= CONTENT_Y);
        }
    }

    #[test]
    fn hit_test_de_pestanas_y_botones() {
        // Filas de la cabecera tal como las usa draw_shell.
        let shape = Shape::for_tab(TabId::Tools);
        let (start, step) = tab_row(shape.width);
        for (index, _) in TABS.iter().enumerate() {
            let left = start + step * index as f32;
            let center = left + step / 2.0;
            assert!(center >= 44.0 && center <= shape.width - 84.0);
        }
        let close = Rect::new(shape.width - 14.0 - 32.0, 24.0, 32.0, 32.0);
        let settings = Rect::new(close.x - 8.0 - 32.0, 24.0, 32.0, 32.0);
        assert!(settings.x >= 0.0);
        assert!(close.x + close.w <= shape.width - 14.0 + 0.001);
        assert!(!settings.contains(close.x, 34.0));
    }

    #[test]
    fn shell_view_nueva() {
        let view = ShellView::new(TabId::Music);
        assert_eq!(view.active, TabId::Music);
        assert_eq!(view.hover, None);
        assert_eq!(view.title, "");
        assert_eq!(view.title_anim, 1.0);
    }

    #[test]
    fn lerp_interpola_y_limita() {
        let mid = Shape::lerp(Shape::COLLAPSED, Shape::EXPANDED, 0.5);
        assert_eq!(mid.width, 265.0);
        assert_eq!(mid.height, 142.0);
        assert_eq!(mid.radius, 22.5);
        assert_eq!(
            Shape::lerp(Shape::SLIM, Shape::COLLAPSED, -1.0),
            Shape::SLIM
        );
        assert_eq!(
            Shape::lerp(Shape::SLIM, Shape::COLLAPSED, 2.0),
            Shape::COLLAPSED
        );
    }

    #[test]
    fn porcentaje_legible_y_redondeado() {
        assert_eq!(percent_label(0.0), "0%");
        assert_eq!(percent_label(0.456), "46%");
        assert_eq!(percent_label(1.0), "100%");
        assert_eq!(percent_label(1.7), "100%");
        assert_eq!(percent_label(-0.2), "0%");
        assert_eq!(percent_label(f32::NAN), "0%");
    }

    #[test]
    fn mensaje_vacio_se_ignora() {
        let task = TaskItem {
            id: 1,
            title: "Convertir".into(),
            fraction: Some(0.5),
            message: Some("Mitad".into()),
        };
        assert_eq!(task_message(&task), Some("Mitad"));
        let task = TaskItem {
            message: Some(String::new()),
            ..task
        };
        assert_eq!(task_message(&task), None);
        let task = TaskItem {
            message: None,
            ..task
        };
        assert_eq!(task_message(&task), None);
    }

    #[test]
    fn resumen_de_tareas_ocultas() {
        assert_eq!(hidden_tasks(3, 3), None);
        assert_eq!(hidden_tasks(2, 3), None);
        assert_eq!(hidden_tasks(5, 3).as_deref(), Some("+2"));
        assert_eq!(hidden_tasks(7, 4).as_deref(), Some("+3"));
    }

    #[test]
    fn barra_inferior_respeta_las_esquinas() {
        let bar = bottom_bar_rect(Shape::COLLAPSED, 2.0);
        assert_eq!(bar.y, 32.0);
        assert_eq!(bar.h, 2.0);
        assert!((bar.x - 9.0).abs() < 0.01);
        assert!((bar.w - 132.0).abs() < 0.01);

        let slim = bottom_bar_rect(Shape::SLIM, 2.0);
        assert!((slim.x - 5.37).abs() < 0.02);
        assert!((slim.w - 85.26).abs() < 0.02);

        let tiny = bottom_bar_rect(Shape::SLIM, 40.0);
        assert_eq!(tiny.h, 24.0);
        assert!(tiny.x.abs() < 0.001);
        assert!((tiny.w - 96.0).abs() < 0.001);
    }

    #[test]
    fn muesca_se_extiende_arriba_y_redondea_solo_abajo() {
        let (outer, inner, inner_radius) = notch_rects(Shape::NOTCH);
        assert_eq!(outer, Rect::new(0.0, -5.0, 84.0, 15.0));
        assert_eq!(inner.x, 0.8);
        assert_eq!(inner.y, -6.0);
        assert_eq!(inner.w, 82.4);
        assert_eq!(inner.y + inner.h, 9.2);
        assert!((inner_radius - 4.2).abs() < 0.001);
        // El borde inferior queda a 0.8 DIP del fondo de la muesca.
        assert!((outer.y + outer.h - (inner.y + inner.h) - 0.8).abs() < 0.001);
        // La barra inferior cabe dentro de las esquinas redondeadas.
        let bar = bottom_bar_rect(Shape::NOTCH, 2.0);
        assert_eq!(bar.y, 8.0);
        assert_eq!(bar.h, 2.0);
        assert!(bar.x > 0.0 && bar.x + bar.w < 84.0);
    }

    #[test]
    fn forma_slim_se_detecta() {
        assert!(is_slim(Shape::SLIM));
        assert!(!is_slim(Shape::COLLAPSED));
        assert!(!is_slim(Shape::EXPANDED));
        assert!(!is_slim(Shape::for_tab(TabId::Home)));
    }

    #[test]
    fn la_barra_cerrada_usa_el_progreso_suavizado_si_lo_hay() {
        let task = TaskItem {
            id: 7,
            title: "Tarea".into(),
            fraction: Some(0.2),
            message: None,
        };
        let texts = Texts {
            home: "Inicio",
            tasks: "Tareas",
            no_tasks: "Sin tareas",
            empty_hint: "Nada",
            view_tasks: "Ver tareas",
            cancel_all: "Cancelar todas",
            active_tasks: "1 tarea activa",
        };
        let mut view = View {
            clock: "12:00",
            date: "",
            tab: Tab::Home,
            tasks: std::slice::from_ref(&task),
            toast: None,
            phase: 0.0,
            bar_progress: Some(0.55),
            texts,
        };
        assert_eq!(bar_fraction(&view, &task), Some(0.55));
        view.bar_progress = None;
        assert_eq!(bar_fraction(&view, &task), Some(0.2));
        let unknown = TaskItem {
            id: 8,
            title: "Sin avance".into(),
            fraction: None,
            message: None,
        };
        assert_eq!(bar_fraction(&view, &unknown), None);
    }
}

//! Ventana de ajustes de DUX: secciones General, Isla, Tiempo de pantalla y Acerca de.

use std::collections::BTreeMap;

use dux_core::clock::ClockFormat;
use dux_core::config::{
    AppConfig, normalize_app_key, normalize_disabled_tabs, normalize_hidden_apps,
};
use dux_core::i18n;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Rgba, Theme};

/// Tamaño cliente inicial de la ventana de ajustes en DIPs.
pub const SIZE: (f32, f32) = (820.0, 560.0);

/// Sección visible de los ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
    Island,
    Hotkeys,
    Tabs,
    Extras,
    ScreenTime,
    About,
}

/// Ids de región de navegación y opciones.
pub const NAV_GENERAL: &str = "nav.general";
pub const NAV_ISLAND: &str = "nav.island";
pub const NAV_HOTKEYS: &str = "nav.hotkeys";
pub const NAV_TABS: &str = "nav.tabs";
pub const NAV_EXTRAS: &str = "nav.extras";
pub const NAV_SCREENTIME: &str = "nav.screentime";
pub const NAV_ABOUT: &str = "nav.about";
pub const LANG_ES: &str = "lang.es";
pub const LANG_EN: &str = "lang.en";
pub const CLOCK_24H: &str = "clock.24h";
pub const CLOCK_12H: &str = "clock.12h";
pub const TOGGLE_START_WITH_WINDOWS: &str = "toggle.start_with_windows";
pub const TOGGLE_TRAY_ICON: &str = "toggle.tray_icon";
pub const TOGGLE_SHOW_CLOCK: &str = "toggle.show_clock";
pub const TOGGLE_SHOW_DATE: &str = "toggle.show_date";
pub const TOGGLE_HIDE_FULLSCREEN: &str = "toggle.hide_fullscreen";
pub const TOGGLE_EXPAND_FROM_NOTCH: &str = "toggle.expand_from_notch";
/// Interruptores de atajos opcionales (desactivados por defecto).
pub const TOGGLE_GLOBAL_HOTKEY: &str = "hotkeys.global_open";
pub const TOGGLE_ARROW_TABS: &str = "hotkeys.arrow_tabs";
pub const TOGGLE_SCREENTIME: &str = "toggle.screentime";
/// Interruptores de los widgets de la pestaña Varios.
pub const TOGGLE_WEATHER: &str = "extras.weather";
pub const TOGGLE_STOPWATCH: &str = "extras.stopwatch";
pub const TOGGLE_SHORTCUTS: &str = "extras.shortcuts";
pub const TOGGLE_REMINDERS: &str = "extras.reminders";
pub const TOGGLE_SHUTDOWN: &str = "extras.shutdown";
/// Los 5 interruptores de Ajustes → Varios en el orden en que se dibujan.
pub const EXTRAS_TOGGLES: [&str; 5] = [
    TOGGLE_WEATHER,
    TOGGLE_STOPWATCH,
    TOGGLE_SHORTCUTS,
    TOGGLE_REMINDERS,
    TOGGLE_SHUTDOWN,
];
/// Interruptor de una pestaña de la isla (`extra` = índice en [`TAB_ROWS`]).
pub const TOGGLE_TAB: &str = "tabs.toggle";

/// Pestañas desactivables desde Ajustes: (clave de config, clave del título, clave de la
/// descripción, respaldo del título, respaldo de la descripción). Inicio no aparece.
pub const TAB_ROWS: [(&str, &str, &str, &str, &str); 11] = [
    (
        "running",
        "island.tasks.title",
        "settings.tabs.running.hint",
        "Tareas en curso",
        "Trabajos activos y su progreso.",
    ),
    (
        "tools",
        "tools.panel.title",
        "settings.tabs.tools.hint",
        "Herramientas",
        "Conversión de archivos y utilidades.",
    ),
    (
        "notes",
        "notes.title",
        "settings.tabs.notes.hint",
        "Notas",
        "Notas rápidas guardadas en el equipo.",
    ),
    (
        "calendar",
        "calendar.title",
        "settings.tabs.calendar.hint",
        "Calendario",
        "Eventos y recordatorios.",
    ),
    (
        "search",
        "search.title",
        "settings.tabs.search.hint",
        "Buscar",
        "Búsqueda unificada de apps, archivos y ajustes.",
    ),
    (
        "music",
        "music.title",
        "settings.tabs.music.hint",
        "Música",
        "Reproductor y carátula de la música actual.",
    ),
    (
        "performance",
        "performance.title",
        "settings.tabs.performance.hint",
        "Rendimiento",
        "Métricas del sistema y superposición (HUD).",
    ),
    (
        "downloads",
        "downloads.title",
        "settings.tabs.downloads.hint",
        "Descargas",
        "Gestor de descargas de vídeo y audio.",
    ),
    (
        "screentime",
        "screentime.title",
        "settings.tabs.screentime.hint",
        "Tiempo de pantalla",
        "Tiempo de uso por aplicación.",
    ),
    (
        "ports",
        "island.tabs.ports",
        "settings.tabs.ports.hint",
        "Puertos",
        "Puertos en escucha y procesos que los usan.",
    ),
    (
        "extras",
        "island.tabs.extras",
        "settings.tabs.extras.hint",
        "Varios",
        "Clima, apagado, cronómetro y más.",
    ),
];
/// Botón "Ocultar" de una fila de actividad (`extra` = índice en la lista visible).
pub const SCREENTIME_HIDE: &str = "hidden.hide";
/// Botón "Mostrar" de una fila de apps ocultas (`extra` = índice en la lista).
pub const SCREENTIME_SHOW: &str = "hidden.show";
/// Fila de la lista de apps con actividad (`extra` = índice visible).
pub const SCREENTIME_ACTIVITY_ROW: &str = "hidden.activity.row";
/// Fila de la lista de apps ocultas (`extra` = índice en la lista).
pub const SCREENTIME_HIDDEN_ROW: &str = "hidden.hidden.row";

/// Icono redondo de la aplicación empaquetado en el binario.
const LOGO_PNG: &[u8] = include_bytes!("../../../resources/dux-64.png");

const SIDEBAR_W: f32 = 236.0;
const SIDEBAR_PAD: f32 = 12.0;
const NAV_TOP: f32 = 92.0;
const NAV_H: f32 = 50.0;
const NAV_GAP: f32 = 6.0;
const CONTENT_PAD: f32 = 32.0;
const HEADER_Y: f32 = 30.0;
const CONTENT_Y: f32 = 104.0;
const ROW_H: f32 = 64.0;
const CARD_RADIUS: f32 = 16.0;
/// Altura del rótulo de grupo y separación hasta su tarjeta.
const GROUP_LABEL_H: f32 = 16.0;
const GROUP_LABEL_GAP: f32 = 6.0;
/// Separación entre el final de una tarjeta y el siguiente grupo.
const GROUP_GAP: f32 = 22.0;
const SWITCH_W: f32 = 44.0;
const SEGMENTED_W: f32 = 150.0;
const HERO_H: f32 = 112.0;
const LOGO_SIDEBAR: f32 = 40.0;
const LOGO_ABOUT: f32 = 48.0;
/// Alto visible de cada lista de apps en Tiempo de pantalla (dos listas caben en 560 DIP).
const LIST_H: f32 = 140.0;
/// Alto de cada fila de las listas de apps.
const LIST_ROW_H: f32 = 38.0;
const LIST_BTN_W: f32 = 78.0;
const LIST_BTN_H: f32 = 26.0;
const LIST_PAD_X: f32 = 12.0;
/// Ancho reservado al tiempo de uso a la izquierda del botón de cada fila.
const LIST_TIME_W: f32 = 86.0;
const LIST_SCROLL_W: f32 = 10.0;
const LIST_SCROLL_THUMB: f32 = 4.0;
const LIST_SCROLL_MIN: f32 = 24.0;
/// Lado, radio y separación del icono de app en las filas de las listas.
const LIST_ICON: f32 = 18.0;
const LIST_ICON_RADIUS: f32 = 4.5;
const LIST_ICON_GAP: f32 = 8.0;
/// Paleta pastel apagada para la ficha con inicial (tema oscuro, 10 tonos).
const APP_FALLBACK_DARK: [Rgba; 10] = [
    Rgba(125, 180, 220, 255),
    Rgba(134, 200, 160, 255),
    Rgba(220, 195, 130, 255),
    Rgba(170, 160, 220, 255),
    Rgba(220, 160, 190, 255),
    Rgba(210, 170, 120, 255),
    Rgba(130, 175, 210, 255),
    Rgba(185, 165, 215, 255),
    Rgba(130, 200, 200, 255),
    Rgba(215, 165, 140, 255),
];
/// Variantes oscurecidas de la paleta de fichas para el tema claro.
const APP_FALLBACK_LIGHT: [Rgba; 10] = [
    Rgba(45, 105, 160, 255),
    Rgba(35, 125, 85, 255),
    Rgba(150, 110, 30, 255),
    Rgba(100, 85, 175, 255),
    Rgba(165, 65, 120, 255),
    Rgba(160, 95, 45, 255),
    Rgba(50, 95, 170, 255),
    Rgba(110, 75, 160, 255),
    Rgba(30, 120, 130, 255),
    Rgba(170, 85, 55, 255),
];
/// Separación entre la tarjeta del interruptor (o una lista) y el siguiente rótulo.
const LIST_SECTION_GAP: f32 = 14.0;
/// Filas que avanza una muesca de rueda (delta 120).
const LIST_ROWS_PER_NOTCH: f32 = 3.0;

/// Estado de la vista de ajustes: copia de la configuración, sección activa, hover,
/// historial de apps y desplazamiento de las listas de Tiempo de pantalla.
#[derive(Clone, Debug)]
pub struct SettingsView {
    config: AppConfig,
    section: Section,
    hover: Option<&'static str>,
    hover_extra: u64,
    /// Tiempo total por app en el historial: (clave normalizada, segundos).
    app_totals: Vec<(String, u64)>,
    /// Iconos PNG de apps por clave normalizada (los llena la aplicación).
    app_icons: BTreeMap<String, Vec<u8>>,
    /// Desplazamiento vertical de la lista de apps con actividad.
    scroll_activity: f32,
    /// Desplazamiento vertical de la lista de apps ocultas.
    scroll_hidden: f32,
}

impl SettingsView {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            config: config.clone(),
            section: Section::General,
            hover: None,
            hover_extra: 0,
            app_totals: Vec::new(),
            app_icons: BTreeMap::new(),
            scroll_activity: 0.0,
            scroll_hidden: 0.0,
        }
    }

    /// Sincroniza la vista con la configuración vigente (por ejemplo tras recargar el archivo).
    pub fn set_config(&mut self, config: &AppConfig) {
        self.config = config.clone();
        self.clamp_scrolls();
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// Id de región bajo el ratón, si lo hay, para el resaltado de hover.
    pub fn hover(&self) -> Option<&'static str> {
        self.hover
    }

    /// `extra` de la región bajo el ratón (0 si no hay hover o la región no lo usa).
    pub fn hover_extra(&self) -> u64 {
        self.hover_extra
    }

    /// Fija la región bajo el ratón; `None` limpia el hover.
    pub fn set_hover(&mut self, hit: Option<&'static str>) {
        self.hover = hit;
        self.hover_extra = 0;
    }

    /// Fija a la vez el id y el `extra` de la región bajo el ratón. Devuelve `true` si cambió.
    pub fn set_hover_region(&mut self, hit: Option<(&'static str, u64)>) -> bool {
        let id = hit.map(|(id, _)| id);
        let extra = hit.map(|(_, extra)| extra).unwrap_or(0);
        let changed = self.hover != id || self.hover_extra != extra;
        self.hover = id;
        self.hover_extra = extra;
        changed
    }

    /// Historial vigente de tiempo por app: (clave normalizada, segundos totales).
    pub fn app_totals(&self) -> &[(String, u64)] {
        &self.app_totals
    }

    /// Actualiza el historial de tiempo por app: (clave normalizada, segundos totales).
    pub fn set_app_totals(&mut self, totals: Vec<(String, u64)>) {
        self.app_totals = totals
            .into_iter()
            .filter(|(app, secs)| !app.trim().is_empty() && *secs > 0)
            .collect();
        self.clamp_scrolls();
    }

    /// Actualiza los iconos PNG de las apps: (clave de app, bytes PNG). Las claves se
    /// normalizan como las del historial y se descartan las entradas sin clave o sin PNG.
    pub fn set_app_icons(&mut self, icons: Vec<(String, Vec<u8>)>) {
        self.app_icons = icons
            .into_iter()
            .filter_map(|(key, png)| {
                let key = normalize_app_key(&key);
                (!key.is_empty() && !png.is_empty()).then_some((key, png))
            })
            .collect();
    }

    /// Apps con actividad visibles: el historial en su orden, sin las que están ocultas.
    pub fn activity_rows(&self) -> Vec<(String, u64)> {
        self.app_totals
            .iter()
            .filter(|(app, _)| {
                !self
                    .config
                    .screentime
                    .hidden_apps
                    .iter()
                    .any(|hidden| hidden == app)
            })
            .cloned()
            .collect()
    }

    /// Desplaza con la rueda la lista de apps bajo el ratón (o la de actividad si el
    /// cursor no está en la de ocultas). Convención Win32: `delta` positivo (rueda arriba)
    /// reduce el scroll. Devuelve `true` si el desplazamiento cambió.
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.section != Section::ScreenTime || delta == 0 {
            return false;
        }
        let over_hidden = matches!(
            self.hover,
            Some(SCREENTIME_HIDDEN_ROW) | Some(SCREENTIME_SHOW)
        );
        let max = if over_hidden {
            list_max_scroll(self.config.screentime.hidden_apps.len())
        } else {
            list_max_scroll(self.activity_rows().len())
        };
        let field = if over_hidden {
            &mut self.scroll_hidden
        } else {
            &mut self.scroll_activity
        };
        let before = *field;
        let step = delta as f32 / 120.0 * LIST_ROW_H * LIST_ROWS_PER_NOTCH;
        let next = if before.is_finite() {
            before - step
        } else {
            0.0
        };
        *field = if next.is_finite() {
            next.clamp(0.0, max)
        } else {
            0.0
        };
        (*field - before).abs() > f32::EPSILON
    }

    fn clamp_scrolls(&mut self) {
        let activity_max = list_max_scroll(self.activity_rows().len());
        self.scroll_activity = clamp_scroll(self.scroll_activity, activity_max);
        let hidden_max = list_max_scroll(self.config.screentime.hidden_apps.len());
        self.scroll_hidden = clamp_scroll(self.scroll_hidden, hidden_max);
    }

    fn hover_is(&self, id: &str, extra: u64) -> bool {
        self.hover == Some(id) && self.hover_extra == extra
    }

    /// Aplica un clic por id de región (sin `extra`; los botones de fila usan el índice 0).
    /// Devuelve la configuración nueva si cambió alguna opción; la navegación devuelve
    /// `None` y un id desconocido no hace nada.
    pub fn click(&mut self, hit: &str) -> Option<AppConfig> {
        self.click_region(hit, 0)
    }

    /// Igual que [`Self::click`], con el `extra` de la región pulsada: índice de la fila
    /// en los botones Ocultar (`SCREENTIME_HIDE`) y Mostrar (`SCREENTIME_SHOW`).
    pub fn click_region(&mut self, hit: &str, extra: u64) -> Option<AppConfig> {
        match hit {
            NAV_GENERAL => {
                self.section = Section::General;
                None
            }
            NAV_ISLAND => {
                self.section = Section::Island;
                None
            }
            NAV_HOTKEYS => {
                self.section = Section::Hotkeys;
                None
            }
            NAV_TABS => {
                self.section = Section::Tabs;
                None
            }
            NAV_EXTRAS => {
                self.section = Section::Extras;
                None
            }
            NAV_SCREENTIME => {
                self.section = Section::ScreenTime;
                None
            }
            NAV_ABOUT => {
                self.section = Section::About;
                None
            }
            LANG_ES => self.set_language("es"),
            LANG_EN => self.set_language("en"),
            CLOCK_24H => self.set_clock_format(ClockFormat::H24),
            CLOCK_12H => self.set_clock_format(ClockFormat::H12),
            TOGGLE_START_WITH_WINDOWS => {
                self.config.general.start_with_windows = !self.config.general.start_with_windows;
                Some(self.config.clone())
            }
            TOGGLE_TRAY_ICON => {
                self.config.general.show_tray_icon = !self.config.general.show_tray_icon;
                Some(self.config.clone())
            }
            TOGGLE_SHOW_CLOCK => {
                self.config.island.show_clock = !self.config.island.show_clock;
                Some(self.config.clone())
            }
            TOGGLE_SHOW_DATE => {
                self.config.island.show_date = !self.config.island.show_date;
                Some(self.config.clone())
            }
            TOGGLE_HIDE_FULLSCREEN => {
                self.config.island.hide_in_fullscreen = !self.config.island.hide_in_fullscreen;
                Some(self.config.clone())
            }
            TOGGLE_EXPAND_FROM_NOTCH => {
                self.config.island.expand_from_notch = !self.config.island.expand_from_notch;
                Some(self.config.clone())
            }
            TOGGLE_GLOBAL_HOTKEY => {
                self.config.hotkeys.global_open = !self.config.hotkeys.global_open;
                Some(self.config.clone())
            }
            TOGGLE_ARROW_TABS => {
                self.config.hotkeys.arrow_tabs = !self.config.hotkeys.arrow_tabs;
                Some(self.config.clone())
            }
            TOGGLE_SCREENTIME => {
                self.config.screentime.enabled = !self.config.screentime.enabled;
                Some(self.config.clone())
            }
            TOGGLE_WEATHER => {
                self.config.extras.weather_enabled = !self.config.extras.weather_enabled;
                Some(self.config.clone())
            }
            TOGGLE_STOPWATCH => {
                self.config.extras.stopwatch_enabled = !self.config.extras.stopwatch_enabled;
                Some(self.config.clone())
            }
            TOGGLE_SHORTCUTS => {
                self.config.extras.shortcuts_enabled = !self.config.extras.shortcuts_enabled;
                Some(self.config.clone())
            }
            TOGGLE_REMINDERS => {
                self.config.extras.reminders_enabled = !self.config.extras.reminders_enabled;
                Some(self.config.clone())
            }
            TOGGLE_SHUTDOWN => {
                self.config.extras.shutdown_enabled = !self.config.extras.shutdown_enabled;
                Some(self.config.clone())
            }
            TOGGLE_TAB => {
                let (key, ..) = TAB_ROWS.get(usize::try_from(extra).ok()?)?;
                let mut disabled = self.config.tabs.disabled.clone();
                if let Some(index) = disabled.iter().position(|item| item == key) {
                    disabled.remove(index);
                } else {
                    disabled.push((*key).to_string());
                }
                self.config.tabs.disabled = normalize_disabled_tabs(disabled);
                Some(self.config.clone())
            }
            SCREENTIME_HIDE => {
                let index = usize::try_from(extra).ok()?;
                let (key, _) = self.activity_rows().get(index)?.clone();
                let mut hidden = self.config.screentime.hidden_apps.clone();
                hidden.push(key);
                self.config.screentime.hidden_apps = normalize_hidden_apps(hidden);
                // La lista cambia: se limpia el hover para no resaltar otra fila por error.
                self.hover = None;
                self.hover_extra = 0;
                self.clamp_scrolls();
                Some(self.config.clone())
            }
            SCREENTIME_SHOW => {
                let index = usize::try_from(extra).ok()?;
                let key = self.config.screentime.hidden_apps.get(index)?.clone();
                let hidden = self
                    .config
                    .screentime
                    .hidden_apps
                    .iter()
                    .filter(|app| **app != key)
                    .cloned()
                    .collect::<Vec<_>>();
                self.config.screentime.hidden_apps = normalize_hidden_apps(hidden);
                self.hover = None;
                self.hover_extra = 0;
                self.clamp_scrolls();
                Some(self.config.clone())
            }
            _ => None,
        }
    }

    fn set_language(&mut self, language: &str) -> Option<AppConfig> {
        if self.config.general.language == language {
            return None;
        }
        self.config.general.language = language.to_string();
        Some(self.config.clone())
    }

    fn set_clock_format(&mut self, format: ClockFormat) -> Option<AppConfig> {
        if self.config.general.clock_format == format {
            return None;
        }
        self.config.general.clock_format = format;
        Some(self.config.clone())
    }

    fn hovered(&self, ids: &[&str]) -> bool {
        self.hover.is_some_and(|hit| ids.contains(&hit))
    }

    /// Dibuja la vista completa en `size` DIPs (el tamaño del área cliente).
    pub fn draw(&self, painter: &mut Painter<'_>, theme: &Theme, size: (f32, f32)) -> Result<()> {
        let (width, height) = size;
        painter.clear(theme.window);

        let sidebar_w = SIDEBAR_W.min(width.max(0.0));
        painter.rounded_rect(Rect::new(0.0, 0.0, sidebar_w, height), 0.0, theme.card)?;
        painter.rounded_rect(
            Rect::new(sidebar_w - 1.0, 0.0, 1.0, height),
            0.0,
            theme.line,
        )?;
        self.draw_sidebar(painter, theme, sidebar_w)?;

        let content_x = sidebar_w + CONTENT_PAD;
        let content_w = (width - content_x - CONTENT_PAD).max(0.0);
        if content_w < 100.0 {
            return Ok(());
        }
        let (title_key, desc_key) = match self.section {
            Section::General => ("settings.general", "settings.general.hint"),
            Section::Island => ("settings.island", "settings.island.hint"),
            Section::Hotkeys => ("settings.hotkeys", "settings.hotkeys.hint"),
            Section::Tabs => ("settings.tabs", "settings.tabs.hint"),
            Section::Extras => ("settings.extras", "settings.extras.hint"),
            Section::ScreenTime => ("settings.screentime", "settings.screentime.desc"),
            Section::About => ("settings.about", "settings.about.hint"),
        };
        painter.text(
            &settings_text(title_key),
            Rect::new(content_x, HEADER_Y, content_w, 32.0),
            TextStyle::new(24.0, 700, theme.text, Align::Left),
        )?;
        painter.text(
            &settings_text(desc_key),
            Rect::new(content_x, HEADER_Y + 34.0, content_w, 18.0),
            TextStyle::new(12.5, 400, theme.muted, Align::Left),
        )?;

        // El contenido se recorta al área útil para que no invada la barra lateral.
        painter.push_clip(Rect::new(
            sidebar_w,
            0.0,
            (width - sidebar_w).max(0.0),
            height.max(0.0),
        ));
        let result = self.draw_content(painter, theme, content_x, content_w);
        painter.pop_clip();
        result
    }

    fn draw_sidebar(&self, painter: &mut Painter<'_>, theme: &Theme, sidebar_w: f32) -> Result<()> {
        draw_logo(
            painter,
            theme,
            Rect::new(20.0, 22.0, LOGO_SIDEBAR, LOGO_SIDEBAR),
        )?;
        painter.text(
            "DUX",
            Rect::new(70.0, 22.0, (sidebar_w - 82.0).max(0.0), 22.0),
            TextStyle::new(18.0, 700, theme.text, Align::Left),
        )?;
        painter.text(
            &i18n::t("settings.title"),
            Rect::new(70.0, 43.0, (sidebar_w - 82.0).max(0.0), 16.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;

        let nav_w = (sidebar_w - SIDEBAR_PAD * 2.0).max(0.0);
        let entries = [
            (
                NAV_GENERAL,
                "\u{E713}",
                "nav.general",
                "nav.general.hint",
                Section::General,
            ),
            (
                NAV_ISLAND,
                "\u{E7F4}",
                "nav.island",
                "nav.island.hint",
                Section::Island,
            ),
            (
                NAV_HOTKEYS,
                "\u{E765}",
                "nav.hotkeys",
                "nav.hotkeys.hint",
                Section::Hotkeys,
            ),
            (
                NAV_TABS,
                "\u{E8FD}",
                "nav.tabs",
                "nav.tabs.hint",
                Section::Tabs,
            ),
            (
                NAV_EXTRAS,
                "\u{E71D}",
                "nav.extras",
                "nav.extras.hint",
                Section::Extras,
            ),
            (
                NAV_SCREENTIME,
                "\u{E916}",
                "nav.screentime",
                "nav.screentime.hint",
                Section::ScreenTime,
            ),
            (
                NAV_ABOUT,
                "\u{E946}",
                "nav.about",
                "nav.about.hint",
                Section::About,
            ),
        ];
        for (index, (id, glyph, label_key, hint_key, section)) in entries.into_iter().enumerate() {
            let rect = Rect::new(
                SIDEBAR_PAD,
                NAV_TOP + index as f32 * (NAV_H + NAV_GAP),
                nav_w,
                NAV_H,
            );
            draw_nav(
                painter,
                theme,
                id,
                rect,
                glyph,
                &settings_text(label_key),
                &settings_text(hint_key),
                self.section == section,
                self.hover == Some(id),
            )?;
        }
        Ok(())
    }

    fn draw_content(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        match self.section {
            Section::General => self.draw_general(painter, theme, x, width),
            Section::Island => self.draw_island(painter, theme, x, width),
            Section::Hotkeys => self.draw_hotkeys(painter, theme, x, width),
            Section::Tabs => self.draw_tabs(painter, theme, x, width),
            Section::Extras => self.draw_extras(painter, theme, x, width),
            Section::ScreenTime => self.draw_screentime(painter, theme, x, width),
            Section::About => self.draw_about(painter, theme, x, width),
        }
    }

    fn draw_general(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        // APARIENCIA: idioma y formato de hora.
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            "settings.group.appearance",
        )?;
        let card = Rect::new(x, top, width, ROW_H * 2.0);
        draw_card(painter, theme, card)?;
        let mut y = card.y;

        let languages = [
            i18n::t("settings.language.es"),
            i18n::t("settings.language.en"),
        ];
        let selected = usize::from(self.config.general.language == "en");
        let labels = [languages[0].as_str(), languages[1].as_str()];
        self.draw_segmented_row(
            painter,
            theme,
            x,
            y,
            width,
            &i18n::t("settings.language"),
            "",
            &[LANG_ES, LANG_EN],
            LANG_ES,
            &labels,
            selected,
        )?;
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;

        let clocks = [i18n::t("settings.clock_24h"), i18n::t("settings.clock_12h")];
        let selected = match self.config.general.clock_format {
            ClockFormat::H24 => 0,
            ClockFormat::H12 => 1,
        };
        let labels = [clocks[0].as_str(), clocks[1].as_str()];
        self.draw_segmented_row(
            painter,
            theme,
            x,
            y,
            width,
            &i18n::t("settings.clock_format"),
            "",
            &[CLOCK_24H, CLOCK_12H],
            CLOCK_24H,
            &labels,
            selected,
        )?;

        // SISTEMA: inicio con Windows y bandeja.
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            card.y + card.h + GROUP_GAP,
            "settings.group.system",
        )?;
        let card = Rect::new(x, top, width, ROW_H * 2.0);
        draw_card(painter, theme, card)?;
        let mut y = card.y;

        self.draw_toggle_row(
            painter,
            theme,
            x,
            y,
            width,
            TOGGLE_START_WITH_WINDOWS,
            &i18n::t("settings.start_with_windows"),
            &i18n::t("settings.start_with_windows.hint"),
            self.config.general.start_with_windows,
        )?;
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;

        self.draw_toggle_row(
            painter,
            theme,
            x,
            y,
            width,
            TOGGLE_TRAY_ICON,
            &i18n::t("settings.tray_icon"),
            &i18n::t("settings.tray_icon.hint"),
            self.config.general.show_tray_icon,
        )
    }

    /// Sección Apartados: interruptores para mostrar u ocultar cada pestaña de la isla.
    fn draw_tabs(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            &settings_text("settings.group.tabs"),
        )?;
        let gap = 12.0;
        let col_w = ((width - gap) / 2.0).max(0.0);
        let per_col = TAB_ROWS.len().div_ceil(2);
        for col in 0..2 {
            let cx = x + col as f32 * (col_w + gap);
            draw_card(
                painter,
                theme,
                Rect::new(cx, top, col_w, ROW_H * per_col as f32),
            )?;
        }
        for (index, (key, title_key, hint_key, title_fb, hint_fb)) in TAB_ROWS.iter().enumerate() {
            let col = index / per_col;
            let row = index % per_col;
            let cx = x + col as f32 * (col_w + gap);
            let y = top + row as f32 * ROW_H;
            if row > 0 {
                draw_separator(painter, theme, cx, y, col_w)?;
            }
            let on = !self.config.tabs.disabled.iter().any(|item| item == key);
            let hovered = self.hover_is(TOGGLE_TAB, index as u64);
            if hovered {
                draw_row_hover(painter, theme, cx, y, col_w)?;
            }
            draw_row(
                painter,
                theme,
                cx,
                y,
                col_w,
                &tr(title_key, title_fb),
                &tr(hint_key, hint_fb),
                SWITCH_W,
            )?;
            if col_w >= 120.0 {
                widgets::switch_hovered(
                    painter,
                    theme,
                    TOGGLE_TAB,
                    switch_rect(cx, y, col_w),
                    on,
                    hovered,
                )?;
                painter.region_with(
                    TOGGLE_TAB,
                    Rect::new(cx + 6.0, y + 4.0, (col_w - 12.0).max(0.0), ROW_H - 8.0),
                    index as u64,
                );
            }
        }
        Ok(())
    }

    fn draw_extras(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            &settings_text("settings.group.extras"),
        )?;
        let rows: [(&'static str, bool, &str); 5] = [
            (
                TOGGLE_WEATHER,
                self.config.extras.weather_enabled,
                "settings.extras.weather",
            ),
            (
                TOGGLE_STOPWATCH,
                self.config.extras.stopwatch_enabled,
                "settings.extras.stopwatch",
            ),
            (
                TOGGLE_SHORTCUTS,
                self.config.extras.shortcuts_enabled,
                "settings.extras.shortcuts",
            ),
            (
                TOGGLE_REMINDERS,
                self.config.extras.reminders_enabled,
                "settings.extras.reminders",
            ),
            (
                TOGGLE_SHUTDOWN,
                self.config.extras.shutdown_enabled,
                "settings.extras.shutdown",
            ),
        ];
        let card = Rect::new(x, top, width, ROW_H * rows.len() as f32);
        draw_card(painter, theme, card)?;
        for (index, (id, on, title_key)) in rows.into_iter().enumerate() {
            let y = card.y + ROW_H * index as f32;
            if index > 0 {
                draw_separator(painter, theme, x, y, width)?;
            }
            self.draw_toggle_row(
                painter,
                theme,
                x,
                y,
                width,
                id,
                &tr(title_key, settings_extras_fallback(title_key)),
                "",
                on,
            )?;
        }
        Ok(())
    }

    fn draw_island(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        // APARIENCIA: reloj y fecha.
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            "settings.group.appearance",
        )?;
        let card = Rect::new(x, top, width, ROW_H * 2.0);
        draw_card(painter, theme, card)?;
        let mut y = card.y;

        self.draw_toggle_row(
            painter,
            theme,
            x,
            y,
            width,
            TOGGLE_SHOW_CLOCK,
            &i18n::t("settings.show_clock"),
            "",
            self.config.island.show_clock,
        )?;
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;
        self.draw_toggle_row(
            painter,
            theme,
            x,
            y,
            width,
            TOGGLE_SHOW_DATE,
            &i18n::t("settings.show_date"),
            &i18n::t("settings.show_date.hint"),
            self.config.island.show_date,
        )?;

        // COMPORTAMIENTO: muesca clicable y ocultar en pantalla completa.
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            card.y + card.h + GROUP_GAP,
            "settings.group.behavior",
        )?;
        let card = Rect::new(x, top, width, ROW_H * 2.0);
        draw_card(painter, theme, card)?;
        self.draw_toggle_row(
            painter,
            theme,
            x,
            card.y,
            width,
            TOGGLE_EXPAND_FROM_NOTCH,
            &i18n::t("settings.expand_notch"),
            &i18n::t("settings.expand_notch.hint"),
            self.config.island.expand_from_notch,
        )?;
        draw_separator(painter, theme, x, card.y + ROW_H, width)?;
        self.draw_toggle_row(
            painter,
            theme,
            x,
            card.y + ROW_H,
            width,
            TOGGLE_HIDE_FULLSCREEN,
            &i18n::t("settings.hide_fullscreen"),
            &i18n::t("settings.hide_fullscreen.hint"),
            self.config.island.hide_in_fullscreen,
        )
    }

    /// Sección Atajos: atajo global para abrir la isla y flechas entre apartados, ambos
    /// opcionales y desactivados por defecto.
    fn draw_hotkeys(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            &settings_text("settings.group.hotkeys"),
        )?;
        let rows: [(&'static str, bool, &str, &str); 2] = [
            (
                TOGGLE_GLOBAL_HOTKEY,
                self.config.hotkeys.global_open,
                "settings.hotkeys.global_open",
                "settings.hotkeys.global_open.hint",
            ),
            (
                TOGGLE_ARROW_TABS,
                self.config.hotkeys.arrow_tabs,
                "settings.hotkeys.arrow_tabs",
                "settings.hotkeys.arrow_tabs.hint",
            ),
        ];
        let card = Rect::new(x, top, width, ROW_H * rows.len() as f32);
        draw_card(painter, theme, card)?;
        for (index, (id, on, title_key, hint_key)) in rows.into_iter().enumerate() {
            let y = card.y + ROW_H * index as f32;
            if index > 0 {
                draw_separator(painter, theme, x, y, width)?;
            }
            self.draw_toggle_row(
                painter,
                theme,
                x,
                y,
                width,
                id,
                &tr(title_key, settings_hotkeys_fallback(title_key)),
                &tr(hint_key, settings_hotkeys_fallback(hint_key)),
                on,
            )?;
        }
        Ok(())
    }

    fn draw_screentime(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            "settings.group.privacy",
        )?;
        let card = Rect::new(x, top, width, ROW_H);
        draw_card(painter, theme, card)?;
        self.draw_toggle_row(
            painter,
            theme,
            x,
            card.y,
            width,
            TOGGLE_SCREENTIME,
            &i18n::t("settings.screentime.enable"),
            "",
            self.config.screentime.enabled,
        )?;

        let activity_rows = self.activity_rows();
        let label = tr("screentime.apps_history", "Apps con actividad");
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            card.y + card.h + LIST_SECTION_GAP,
            &label,
        )?;
        let activity_rect = Rect::new(x, top, width, LIST_H);
        self.draw_activity_list(painter, theme, activity_rect, &activity_rows)?;

        let label = tr("screentime.hidden_apps", "Apps ocultas");
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            activity_rect.y + activity_rect.h + LIST_SECTION_GAP,
            &label,
        )?;
        let hidden_rect = Rect::new(x, top, width, LIST_H);
        self.draw_hidden_list(
            painter,
            theme,
            hidden_rect,
            &self.config.screentime.hidden_apps,
        )
    }

    /// Lista "Apps con actividad": una fila por app visible con su tiempo y botón Ocultar.
    fn draw_activity_list(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        rows: &[(String, u64)],
    ) -> Result<()> {
        draw_card(painter, theme, rect)?;
        if rows.is_empty() {
            let text = tr(
                "screentime.apps_history.empty",
                "Aún no hay aplicaciones registradas.",
            );
            return draw_empty_list(painter, theme, rect, &text);
        }
        let max_scroll = list_max_scroll(rows.len());
        let scroll = clamp_scroll(self.scroll_activity, max_scroll);
        let reserve = if max_scroll > 0.0 { LIST_SCROLL_W } else { 0.0 };
        let row_w = (rect.w - reserve).max(0.0);
        let clip = list_clip(rect);
        let (first, last) = visible_rows(scroll, rows.len(), rect.h);
        let hide_label = tr("screentime.hide_app", "Ocultar");
        painter.push_clip(clip);
        for (index, (key, secs)) in rows.iter().enumerate().take(last).skip(first) {
            let row_y = rect.y + index as f32 * LIST_ROW_H - scroll;
            let row = Rect::new(
                rect.x + 6.0,
                row_y + 2.0,
                (row_w - 12.0).max(0.0),
                LIST_ROW_H - 4.0,
            );
            if self.hover_is(SCREENTIME_ACTIVITY_ROW, index as u64)
                || self.hover_is(SCREENTIME_HIDE, index as u64)
            {
                painter.rounded_rect(row, 9.0, theme.glass)?;
            }
            register_row(
                painter,
                SCREENTIME_ACTIVITY_ROW,
                Rect::new(rect.x, row_y, row_w, LIST_ROW_H),
                index,
                clip,
            );
            let btn = Rect::new(
                row.x + row.w - LIST_PAD_X - LIST_BTN_W,
                row_y + (LIST_ROW_H - LIST_BTN_H) / 2.0,
                LIST_BTN_W,
                LIST_BTN_H,
            );
            let icon = Rect::new(
                row.x + LIST_PAD_X,
                row_y + (LIST_ROW_H - LIST_ICON) / 2.0,
                LIST_ICON,
                LIST_ICON,
            );
            let name_x = icon.x + LIST_ICON + LIST_ICON_GAP;
            let time_w = LIST_TIME_W.min((btn.x - name_x - 12.0).max(0.0));
            let name_w = (btn.x - 10.0 - time_w - name_x).max(0.0);
            self.draw_app_icon(painter, theme, icon, key)?;
            let name = fit_text(painter, &display_app_name(key), name_w, 13.0, 500);
            painter.text(
                &name,
                Rect::new(name_x, row_y, name_w, LIST_ROW_H),
                TextStyle::new(13.0, 500, theme.text, Align::Left),
            )?;
            let time_text = format_duration(*secs);
            painter.text(
                &time_text,
                Rect::new(btn.x - 10.0 - time_w, row_y, time_w, LIST_ROW_H),
                TextStyle::new(11.5, 500, theme.muted, Align::Right),
            )?;
            let hovered = self.hover_is(SCREENTIME_HIDE, index as u64);
            draw_list_button(
                painter,
                theme,
                SCREENTIME_HIDE,
                btn,
                &hide_label,
                hovered,
                index as u64,
                clip,
            )?;
        }
        painter.pop_clip();
        draw_scrollbar(
            painter,
            theme,
            rect,
            scroll,
            max_scroll,
            rows.len() as f32 * LIST_ROW_H,
        )
    }

    /// Lista "Apps ocultas": una fila por app excluida con botón Mostrar.
    fn draw_hidden_list(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        keys: &[String],
    ) -> Result<()> {
        draw_card(painter, theme, rect)?;
        if keys.is_empty() {
            let text = tr(
                "screentime.hidden.empty",
                "No has ocultado ninguna aplicación.",
            );
            return draw_empty_list(painter, theme, rect, &text);
        }
        let max_scroll = list_max_scroll(keys.len());
        let scroll = clamp_scroll(self.scroll_hidden, max_scroll);
        let reserve = if max_scroll > 0.0 { LIST_SCROLL_W } else { 0.0 };
        let row_w = (rect.w - reserve).max(0.0);
        let clip = list_clip(rect);
        let (first, last) = visible_rows(scroll, keys.len(), rect.h);
        let show_label = tr("screentime.show_app", "Mostrar");
        painter.push_clip(clip);
        for (index, key) in keys.iter().enumerate().take(last).skip(first) {
            let row_y = rect.y + index as f32 * LIST_ROW_H - scroll;
            let row = Rect::new(
                rect.x + 6.0,
                row_y + 2.0,
                (row_w - 12.0).max(0.0),
                LIST_ROW_H - 4.0,
            );
            if self.hover_is(SCREENTIME_HIDDEN_ROW, index as u64)
                || self.hover_is(SCREENTIME_SHOW, index as u64)
            {
                painter.rounded_rect(row, 9.0, theme.glass)?;
            }
            register_row(
                painter,
                SCREENTIME_HIDDEN_ROW,
                Rect::new(rect.x, row_y, row_w, LIST_ROW_H),
                index,
                clip,
            );
            let btn = Rect::new(
                row.x + row.w - LIST_PAD_X - LIST_BTN_W,
                row_y + (LIST_ROW_H - LIST_BTN_H) / 2.0,
                LIST_BTN_W,
                LIST_BTN_H,
            );
            let icon = Rect::new(
                row.x + LIST_PAD_X,
                row_y + (LIST_ROW_H - LIST_ICON) / 2.0,
                LIST_ICON,
                LIST_ICON,
            );
            let name_x = icon.x + LIST_ICON + LIST_ICON_GAP;
            let name_w = (btn.x - 10.0 - name_x).max(0.0);
            self.draw_app_icon(painter, theme, icon, key)?;
            let name = fit_text(painter, &display_app_name(key), name_w, 13.0, 500);
            painter.text(
                &name,
                Rect::new(name_x, row_y, name_w, LIST_ROW_H),
                TextStyle::new(13.0, 500, theme.text, Align::Left),
            )?;
            let hovered = self.hover_is(SCREENTIME_SHOW, index as u64);
            draw_list_button(
                painter,
                theme,
                SCREENTIME_SHOW,
                btn,
                &show_label,
                hovered,
                index as u64,
                clip,
            )?;
        }
        painter.pop_clip();
        draw_scrollbar(
            painter,
            theme,
            rect,
            scroll,
            max_scroll,
            keys.len() as f32 * LIST_ROW_H,
        )
    }

    /// Icono real de la app o, si no hay PNG o no decodifica, una ficha pastel con su inicial.
    fn draw_app_icon(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        key: &str,
    ) -> Result<()> {
        if let Some(png) = self.app_icons.get(key)
            && painter.image(rect, LIST_ICON_RADIUS, png).is_ok()
        {
            return Ok(());
        }
        let color = app_fallback_color(key, theme);
        let fill_alpha = if theme.is_light { 46 } else { 52 };
        painter.rounded_rect(rect, LIST_ICON_RADIUS, color.with_alpha(fill_alpha))?;
        let initial = display_app_name(key)
            .chars()
            .next()
            .map(|ch| ch.to_uppercase().collect::<String>())
            .unwrap_or_default();
        painter.text(
            &initial,
            rect,
            TextStyle::new(9.5, 700, color, Align::Center),
        )
    }

    fn draw_about(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        // APLICACIÓN: identidad, versión y descripción.
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            "settings.group.application",
        )?;
        let hero = Rect::new(x, top, width, HERO_H);
        draw_card(painter, theme, hero)?;
        draw_logo(
            painter,
            theme,
            Rect::new(
                x + 24.0,
                hero.y + (HERO_H - LOGO_ABOUT) / 2.0,
                LOGO_ABOUT,
                LOGO_ABOUT,
            ),
        )?;

        let text_x = x + 24.0 + LOGO_ABOUT + 20.0;
        let text_w = (width - (text_x - x) - 24.0).max(0.0);
        painter.text(
            "DUX",
            Rect::new(text_x, hero.y + 20.0, 80.0, 28.0),
            TextStyle::new(22.0, 700, theme.text, Align::Left),
        )?;
        let version = env!("CARGO_PKG_VERSION");
        let version_w = painter.measure_text(version, 11.0, 600) + 18.0;
        let pill = Rect::new(
            text_x + painter.measure_text("DUX", 22.0, 700) + 10.0,
            hero.y + 24.0,
            version_w,
            20.0,
        );
        painter.rounded_rect(pill, 10.0, theme.track)?;
        painter.text(
            version,
            pill,
            TextStyle::new(11.0, 600, theme.muted, Align::Center),
        )?;
        if text_w > 40.0 {
            painter.text(
                &i18n::t("about.description"),
                Rect::new(text_x, hero.y + 54.0, text_w, 18.0),
                TextStyle::new(12.5, 400, theme.muted, Align::Left),
            )?;
            painter.text(
                &i18n::t("about.tech"),
                Rect::new(text_x, hero.y + 76.0, text_w, 16.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
        }

        // LICENCIA: tipo de licencia y nota.
        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            hero.y + hero.h + GROUP_GAP,
            "settings.group.license",
        )?;
        let card = Rect::new(x, top, width, ROW_H);
        draw_card(painter, theme, card)?;
        let license = i18n::t("about.license");
        let badge_w = painter.measure_text("MIT", 11.5, 600) + 22.0;
        draw_row(
            painter,
            theme,
            x,
            card.y,
            width,
            &license,
            &i18n::t("about.license.hint"),
            badge_w,
        )?;
        let badge = Rect::new(
            x + width - 20.0 - badge_w,
            card.y + (ROW_H - 24.0) / 2.0,
            badge_w,
            24.0,
        );
        painter.rounded_rect(badge, 12.0, theme.track)?;
        painter.text(
            "MIT",
            badge,
            TextStyle::new(11.5, 600, theme.text, Align::Center),
        )?;

        let copyright = i18n::t("about.copyright");
        painter.text(
            &copyright,
            Rect::new(x + 4.0, card.y + card.h + 20.0, width - 8.0, 18.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Left),
        )
    }

    /// Rótulo de grupo en mayúsculas; devuelve la `y` donde empieza su tarjeta.
    fn draw_group_label(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
        y: f32,
        key: &str,
    ) -> Result<f32> {
        let text = i18n::t(key);
        self.draw_group_label_text(painter, theme, x, width, y, &text)
    }

    /// Igual que [`Self::draw_group_label`] con el texto ya resuelto.
    fn draw_group_label_text(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
        y: f32,
        text: &str,
    ) -> Result<f32> {
        painter.text(
            &text.to_uppercase(),
            Rect::new(x + 4.0, y, (width - 8.0).max(0.0), GROUP_LABEL_H),
            TextStyle::new(10.5, 700, theme.muted, Align::Left),
        )?;
        Ok(y + GROUP_LABEL_H + GROUP_LABEL_GAP)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_row(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        y: f32,
        width: f32,
        id: &'static str,
        title: &str,
        hint: &str,
        on: bool,
    ) -> Result<()> {
        let hovered = self.hover == Some(id);
        if hovered {
            draw_row_hover(painter, theme, x, y, width)?;
        }
        draw_row(painter, theme, x, y, width, title, hint, SWITCH_W)?;
        if width < 120.0 {
            return Ok(());
        }
        widgets::switch_hovered(painter, theme, id, switch_rect(x, y, width), on, hovered)?;
        // Toda la fila comparte el id del interruptor para ampliar la zona clicable.
        painter.region(
            id,
            Rect::new(x + 6.0, y + 4.0, (width - 12.0).max(0.0), ROW_H - 8.0),
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_segmented_row(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        y: f32,
        width: f32,
        title: &str,
        hint: &str,
        ids: &[&'static str],
        id_base: &'static str,
        labels: &[&str],
        selected: usize,
    ) -> Result<()> {
        let hovered = self.hovered(ids);
        if hovered {
            draw_row_hover(painter, theme, x, y, width)?;
        }
        draw_row(painter, theme, x, y, width, title, hint, SEGMENTED_W)?;
        if width >= 240.0 {
            widgets::segmented(
                painter,
                theme,
                id_base,
                ids,
                segmented_rect(x, y, width),
                labels,
                selected,
            )?;
        }
        Ok(())
    }
}

/// Dibuja el icono redondo de la aplicación o, si falla la decodificación, un emblema "D".
fn draw_logo(painter: &mut Painter<'_>, theme: &Theme, rect: Rect) -> Result<()> {
    let radius = rect.w.min(rect.h) / 2.0;
    if painter.image(rect, radius, LOGO_PNG).is_err() {
        painter.rounded_rect(rect, radius, theme.accent)?;
        painter.text(
            "D",
            rect,
            TextStyle::new(
                (rect.h * 0.5).max(10.0),
                700,
                theme.on_accent,
                Align::Center,
            ),
        )?;
    }
    Ok(())
}

/// Color pastel estable de la ficha de una app: hash FNV-1a de la clave sobre la paleta.
fn app_fallback_color(key: &str, theme: &Theme) -> Rgba {
    let palette = if theme.is_light {
        &APP_FALLBACK_LIGHT
    } else {
        &APP_FALLBACK_DARK
    };
    let mut hash: u32 = 0x811c_9dc5;
    for byte in key.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_019d);
    }
    palette[(hash as usize) % palette.len()]
}

/// Tarjeta de grupo: relleno `card`, radio 16 y borde fino.
fn draw_card(painter: &mut Painter<'_>, theme: &Theme, rect: Rect) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = CARD_RADIUS.min(rect.w / 2.0).min(rect.h / 2.0);
    painter.rounded_rect(rect, radius, theme.card)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)
}

/// Resaltado suave de una fila bajo el ratón.
fn draw_row_hover(
    painter: &mut Painter<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
) -> Result<()> {
    let rect = Rect::new(x + 6.0, y + 4.0, (width - 12.0).max(0.0), ROW_H - 8.0);
    painter.rounded_rect(rect, 10.0, theme.glass)
}

#[allow(clippy::too_many_arguments)]
fn draw_nav(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
    label: &str,
    hint: &str,
    active: bool,
    hovered: bool,
) -> Result<()> {
    if active {
        painter.rounded_rect(rect, 12.0, theme.glass_strong)?;
        let bar = Rect::new(rect.x + 1.0, rect.y + 13.0, 3.0, (rect.h - 26.0).max(0.0));
        painter.rounded_rect(bar, 1.5, theme.accent)?;
    } else if hovered {
        painter.rounded_rect(rect, 12.0, theme.glass)?;
    }
    let icon_color = if active || hovered {
        theme.text
    } else {
        theme.muted
    };
    let badge = Rect::new(rect.x + 12.0, rect.y + (rect.h - 30.0) / 2.0, 30.0, 30.0);
    widgets::icon_badge(painter, badge, glyph, icon_color, 15.0)?;
    let text_x = rect.x + 52.0;
    let text_w = (rect.w - 62.0).max(0.0);
    painter.text(
        label,
        Rect::new(text_x, rect.y + 7.0, text_w, 18.0),
        TextStyle::new(
            13.0,
            600,
            if active || hovered {
                theme.text
            } else {
                theme.muted
            },
            Align::Left,
        ),
    )?;
    painter.text(
        hint,
        Rect::new(text_x, rect.y + 25.0, text_w, 16.0),
        TextStyle::new(11.0, 400, theme.muted, Align::Left),
    )?;
    painter.region(id, rect);
    Ok(())
}

fn segmented_rect(x: f32, y: f32, row_w: f32) -> Rect {
    Rect::new(
        x + row_w - 20.0 - SEGMENTED_W,
        y + (ROW_H - 32.0) / 2.0,
        SEGMENTED_W,
        32.0,
    )
}

fn switch_rect(x: f32, y: f32, row_w: f32) -> Rect {
    Rect::new(
        x + row_w - 20.0 - SWITCH_W,
        y + (ROW_H - 24.0) / 2.0,
        SWITCH_W,
        24.0,
    )
}

fn draw_separator(
    painter: &mut Painter<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
) -> Result<()> {
    if width > 40.0 {
        painter.hline(x + 20.0, y, width - 40.0, 1.0, theme.line)?;
    }
    Ok(())
}

/// Parte `text` en líneas que quepan en `max_width` según `measure`. Como mucho
/// `max_lines` líneas; si sobra texto, la última termina en puntos suspensivos.
fn wrap_lines(
    measure: &dyn Fn(&str) -> f32,
    text: &str,
    max_width: f32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if current.is_empty() || measure(&candidate) <= max_width {
            current = candidate;
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if max_lines > 0 && lines.len() > max_lines {
        let rest = lines.split_off(max_lines - 1);
        let mut last = rest.join(" ");
        last.push('…');
        lines.push(last);
    }
    lines
}

/// Fila de la tarjeta: título, descripción opcional y hueco del control a la derecha.
#[allow(clippy::too_many_arguments)]
fn draw_row(
    painter: &mut Painter<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    title: &str,
    hint: &str,
    control_w: f32,
) -> Result<()> {
    let text_w = (width - 20.0 - control_w - 24.0 - 20.0).max(0.0);
    if text_w <= 20.0 {
        return Ok(());
    }
    let has_hint = !hint.is_empty();
    let hint_size = 11.5;
    let wrapped = has_hint.then(|| {
        wrap_lines(
            &|text| painter.measure_text(text, hint_size, 400),
            hint,
            text_w,
            2,
        )
    });
    // Un aviso de más de una línea ocupa dos renglones dentro de la misma fila.
    let multiline = wrapped.as_ref().is_some_and(|lines| lines.len() > 1);
    let title_y = if multiline {
        y + 10.0
    } else if has_hint {
        y + 14.0
    } else {
        y + (ROW_H - 20.0) / 2.0
    };
    painter.text(
        title,
        Rect::new(x + 20.0, title_y, text_w, 20.0),
        TextStyle::new(13.5, 600, theme.text, Align::Left),
    )?;
    if let Some(lines) = &wrapped {
        if multiline {
            for (index, line) in lines.iter().enumerate() {
                painter.text(
                    line,
                    Rect::new(x + 20.0, y + 32.0 + index as f32 * 14.0, text_w, 15.0),
                    TextStyle::new(hint_size, 400, theme.muted, Align::Left),
                )?;
            }
        } else {
            painter.text(
                hint,
                Rect::new(x + 20.0, y + 35.0, text_w, 16.0),
                TextStyle::new(hint_size, 400, theme.muted, Align::Left),
            )?;
        }
    }
    Ok(())
}

/// Respaldo en español de las filas nuevas de Ajustes → Varios.
fn settings_extras_fallback(key: &str) -> &'static str {
    match key {
        "settings.extras" => "Varios",
        "settings.extras.hint" => "Activa o desactiva los widgets de la pestaña Varios.",
        "nav.extras" => "Varios",
        "nav.extras.hint" => "Widgets de la pestaña Varios",
        "settings.group.extras" => "Widgets",
        "settings.extras.weather" => "Mostrar el clima",
        "settings.extras.stopwatch" => "Mostrar el cronómetro",
        "settings.extras.shortcuts" => "Mostrar los accesos directos",
        "settings.extras.reminders" => "Mostrar los recordatorios",
        "settings.extras.shutdown" => "Mostrar el temporizador de apagado",
        "settings.tabs" => "Apartados",
        "settings.tabs.hint" => {
            "Elige qué pestañas aparecen en la isla. Inicio siempre está visible."
        }
        "nav.tabs" => "Apartados",
        "nav.tabs.hint" => "Pestañas visibles en la isla",
        "settings.group.tabs" => "Pestañas de la isla",
        "settings.tabs.running.hint" => "Trabajos activos y su progreso.",
        "settings.tabs.tools.hint" => "Conversión de archivos y utilidades.",
        "settings.tabs.notes.hint" => "Notas rápidas guardadas en el equipo.",
        "settings.tabs.calendar.hint" => "Eventos y recordatorios.",
        "settings.tabs.search.hint" => "Búsqueda unificada de apps, archivos y ajustes.",
        "settings.tabs.music.hint" => "Reproductor y carátula de la música actual.",
        "settings.tabs.performance.hint" => "Métricas del sistema y superposición (HUD).",
        "settings.tabs.downloads.hint" => "Gestor de descargas de vídeo y audio.",
        "settings.tabs.screentime.hint" => "Tiempo de uso por aplicación.",
        "settings.tabs.ports.hint" => "Puertos en escucha y procesos que los usan.",
        "settings.tabs.extras.hint" => "Clima, apagado, cronómetro y más.",
        _ => "",
    }
}

/// Respaldo en español de las claves de Ajustes → Atajos mientras no estén en los locales.
fn settings_hotkeys_fallback(key: &str) -> &'static str {
    match key {
        "settings.hotkeys" => "Atajos",
        "settings.hotkeys.hint" => {
            "Opciones de teclado opcionales; todas desactivadas por defecto."
        }
        "nav.hotkeys" => "Atajos",
        "nav.hotkeys.hint" => "Atajos opcionales de teclado",
        "settings.group.hotkeys" => "Teclado",
        "settings.hotkeys.global_open" => "Atajo global para abrir DUX",
        "settings.hotkeys.global_open.hint" => {
            "Ctrl+Alt+Espacio · funciona con DUX en segundo plano."
        }
        "settings.hotkeys.arrow_tabs" => "Cambiar de apartado con ← →",
        "settings.hotkeys.arrow_tabs.hint" => "Con la isla abierta y sin escribir en un campo.",
        _ => "",
    }
}

/// Texto de una clave de Ajustes con respaldo en español para las claves nuevas.
fn settings_text(key: &str) -> String {
    let fallback = settings_extras_fallback(key);
    if !fallback.is_empty() {
        return tr(key, fallback);
    }
    let fallback = settings_hotkeys_fallback(key);
    if !fallback.is_empty() {
        return tr(key, fallback);
    }
    i18n::t(key)
}

/// Texto traducido de una clave nueva con respaldo en español mientras no esté en los locales.
fn tr(key: &str, fallback: &str) -> String {
    let value = i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Nombre visible de una app a partir de su clave: sin ruta ni `.exe`, `_` y `-` como
/// espacios y cada palabra con inicial mayúscula ("media_player" → "Media Player").
pub fn display_app_name(key: &str) -> String {
    let trimmed = key.trim();
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    let lowered = base.to_lowercase();
    let stem = lowered.strip_suffix(".exe").unwrap_or(&lowered);
    let mut name = String::new();
    for word in stem.split(|c: char| c == '_' || c == '-' || c.is_whitespace()) {
        if word.is_empty() {
            continue;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            name.extend(first.to_uppercase());
            name.push_str(chars.as_str());
        }
    }
    if name.is_empty() {
        tr("screentime.unknown_app", "Desconocida")
    } else {
        name
    }
}

/// Duración compacta en el idioma activo: "2 h 15 min", "45 min", "30 s"; en inglés
/// "2h 15m", "45m", "30s"; cero se muestra como "0 min" / "0m".
pub fn format_duration(seconds: u64) -> String {
    format_duration_in(seconds, i18n::language() == "en")
}

/// Igual que [`format_duration`] con el idioma indicado (pruebas).
pub fn format_duration_in(seconds: u64, english: bool) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        if minutes > 0 {
            if english {
                format!("{hours}h {minutes}m")
            } else {
                format!("{hours} h {minutes} min")
            }
        } else if english {
            format!("{hours}h")
        } else {
            format!("{hours} h")
        }
    } else if minutes > 0 {
        if english {
            format!("{minutes}m")
        } else {
            format!("{minutes} min")
        }
    } else if seconds > 0 {
        if english {
            format!("{seconds}s")
        } else {
            format!("{seconds} s")
        }
    } else if english {
        "0m".to_string()
    } else {
        "0 min".to_string()
    }
}

/// Recorta `text` con puntos suspensivos si supera `max_width` según `measure_text`.
fn fit_text(painter: &Painter<'_>, text: &str, max_width: f32, size: f32, weight: u16) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let ellipsis = '…';
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push(ellipsis);
        if painter.measure_text(&candidate, size, weight) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut result: String = chars[..lo].iter().collect();
    result.push(ellipsis);
    result
}

/// Scroll máximo útil para `items` filas de [`LIST_ROW_H`] en el alto visible de la lista.
fn list_max_scroll(items: usize) -> f32 {
    (items as f32 * LIST_ROW_H - LIST_H).max(0.0)
}

fn clamp_scroll(scroll: f32, max: f32) -> f32 {
    if scroll.is_finite() {
        scroll.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Rango `[primera, última)` de filas que tocan el alto visible para un `scroll` dado.
fn visible_rows(scroll: f32, count: usize, viewport_h: f32) -> (usize, usize) {
    if count == 0 || viewport_h <= 0.0 || !scroll.is_finite() || !viewport_h.is_finite() {
        return (0, 0);
    }
    let first = ((scroll / LIST_ROW_H).floor() as usize).min(count);
    let last = (((scroll + viewport_h) / LIST_ROW_H).ceil() as usize).min(count);
    (first, last.max(first))
}

/// Área interior de una tarjeta-lista donde se recortan y registran las filas.
fn list_clip(rect: Rect) -> Rect {
    Rect::new(
        rect.x + 1.0,
        rect.y + 1.0,
        (rect.w - 2.0).max(0.0),
        (rect.h - 2.0).max(0.0),
    )
}

/// Registra la región de una fila solo en su parte visible dentro de `clip`.
fn register_row(painter: &mut Painter<'_>, id: &'static str, row: Rect, index: usize, clip: Rect) {
    let top = row.y.max(clip.y);
    let bottom = (row.y + row.h).min(clip.y + clip.h);
    if bottom > top {
        painter.region_with(id, Rect::new(row.x, top, row.w, bottom - top), index as u64);
    }
}

fn draw_empty_list(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, text: &str) -> Result<()> {
    painter.text(
        text,
        Rect::new(
            rect.x + 16.0,
            rect.y,
            (rect.w - 32.0).max(0.0),
            rect.h.max(0.0),
        ),
        TextStyle::new(12.0, 400, theme.muted, Align::Center),
    )
}

/// Botón pill secundario de las listas; registra la región con `extra` e `id`.
#[allow(clippy::too_many_arguments)]
fn draw_list_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    label: &str,
    hovered: bool,
    extra: u64,
    clip: Rect,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let fill = if hovered {
        theme.glass_hover
    } else {
        theme.glass_strong
    };
    painter.rounded_rect(rect, radius, fill)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    painter.text(
        label,
        rect,
        TextStyle::new(11.5, 600, theme.text, Align::Center),
    )?;
    let top = rect.y.max(clip.y);
    let bottom = (rect.y + rect.h).min(clip.y + clip.h);
    if bottom > top {
        painter.region_with(id, Rect::new(rect.x, top, rect.w, bottom - top), extra);
    }
    Ok(())
}

/// Barra fina de scroll a la derecha de una lista con desbordamiento.
fn draw_scrollbar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    scroll: f32,
    max_scroll: f32,
    content_h: f32,
) -> Result<()> {
    if max_scroll <= 0.0 || !max_scroll.is_finite() {
        return Ok(());
    }
    let track = (rect.h - 16.0).max(0.0);
    if track <= 0.0 {
        return Ok(());
    }
    let thumb = (track * track / content_h.max(1.0)).clamp(LIST_SCROLL_MIN.min(track), track);
    let ratio = (scroll / max_scroll).clamp(0.0, 1.0);
    let y = rect.y + 8.0 + (track - thumb) * ratio;
    painter.rounded_rect(
        Rect::new(rect.x + rect.w - 8.0, y, LIST_SCROLL_THUMB, thumb),
        LIST_SCROLL_THUMB / 2.0,
        theme.muted.with_alpha(110),
    )
}

#[cfg(test)]
#[path = "../tests/unit/lib_tests.rs"]
mod tests;

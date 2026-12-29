//! Ventana de ajustes de DUX: secciones General, Isla, Inicio, Atajos, Apartados, Varios,
//! Tiempo de pantalla y Acerca de.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

use dux_core::clock::ClockFormat;
use dux_core::config::{
    AppConfig, HOME_NAME_MAX_CHARS, HOTKEY_MOD_ALT, HOTKEY_MOD_CONTROL, HOTKEY_MOD_SHIFT,
    HOTKEY_MOD_WIN, HotkeyShortcut, effective_open_shortcut, is_modifier_key, normalize_app_key,
    normalize_disabled_tabs, normalize_hidden_apps, normalize_home_name, normalize_shortcut,
};
use dux_core::i18n;
use dux_ui::input::{Key as EditKey, TextField};
use dux_ui::motion::{self, Anim, CONTENT_MS, HOVER_MS, SLIDE_DIP};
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
    Home,
    Hotkeys,
    Tabs,
    Extras,
    ScreenTime,
    About,
}

/// Ids de región de navegación y opciones.
pub const NAV_GENERAL: &str = "nav.general";
pub const NAV_ISLAND: &str = "nav.island";
pub const NAV_HOME: &str = "nav.home";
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
/// Interruptores de los bloques de Inicio y campo de nombre del saludo.
pub const TOGGLE_HOME_SUMMARY: &str = "home.summary";
pub const TOGGLE_HOME_WEATHER: &str = "home.weather";
pub const TOGGLE_HOME_EVENTS: &str = "home.events";
pub const TOGGLE_HOME_TASKS: &str = "home.tasks";
pub const HOME_NAME_FIELD: &str = "home.name";
/// Botones del atajo global configurable (Ajustes → Atajos).
pub const CHANGE_SHORTCUT: &str = "hotkeys.shortcut.change";
pub const RESET_SHORTCUT: &str = "hotkeys.shortcut.reset";
/// Botón «Ver en GitHub» de Acerca de: abre el repositorio del proyecto.
pub const ABOUT_GITHUB: &str = "about.github";
/// Fila de un componente de terceros en la vista de licencias; `extra` es su índice en [`THIRD_PARTY`].
pub const ABOUT_THIRD_PARTY: &str = "about.third_party";
/// Fila «Licencias de terceros» de Acerca de: abre la vista opcional con las licencias.
pub const ABOUT_LICENSES: &str = "about.licenses";
/// Botón «Volver» de la vista de licencias de terceros.
pub const ABOUT_BACK: &str = "about.licenses.back";
/// Enlace a los avisos completos (`THIRD_PARTY.md`) dentro de la vista de licencias.
pub const ABOUT_NOTICES: &str = "about.licenses.notices";

/// Repositorio del proyecto en GitHub.
const REPO_URL: &str = "https://github.com/EDAKZIN/DUX";
/// Avisos completos de los componentes de terceros en el repositorio.
const NOTICES_URL: &str = "https://github.com/EDAKZIN/DUX/blob/main/resources/THIRD_PARTY.md";

/// Componente de terceros que DUX usa como programa aparte. La fila de Acerca de muestra
/// nombre, versión y licencia, y abre `url` al pulsarla.
struct ThirdParty {
    name: &'static str,
    version: &'static str,
    license: &'static str,
    url: &'static str,
}

/// Componentes open source empaquetados con DUX. Debe coincidir con `resources/sidecars.json`,
/// `scripts/fetch-presentmon.ps1` y `resources/THIRD_PARTY.md`.
const THIRD_PARTY: [ThirdParty; 5] = [
    ThirdParty {
        name: "FFmpeg / FFprobe",
        version: "n9.1-58-gdc3fa0e87b",
        license: "LGPL-3.0",
        url: "https://github.com/BtbN/FFmpeg-Builds",
    },
    ThirdParty {
        name: "yt-dlp",
        version: "2026.12.12",
        license: "Unlicense",
        url: "https://github.com/yt-dlp/yt-dlp",
    },
    ThirdParty {
        name: "gallery-dl",
        version: "1.32.23",
        license: "GPL-2.0",
        url: "https://codeberg.org/mikf/gallery-dl",
    },
    ThirdParty {
        name: "PDFium",
        version: "162.0.8230.0",
        license: "BSD-3-Clause",
        url: "https://github.com/bblanchon/pdfium-binaries",
    },
    ThirdParty {
        name: "PresentMon",
        version: "2.6.1",
        license: "MIT",
        url: "https://github.com/GameTechDev/PresentMon",
    },
];

/// Los 4 interruptores de bloques de Inicio en el orden en que se dibujan.
pub const HOME_TOGGLES: [&str; 4] = [
    TOGGLE_HOME_SUMMARY,
    TOGGLE_HOME_WEATHER,
    TOGGLE_HOME_EVENTS,
    TOGGLE_HOME_TASKS,
];

/// Modificadores que acompañan a una tecla pulsada en la ventana de Ajustes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyMods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl KeyMods {
    /// `true` si hay al menos un modificador pulsado.
    pub fn any(self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }
}

/// Resultado de entregar una tecla a la vista de Ajustes.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyResult {
    /// La tecla no afecta a la vista.
    Ignored,
    /// Cambia el estado visual (foco, captura, cursor) sin tocar la configuración.
    Changed,
    /// Nueva configuración que la app debe guardar y aplicar.
    Config(Box<AppConfig>),
}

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
const HERO_H: f32 = 92.0;
const LOGO_SIDEBAR: f32 = 40.0;
const LOGO_ABOUT: f32 = 48.0;
/// Separación entre grupos de Acerca de (más compacta que el resto de secciones).
const ABOUT_GROUP_GAP: f32 = 18.0;
/// Alto de cada fila de la lista de licencias de terceros.
const ABOUT_ROW_H: f32 = 26.0;
const ABOUT_LIST_PAD: f32 = 5.0;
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
/// Ancho del campo «Tu nombre» en Ajustes → Inicio y alto de la caja de texto.
const HOME_NAME_FIELD_W: f32 = 210.0;
const FIELD_H: f32 = 34.0;
/// Alto de los botones de acción (Cambiar atajo / Restablecer).
const ACTION_BTN_H: f32 = 32.0;
const VK_TAB_KEY: u32 = 0x09;
const VK_ENTER_KEY: u32 = 0x0D;
const VK_ESCAPE_KEY: u32 = 0x1B;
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
    /// Ajustes → Atajos: esperando la combinación para el atajo global.
    capture_shortcut: bool,
    /// Ajustes → Inicio: el campo de nombre tiene el foco de edición.
    name_focused: bool,
    /// Campo de texto de «Tu nombre» (scroll y parpadeo incluidos); se dibuja con `&self`.
    name_field: RefCell<TextField>,
    /// Enlace pendiente de abrir tras pulsar en Acerca de.
    link: Option<&'static str>,
    /// Acerca de: vista opcional con las licencias de terceros abierta.
    licenses_open: bool,
    /// La app activa las animaciones; sin ellas todo cambio se aplica asentado.
    motion: bool,
    /// Nivel 0..=1 del hover vigente y del que se está desvaneciendo.
    hover_level: f32,
    hover_anim: Anim,
    hover_out: Option<(&'static str, u64)>,
    hover_out_anim: Anim,
    hover_out_level: f32,
    /// Sección saliente mientras dura el cruce hacia `section`, con su progreso 0..=1.
    section_from: Option<Section>,
    section_anim: Anim,
    section_mix: f32,
    /// Objetivos del scroll suave de cada lista (la rueda los mueve; el tick aproxima).
    scroll_activity_target: f32,
    scroll_hidden_target: f32,
    /// Instante del último tick de animación para integrar el tiempo transcurrido.
    last_tick: Option<Instant>,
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
            capture_shortcut: false,
            name_focused: false,
            name_field: RefCell::new(TextField::with_text(true, &config.home.name)),
            link: None,
            licenses_open: false,
            motion: false,
            hover_level: 0.0,
            hover_anim: Anim::settled(0.0),
            hover_out: None,
            hover_out_anim: Anim::settled(0.0),
            hover_out_level: 0.0,
            section_from: None,
            section_anim: Anim::settled(1.0),
            section_mix: 1.0,
            scroll_activity_target: 0.0,
            scroll_hidden_target: 0.0,
            last_tick: None,
        }
    }

    /// Activa o desactiva las animaciones de hover, sección y scroll suave.
    /// Desactivadas (por defecto) la vista pinta siempre el estado final.
    pub fn set_motion(&mut self, on: bool) {
        if self.motion == on {
            return;
        }
        self.motion = on;
        if !on {
            self.settle_motion();
        }
    }

    /// `true` si las animaciones están activas.
    pub fn motion_enabled(&self) -> bool {
        self.motion
    }

    /// Fija todos los valores animados en su estado final y olvida el reloj.
    fn settle_motion(&mut self) {
        self.hover_out = None;
        self.hover_out_level = 0.0;
        self.hover_level = if self.hover.is_some() { 1.0 } else { 0.0 };
        self.hover_anim = Anim::settled(self.hover_level);
        self.section_from = None;
        self.section_mix = 1.0;
        self.section_anim = Anim::settled(1.0);
        self.scroll_activity_target = self.scroll_activity;
        self.scroll_hidden_target = self.scroll_hidden;
        self.last_tick = None;
    }

    /// Avanza las animaciones hasta `now` y devuelve `true` mientras quede alguna
    /// en curso (la app solo mantiene armado su tick en ese caso).
    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.motion {
            return false;
        }
        let dt_ms = self
            .last_tick
            .map(|last| now.saturating_duration_since(last).as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        self.last_tick = Some(now);
        let mut active = false;
        if self.hover.is_some() {
            self.hover_level = self.hover_anim.value(now);
            active |= !self.hover_anim.finished(now);
        } else {
            self.hover_level = 0.0;
        }
        if self.hover_out.is_some() {
            if self.hover_out_anim.finished(now) {
                self.hover_out = None;
                self.hover_out_level = 0.0;
            } else {
                self.hover_out_level = self.hover_out_anim.value(now);
                active = true;
            }
        }
        if self.section_from.is_some() {
            if self.section_anim.finished(now) {
                self.section_from = None;
                self.section_mix = 1.0;
            } else {
                self.section_mix = self.section_anim.value(now);
                active = true;
            }
        } else {
            self.section_mix = 1.0;
        }
        let activity_max = list_max_scroll(self.activity_rows().len());
        let hidden_max = list_max_scroll(self.config.screentime.hidden_apps.len());
        self.scroll_activity_target = clamp_scroll(self.scroll_activity_target, activity_max);
        self.scroll_hidden_target = clamp_scroll(self.scroll_hidden_target, hidden_max);
        active |= smooth_scroll_step(
            &mut self.scroll_activity,
            self.scroll_activity_target,
            dt_ms,
        );
        active |= smooth_scroll_step(&mut self.scroll_hidden, self.scroll_hidden_target, dt_ms);
        if !active {
            self.last_tick = None;
        }
        active
    }

    /// Sincroniza la vista con la configuración vigente (por ejemplo tras recargar el archivo).
    pub fn set_config(&mut self, config: &AppConfig) {
        self.config = config.clone();
        // Con el campo enfocado manda lo que escribe el usuario; si no, se refleja el nombre guardado.
        if !self.name_focused {
            let mut field = self.name_field.borrow_mut();
            if field.edit.text() != self.config.home.name {
                field.edit.set_text(&self.config.home.name);
                field.scroll = 0.0;
            }
        }
        self.clamp_scrolls();
    }

    /// `true` mientras se espera la combinación del atajo global (modo captura).
    pub fn is_capturing(&self) -> bool {
        self.capture_shortcut
    }

    /// `true` si el campo «Tu nombre» tiene el foco de edición.
    pub fn name_focused(&self) -> bool {
        self.name_focused
    }

    /// Estado del parpadeo del cursor del campo de nombre.
    pub fn set_blink(&mut self, on: bool) {
        self.name_field.borrow_mut().blink_on = on;
    }

    /// `true` si el bloque de Inicio `id` se puede activar: sus dependencias están activas.
    /// Clima depende de Varios, Próximos eventos de Calendario y Tareas de la pestaña Tareas.
    pub fn home_block_enabled(&self, id: &str) -> bool {
        match id {
            TOGGLE_HOME_WEATHER => self.config.extras.weather_enabled,
            TOGGLE_HOME_EVENTS => !self
                .config
                .tabs
                .disabled
                .iter()
                .any(|key| key == "calendar"),
            TOGGLE_HOME_TASKS => !self.config.tabs.disabled.iter().any(|key| key == "running"),
            _ => true,
        }
    }

    /// Teclado dirigido a la vista: captura del atajo global o edición del nombre.
    pub fn key(&mut self, vk: u32, mods: KeyMods) -> KeyResult {
        // Esc cierra la vista de licencias antes que la ventana de Ajustes.
        if vk == VK_ESCAPE_KEY && !mods.any() && self.licenses_open {
            self.licenses_open = false;
            return KeyResult::Changed;
        }
        if self.capture_shortcut {
            if vk == VK_ESCAPE_KEY && !mods.any() {
                self.capture_shortcut = false;
                return KeyResult::Changed;
            }
            // Solo modificadores (Ctrl, Alt, Mayús, Win) no forman una combinación.
            if is_modifier_key(vk) {
                return KeyResult::Ignored;
            }
            let Some(shortcut) = shortcut_from_key(vk, mods) else {
                return KeyResult::Ignored;
            };
            self.capture_shortcut = false;
            self.config.hotkeys.global_open_shortcut = Some(shortcut);
            return KeyResult::Config(Box::new(self.config.clone()));
        }
        if self.name_focused {
            return self.key_name(vk, mods);
        }
        KeyResult::Ignored
    }

    /// Inserta un carácter en el campo de nombre si tiene el foco y cabe en el límite.
    pub fn char_input(&mut self, ch: char) -> Option<AppConfig> {
        if !self.name_focused || self.capture_shortcut || ch.is_control() {
            return None;
        }
        if self.name_room() == 0 {
            return None;
        }
        let changed = self.name_field.borrow_mut().edit.insert_char(ch);
        if !changed {
            return None;
        }
        self.name_config_if_changed()
    }

    /// Pega texto en el campo de nombre con foco, recortado al límite de caracteres.
    pub fn paste(&mut self, text: &str) -> Option<AppConfig> {
        if !self.name_focused || self.capture_shortcut {
            return None;
        }
        let room = self.name_room();
        if room == 0 {
            return None;
        }
        let clipped: String = text.chars().take(room).collect();
        if clipped.is_empty() {
            return None;
        }
        let changed = self.name_field.borrow_mut().edit.paste(&clipped);
        if !changed {
            return None;
        }
        self.name_config_if_changed()
    }

    /// Texto seleccionado en el campo de nombre, si lo hay.
    pub fn copy(&self) -> Option<String> {
        self.name_focused
            .then(|| self.name_field.borrow().edit.copy())
            .flatten()
    }

    /// Corta la selección del campo de nombre; devuelve la config nueva si cambió.
    pub fn cut(&mut self) -> Option<AppConfig> {
        if !self.name_focused || self.capture_shortcut {
            return None;
        }
        self.name_field.borrow_mut().edit.cut()?;
        self.name_config_if_changed()
    }

    /// Caracteres que aún caben en el nombre (sin contar la selección que se reemplaza).
    fn name_room(&self) -> usize {
        let field = self.name_field.borrow();
        let text = field.edit.text();
        let total = text.chars().count();
        let selected = field
            .edit
            .selection()
            .map_or(0, |(start, end)| text[start..end].chars().count());
        HOME_NAME_MAX_CHARS.saturating_sub(total.saturating_sub(selected))
    }

    /// Config nueva si el texto del campo produce un nombre normalizado distinto al guardado.
    fn name_config_if_changed(&mut self) -> Option<AppConfig> {
        let normalized = normalize_home_name(self.name_field.borrow().edit.text());
        if normalized == self.config.home.name {
            return None;
        }
        self.config.home.name = normalized;
        Some(self.config.clone())
    }

    fn key_name(&mut self, vk: u32, mods: KeyMods) -> KeyResult {
        if (mods.alt || mods.win) && vk != VK_ESCAPE_KEY {
            return KeyResult::Ignored;
        }
        match vk {
            VK_ESCAPE_KEY | VK_ENTER_KEY | VK_TAB_KEY => {
                self.blur_name();
                KeyResult::Changed
            }
            0x41 if mods.ctrl => {
                let changed = self.name_field.borrow_mut().edit.select_all();
                if changed {
                    KeyResult::Changed
                } else {
                    KeyResult::Ignored
                }
            }
            0x5A if mods.ctrl && !mods.shift => {
                let changed = self.name_field.borrow_mut().edit.undo();
                if changed {
                    self.name_config_result()
                } else {
                    KeyResult::Ignored
                }
            }
            0x59 if mods.ctrl => {
                let changed = self.name_field.borrow_mut().edit.redo();
                if changed {
                    self.name_config_result()
                } else {
                    KeyResult::Ignored
                }
            }
            // Copiar, cortar y pegar los coordina la app con el portapapeles.
            0x43 | 0x58 | 0x56 if mods.ctrl => KeyResult::Ignored,
            _ => {
                let Some(key) = edit_key_for(vk) else {
                    return KeyResult::Ignored;
                };
                let changed = self
                    .name_field
                    .borrow_mut()
                    .edit
                    .key(key, mods.ctrl, mods.shift);
                if !changed {
                    return KeyResult::Ignored;
                }
                self.name_config_result()
            }
        }
    }

    /// Resultado tras editar el nombre: config si cambió el nombre guardado o `Changed`
    /// si solo se movió el cursor o la selección (hay que repintar el cursor).
    fn name_config_result(&mut self) -> KeyResult {
        match self.name_config_if_changed() {
            Some(config) => KeyResult::Config(Box::new(config)),
            None => KeyResult::Changed,
        }
    }

    /// Quita el foco del campo de nombre y lo sincroniza con el nombre normalizado guardado.
    fn blur_name(&mut self) {
        if !self.name_focused {
            return;
        }
        self.name_focused = false;
        let name = self.config.home.name.clone();
        let mut field = self.name_field.borrow_mut();
        if field.edit.text() != name {
            field.edit.set_text(&name);
            field.scroll = 0.0;
        }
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
        self.set_hover_region_at(hit.map(|id| (id, 0)), Instant::now());
    }

    /// Fija a la vez el id y el `extra` de la región bajo el ratón. Devuelve `true` si cambió.
    pub fn set_hover_region(&mut self, hit: Option<(&'static str, u64)>) -> bool {
        self.set_hover_region_at(hit, Instant::now())
    }

    /// Como [`Self::set_hover_region`] con reloj explícito para animar el cambio desde `now`.
    pub fn set_hover_region_at(&mut self, hit: Option<(&'static str, u64)>, now: Instant) -> bool {
        let id = hit.map(|(id, _)| id);
        let extra = hit.map(|(_, extra)| extra).unwrap_or(0);
        if self.hover == id && self.hover_extra == extra {
            return false;
        }
        if !self.motion {
            self.hover = id;
            self.hover_extra = extra;
            self.hover_level = if id.is_some() { 1.0 } else { 0.0 };
            self.hover_anim = Anim::settled(self.hover_level);
            self.hover_out = None;
            self.hover_out_level = 0.0;
            return true;
        }
        let previous = self
            .hover
            .map(|prev| (prev, self.hover_extra, self.hover_level));
        let mut from = 0.0;
        if let Some((prev_id, prev_extra, prev_level)) = previous
            && prev_level > 0.001
        {
            self.hover_out = Some((prev_id, prev_extra));
            self.hover_out_anim = Anim::new(now, prev_level, 0.0, HOVER_MS);
            self.hover_out_level = prev_level;
        }
        // Volver a la región que se desvanecía continúa desde su nivel actual.
        if let Some((out_id, out_extra)) = self.hover_out
            && Some(out_id) == id
            && out_extra == extra
        {
            from = self.hover_out_level;
            self.hover_out = None;
            self.hover_out_level = 0.0;
        }
        self.hover = id;
        self.hover_extra = extra;
        let to = if id.is_some() { 1.0 } else { 0.0 };
        self.hover_anim = Anim::new(now, from, to, HOVER_MS);
        self.hover_level = self.hover_anim.value(now);
        if self.last_tick.is_none() {
            self.last_tick = Some(now);
        }
        true
    }

    /// Nivel de hover 0..=1 de una región: sube al entrar y baja al salir.
    fn hover_level_of(&self, id: &str, extra: u64) -> f32 {
        let mut level = 0.0_f32;
        if self.hover_is(id, extra) {
            level = self.hover_level;
        }
        if let Some((out_id, out_extra)) = self.hover_out
            && out_id == id
            && out_extra == extra
        {
            level = level.max(self.hover_out_level);
        }
        level.clamp(0.0, 1.0)
    }

    /// Nivel de hover máximo de un grupo de regiones (por ejemplo las opciones de un
    /// selector segmentado).
    fn hover_level_any(&self, ids: &[&str]) -> f32 {
        if !self.hovered(ids) && !self.hover_out.is_some_and(|(id, _)| ids.contains(&id)) {
            return 0.0;
        }
        ids.iter()
            .map(|id| self.hover_level_of(id, 0))
            .fold(0.0_f32, f32::max)
    }

    fn hovered(&self, ids: &[&str]) -> bool {
        self.hover.is_some_and(|hit| ids.contains(&hit))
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
        self.wheel_at(delta, Instant::now())
    }

    /// Como [`Self::wheel`] con reloj explícito. Con animaciones activas la rueda mueve
    /// el objetivo suave y el tick acerca el desplazamiento dibujado; sin ellas salta.
    pub fn wheel_at(&mut self, delta: i32, now: Instant) -> bool {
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
        let step = delta as f32 / 120.0 * LIST_ROW_H * LIST_ROWS_PER_NOTCH;
        if !step.is_finite() || step == 0.0 {
            return false;
        }
        let (field, target) = if over_hidden {
            (&mut self.scroll_hidden, &mut self.scroll_hidden_target)
        } else {
            (&mut self.scroll_activity, &mut self.scroll_activity_target)
        };
        let before = if self.motion {
            if target.is_finite() { *target } else { 0.0 }
        } else if field.is_finite() {
            *field
        } else {
            0.0
        };
        let next = (before - step).clamp(0.0, max);
        if self.motion {
            *target = next;
            if self.last_tick.is_none() {
                self.last_tick = Some(now);
            }
        } else {
            *field = next;
            *target = next;
        }
        (next - before).abs() > f32::EPSILON
    }

    fn clamp_scrolls(&mut self) {
        let activity_max = list_max_scroll(self.activity_rows().len());
        self.scroll_activity = clamp_scroll(self.scroll_activity, activity_max);
        self.scroll_activity_target = clamp_scroll(self.scroll_activity_target, activity_max);
        let hidden_max = list_max_scroll(self.config.screentime.hidden_apps.len());
        self.scroll_hidden = clamp_scroll(self.scroll_hidden, hidden_max);
        self.scroll_hidden_target = clamp_scroll(self.scroll_hidden_target, hidden_max);
    }

    fn hover_is(&self, id: &str, extra: u64) -> bool {
        self.hover == Some(id) && self.hover_extra == extra
    }

    /// Cambia de sección; con animaciones activas la anterior se desvanece mientras
    /// la nueva entra con un leve deslizamiento desde abajo.
    fn navigate(&mut self, section: Section, now: Instant) {
        self.licenses_open = false;
        if self.section == section {
            return;
        }
        let previous = self.section;
        self.section = section;
        if self.motion {
            self.section_from = Some(previous);
            self.section_mix = 0.0;
            self.section_anim = Anim::new(now, 0.0, 1.0, CONTENT_MS);
            if self.last_tick.is_none() {
                self.last_tick = Some(now);
            }
        } else {
            self.section_from = None;
            self.section_mix = 1.0;
            self.section_anim = Anim::settled(1.0);
        }
    }

    /// Aplica un clic por id de región (sin `extra`; los botones de fila usan el índice 0).
    /// Devuelve la configuración nueva si cambió alguna opción; la navegación devuelve
    /// `None` y un id desconocido no hace nada.
    pub fn click(&mut self, hit: &str) -> Option<AppConfig> {
        self.click_region(hit, 0)
    }

    /// Como [`Self::click`] con reloj explícito para animar la transición desde `now`.
    pub fn click_at(&mut self, hit: &str, now: Instant) -> Option<AppConfig> {
        self.click_region_at(hit, 0, now)
    }

    /// Igual que [`Self::click`], con el `extra` de la región pulsada: índice de la fila
    /// en los botones Ocultar (`SCREENTIME_HIDE`) y Mostrar (`SCREENTIME_SHOW`).
    pub fn click_region(&mut self, hit: &str, extra: u64) -> Option<AppConfig> {
        self.click_region_at(hit, extra, Instant::now())
    }

    /// Como [`Self::click_region`] con reloj explícito para las transiciones.
    pub fn click_region_at(&mut self, hit: &str, extra: u64, now: Instant) -> Option<AppConfig> {
        // Cualquier clic fuera del campo de nombre o del botón de captura cierra esos modos.
        if hit != HOME_NAME_FIELD {
            self.blur_name();
        }
        if hit != CHANGE_SHORTCUT {
            self.capture_shortcut = false;
        }
        match hit {
            NAV_GENERAL => {
                self.navigate(Section::General, now);
                None
            }
            NAV_ISLAND => {
                self.navigate(Section::Island, now);
                None
            }
            NAV_HOME => {
                self.navigate(Section::Home, now);
                None
            }
            NAV_HOTKEYS => {
                self.navigate(Section::Hotkeys, now);
                None
            }
            NAV_TABS => {
                self.navigate(Section::Tabs, now);
                None
            }
            NAV_EXTRAS => {
                self.navigate(Section::Extras, now);
                None
            }
            NAV_SCREENTIME => {
                self.navigate(Section::ScreenTime, now);
                None
            }
            NAV_ABOUT => {
                self.navigate(Section::About, now);
                None
            }
            ABOUT_GITHUB => {
                self.link = Some(REPO_URL);
                None
            }
            ABOUT_LICENSES => {
                self.licenses_open = true;
                self.set_hover_region_at(None, now);
                None
            }
            ABOUT_BACK => {
                self.licenses_open = false;
                self.set_hover_region_at(None, now);
                None
            }
            ABOUT_NOTICES => {
                self.link = Some(NOTICES_URL);
                None
            }
            ABOUT_THIRD_PARTY => {
                let index = usize::try_from(extra).ok()?;
                self.link = Some(THIRD_PARTY.get(index)?.url);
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
            HOME_NAME_FIELD => {
                self.name_focused = true;
                None
            }
            CHANGE_SHORTCUT => {
                self.capture_shortcut = true;
                None
            }
            RESET_SHORTCUT => {
                if self.config.hotkeys.global_open_shortcut.take().is_some() {
                    Some(self.config.clone())
                } else {
                    None
                }
            }
            TOGGLE_HOME_SUMMARY => {
                self.config.home.show_summary = !self.config.home.show_summary;
                Some(self.config.clone())
            }
            TOGGLE_HOME_WEATHER => self.toggle_home_block(TOGGLE_HOME_WEATHER),
            TOGGLE_HOME_EVENTS => self.toggle_home_block(TOGGLE_HOME_EVENTS),
            TOGGLE_HOME_TASKS => self.toggle_home_block(TOGGLE_HOME_TASKS),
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
                self.set_hover_region_at(None, now);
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
                self.set_hover_region_at(None, now);
                self.clamp_scrolls();
                Some(self.config.clone())
            }
            _ => None,
        }
    }

    /// Alterna un bloque de Inicio solo si su dependencia está activa; si no, no cambia nada.
    fn toggle_home_block(&mut self, id: &str) -> Option<AppConfig> {
        if !self.home_block_enabled(id) {
            return None;
        }
        match id {
            TOGGLE_HOME_WEATHER => self.config.home.show_weather = !self.config.home.show_weather,
            TOGGLE_HOME_EVENTS => self.config.home.show_events = !self.config.home.show_events,
            TOGGLE_HOME_TASKS => self.config.home.show_tasks = !self.config.home.show_tasks,
            _ => return None,
        }
        Some(self.config.clone())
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

    /// Enlace pendiente de abrir tras un clic en Acerca de. La app lo abre y lo limpia.
    pub fn take_link(&mut self) -> Option<&'static str> {
        self.link.take()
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
        // El contenido se recorta al área útil para que no invada la barra lateral.
        let clip = Rect::new(
            sidebar_w,
            0.0,
            (width - sidebar_w).max(0.0),
            height.max(0.0),
        );
        // Al cambiar de sección la nueva entra con opacidad y un leve deslizamiento
        // desde abajo; así no se solapan textos de dos secciones a mitad del cruce.
        if self.section_from.is_some() && self.section_mix < 0.999 {
            let mix = self.section_mix.clamp(0.0, 1.0);
            if mix > 0.001 {
                let dy = (1.0 - mix) * SLIDE_DIP;
                self.draw_section_header(
                    painter,
                    theme,
                    content_x,
                    content_w,
                    self.section,
                    mix,
                    dy,
                )?;
                painter.push_clip(clip);
                let result = painter.with_opacity(clip, mix, |painter| {
                    painter.with_translate(0.0, dy, |painter| {
                        self.draw_content_for(painter, theme, self.section, content_x, content_w)
                    })
                });
                painter.pop_clip();
                result?;
            }
            return Ok(());
        }
        self.draw_section_header(painter, theme, content_x, content_w, self.section, 1.0, 0.0)?;
        painter.push_clip(clip);
        let result = self.draw_content_for(painter, theme, self.section, content_x, content_w);
        painter.pop_clip();
        result
    }

    /// Título y descripción de una sección, opcionalmente atenuados y desplazados.
    #[allow(clippy::too_many_arguments)]
    fn draw_section_header(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        content_x: f32,
        content_w: f32,
        section: Section,
        alpha: f32,
        dy: f32,
    ) -> Result<()> {
        let (title_key, desc_key) = section_texts(section);
        let bounds = Rect::new(content_x, 0.0, content_w.max(1.0), HEADER_Y + 58.0);
        let paint = |painter: &mut Painter<'_>| -> Result<()> {
            painter.text(
                &settings_text(title_key),
                Rect::new(content_x, HEADER_Y + dy, content_w, 32.0),
                TextStyle::new(24.0, 700, theme.text, Align::Left),
            )?;
            painter.text(
                &settings_text(desc_key),
                Rect::new(content_x, HEADER_Y + 34.0 + dy, content_w, 18.0),
                TextStyle::new(12.5, 400, theme.muted, Align::Left),
            )
        };
        if alpha >= 0.999 {
            paint(painter)
        } else {
            painter.with_opacity(bounds, alpha, paint)
        }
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
                NAV_HOME,
                "\u{E80F}",
                "nav.home",
                "nav.home.hint",
                Section::Home,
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
                self.hover_level_of(id, 0),
            )?;
        }
        Ok(())
    }

    fn draw_content_for(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        section: Section,
        x: f32,
        width: f32,
    ) -> Result<()> {
        match section {
            Section::General => self.draw_general(painter, theme, x, width),
            Section::Island => self.draw_island(painter, theme, x, width),
            Section::Home => self.draw_home_section(painter, theme, x, width),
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
            let hover = self.hover_level_of(TOGGLE_TAB, index as u64);
            if hover > 0.001 {
                draw_row_hover(painter, theme, cx, y, col_w, hover)?;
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
                widgets::switch_hover_mix(
                    painter,
                    theme,
                    TOGGLE_TAB,
                    switch_rect(cx, y, col_w),
                    on,
                    hover,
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

    /// Sección Inicio: nombre opcional para el saludo y bloques visibles en Inicio.
    /// Los bloques que dependen de otro ajuste desactivado se ven atenuados y no responden.
    fn draw_home_section(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        // SALUDO: campo «Tu nombre».
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            &settings_text("settings.group.home.name"),
        )?;
        let card = Rect::new(x, top, width, ROW_H);
        draw_card(painter, theme, card)?;
        self.draw_name_row(painter, theme, x, card.y, width)?;

        // BLOQUES: interruptores de Resumen, Clima, Próximos eventos y Tareas.
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            card.y + card.h + GROUP_GAP,
            &settings_text("settings.group.home.blocks"),
        )?;
        let rows: [(&'static str, bool, &str, &str, &str, &str); 4] = [
            (
                TOGGLE_HOME_SUMMARY,
                self.config.home.show_summary,
                "settings.home.summary",
                "settings.home.summary.hint",
                "settings.home.summary.hint",
                "",
            ),
            (
                TOGGLE_HOME_WEATHER,
                self.config.home.show_weather,
                "settings.home.weather",
                "settings.home.weather.hint",
                "settings.home.weather.locked",
                "Actívalo en Varios.",
            ),
            (
                TOGGLE_HOME_EVENTS,
                self.config.home.show_events,
                "settings.home.events",
                "settings.home.events.hint",
                "settings.home.events.locked",
                "Activa Calendario en Apartados.",
            ),
            (
                TOGGLE_HOME_TASKS,
                self.config.home.show_tasks,
                "settings.home.tasks",
                "settings.home.tasks.hint",
                "settings.home.tasks.locked",
                "Activa Tareas en Apartados.",
            ),
        ];
        let blocks = Rect::new(x, top, width, ROW_H * rows.len() as f32);
        draw_card(painter, theme, blocks)?;
        for (index, (id, on, title_key, hint_key, locked_key, locked_fb)) in
            rows.into_iter().enumerate()
        {
            let y = blocks.y + ROW_H * index as f32;
            if index > 0 {
                draw_separator(painter, theme, x, y, width)?;
            }
            let enabled = self.home_block_enabled(id);
            let hint = if enabled {
                tr(hint_key, settings_home_fallback(hint_key))
            } else {
                tr(locked_key, locked_fb)
            };
            self.draw_toggle_row_enabled(
                painter,
                theme,
                x,
                y,
                width,
                id,
                &tr(title_key, settings_home_fallback(title_key)),
                &hint,
                on,
                enabled,
            )?;
        }
        Ok(())
    }

    /// Fila «Tu nombre (opcional)»: título y ayuda a la izquierda, campo de texto a la derecha.
    fn draw_name_row(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        y: f32,
        width: f32,
    ) -> Result<()> {
        let field_w = HOME_NAME_FIELD_W.min((width - 40.0).max(0.0));
        draw_row(
            painter,
            theme,
            x,
            y,
            width,
            &tr("settings.home.name", "Tu nombre (opcional)"),
            &tr("settings.home.name.hint", "Aparece en el saludo de Inicio."),
            field_w,
        )?;
        let rect = Rect::new(
            x + width - 20.0 - field_w,
            y + (ROW_H - FIELD_H) / 2.0,
            field_w,
            FIELD_H,
        );
        let placeholder = tr("settings.home.name.placeholder", "Escribe tu nombre");
        let mut field = self.name_field.borrow_mut();
        field.draw(
            painter,
            theme,
            HOME_NAME_FIELD,
            rect,
            self.name_focused,
            Some(&placeholder),
        )
    }

    /// Sección Atajos: atajo global para abrir la isla (activación y combinación configurable)
    /// y flechas entre apartados, ambos opcionales y desactivados por defecto.
    fn draw_hotkeys(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let shortcut = format_shortcut(effective_open_shortcut(&self.config.hotkeys));
        let global_hint = tr(
            "settings.hotkeys.shortcut.toggle_hint",
            "{shortcut} · funciona con DUX en segundo plano.",
        )
        .replace("{shortcut}", &shortcut);
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            CONTENT_Y,
            &settings_text("settings.group.hotkeys"),
        )?;
        let rows: [(&'static str, bool, &str, String); 2] = [
            (
                TOGGLE_GLOBAL_HOTKEY,
                self.config.hotkeys.global_open,
                "settings.hotkeys.global_open",
                global_hint,
            ),
            (
                TOGGLE_ARROW_TABS,
                self.config.hotkeys.arrow_tabs,
                "settings.hotkeys.arrow_tabs",
                tr(
                    "settings.hotkeys.arrow_tabs.hint",
                    settings_hotkeys_fallback("settings.hotkeys.arrow_tabs.hint"),
                ),
            ),
        ];
        let card = Rect::new(x, top, width, ROW_H * rows.len() as f32);
        draw_card(painter, theme, card)?;
        for (index, (id, on, title_key, hint)) in rows.into_iter().enumerate() {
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
                &hint,
                on,
            )?;
        }

        // ATAJO GLOBAL: combinación actual, botón para capturarla y botón para restablecerla.
        let top = self.draw_group_label_text(
            painter,
            theme,
            x,
            width,
            card.y + card.h + GROUP_GAP,
            &settings_text("settings.hotkeys.shortcut.group"),
        )?;
        let card = Rect::new(x, top, width, ROW_H * 2.0);
        draw_card(painter, theme, card)?;

        let change_label = tr("settings.hotkeys.shortcut.change", "Cambiar atajo");
        let change_w = (painter.measure_text(&change_label, 13.0, 600) + 52.0)
            .max(126.0)
            .min((width - 40.0).max(0.0));
        let hint = if self.capture_shortcut {
            tr(
                "settings.hotkeys.shortcut.capturing",
                "Pulsa la combinación… · Esc cancela",
            )
        } else {
            tr("settings.hotkeys.shortcut.hint", "Actual: {shortcut}")
                .replace("{shortcut}", &shortcut)
        };
        let y = card.y;
        let hovered = self.hover_level_of(CHANGE_SHORTCUT, 0);
        if hovered > 0.001 {
            draw_row_hover(painter, theme, x, y, width, hovered)?;
        }
        draw_row(
            painter,
            theme,
            x,
            y,
            width,
            &tr(
                "settings.hotkeys.shortcut.current",
                "Atajo para abrir o cerrar la isla",
            ),
            &hint,
            change_w + 8.0,
        )?;
        let change_rect = action_button_rect(x, y, width, change_w);
        draw_action_button(
            painter,
            theme,
            CHANGE_SHORTCUT,
            change_rect,
            &change_label,
            hovered,
            true,
        )?;

        let y = card.y + ROW_H;
        draw_separator(painter, theme, x, y, width)?;
        let reset_label = tr("settings.hotkeys.shortcut.reset", "Restablecer");
        let reset_w = (painter.measure_text(&reset_label, 13.0, 600) + 52.0)
            .max(116.0)
            .min((width - 40.0).max(0.0));
        let reset_enabled = self.config.hotkeys.global_open_shortcut.is_some();
        let hovered = if reset_enabled {
            self.hover_level_of(RESET_SHORTCUT, 0)
        } else {
            0.0
        };
        if hovered > 0.001 {
            draw_row_hover(painter, theme, x, y, width, hovered)?;
        }
        draw_row_colors(
            painter,
            theme,
            x,
            y,
            width,
            &reset_label,
            &tr(
                "settings.hotkeys.shortcut.reset.hint",
                "Vuelve a Ctrl+Alt+Espacio.",
            ),
            reset_w + 8.0,
            if reset_enabled {
                theme.text
            } else {
                theme.text.with_alpha(110)
            },
            if reset_enabled {
                theme.muted
            } else {
                theme.muted.with_alpha(120)
            },
        )?;
        let reset_rect = action_button_rect(x, y, width, reset_w);
        draw_action_button(
            painter,
            theme,
            RESET_SHORTCUT,
            reset_rect,
            &reset_label,
            hovered,
            reset_enabled,
        )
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
            let hover = self
                .hover_level_of(SCREENTIME_ACTIVITY_ROW, index as u64)
                .max(self.hover_level_of(SCREENTIME_HIDE, index as u64));
            if hover > 0.001 {
                let alpha = (theme.glass.3 as f32 * hover).round().clamp(0.0, 255.0) as u8;
                painter.rounded_rect(row, 9.0, theme.glass.with_alpha(alpha))?;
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
            let hovered = self.hover_level_of(SCREENTIME_HIDE, index as u64);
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
            let hover = self
                .hover_level_of(SCREENTIME_HIDDEN_ROW, index as u64)
                .max(self.hover_level_of(SCREENTIME_SHOW, index as u64));
            if hover > 0.001 {
                let alpha = (theme.glass.3 as f32 * hover).round().clamp(0.0, 255.0) as u8;
                painter.rounded_rect(row, 9.0, theme.glass.with_alpha(alpha))?;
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
            let hovered = self.hover_level_of(SCREENTIME_SHOW, index as u64);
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
        if self.licenses_open {
            return self.draw_about_licenses(painter, theme, x, width);
        }
        // APLICACIÓN: identidad, versión, enlace al repositorio y autoría.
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
        let github_label = i18n::t("about.github");
        let github_w = (painter.measure_text(&github_label, 13.0, 600) + 36.0)
            .max(104.0)
            .min((width - 36.0).max(0.0));
        let github_h = 30.0;
        let github_rect = Rect::new(
            x + width - 18.0 - github_w,
            hero.y + (HERO_H - github_h) / 2.0,
            github_w,
            github_h,
        );
        let text_w = (github_rect.x - 12.0 - text_x).max(0.0);

        painter.text(
            "DUX",
            Rect::new(text_x, hero.y + 12.0, 80.0, 28.0),
            TextStyle::new(22.0, 700, theme.text, Align::Left),
        )?;
        let version = env!("CARGO_PKG_VERSION");
        let version_w = painter.measure_text(version, 11.0, 600) + 18.0;
        let pill = Rect::new(
            text_x + painter.measure_text("DUX", 22.0, 700) + 10.0,
            hero.y + 16.0,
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
                Rect::new(text_x, hero.y + 40.0, text_w, 18.0),
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
            painter.text(
                &i18n::t("about.made_by"),
                Rect::new(text_x, hero.y + 60.0, text_w, 16.0),
                TextStyle::new(11.0, 500, theme.muted_faint, Align::Left),
            )?;
        }
        let github_hover = self.hover_level_of(ABOUT_GITHUB, 0);
        draw_action_button(
            painter,
            theme,
            ABOUT_GITHUB,
            github_rect,
            &github_label,
            github_hover,
            true,
        )?;

        // TERCEROS: acceso opcional a las licencias externas (no se muestran en la portada).
        let card = Rect::new(x, hero.y + hero.h + ABOUT_GROUP_GAP, width, ROW_H);
        draw_card(painter, theme, card)?;
        let third_hover = self.hover_level_of(ABOUT_LICENSES, 0);
        if third_hover > 0.001 {
            draw_row_hover(painter, theme, x, card.y, width, third_hover)?;
        }
        let view_label = i18n::t("about.third_party.view");
        let view_w = (painter.measure_text(&view_label, 13.0, 600) + 36.0)
            .max(76.0)
            .min((width - 40.0).max(0.0));
        draw_row(
            painter,
            theme,
            x,
            card.y,
            width,
            &i18n::t("about.third_party.title"),
            &i18n::t("about.third_party.hint"),
            view_w + 8.0,
        )?;
        let view_rect = action_button_rect(x, card.y, width, view_w);
        draw_action_button(
            painter,
            theme,
            ABOUT_LICENSES,
            view_rect,
            &view_label,
            third_hover,
            true,
        )?;
        // Toda la fila abre la vista de licencias.
        painter.region(
            ABOUT_LICENSES,
            Rect::new(x + 6.0, card.y + 4.0, (width - 12.0).max(0.0), ROW_H - 8.0),
        );

        let copyright = i18n::t("about.copyright");
        painter.text(
            &copyright,
            Rect::new(x + 4.0, card.y + card.h + 20.0, width - 8.0, 18.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Left),
        )
    }

    /// Vista opcional de Acerca de con las licencias de los componentes de terceros.
    fn draw_about_licenses(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let back_label = i18n::t("about.third_party.back");
        let back_w = (painter.measure_text(&back_label, 13.0, 600) + 36.0)
            .max(92.0)
            .min((width - 40.0).max(0.0));
        let back_rect = Rect::new(x, CONTENT_Y, back_w, 30.0);
        let back_hover = self.hover_level_of(ABOUT_BACK, 0);
        draw_action_button(
            painter,
            theme,
            ABOUT_BACK,
            back_rect,
            &back_label,
            back_hover,
            true,
        )?;

        let top = self.draw_group_label(
            painter,
            theme,
            x,
            width,
            back_rect.y + back_rect.h + 10.0,
            "about.third_party.title",
        )?;
        painter.text(
            &i18n::t("about.third_party.note"),
            Rect::new(x + 4.0, top - 2.0, (width - 8.0).max(0.0), 16.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Left),
        )?;

        let list_h = THIRD_PARTY.len() as f32 * ABOUT_ROW_H + ABOUT_LIST_PAD * 2.0;
        let list = Rect::new(x, top + 22.0, width, list_h);
        draw_card(painter, theme, list)?;
        for (index, item) in THIRD_PARTY.iter().enumerate() {
            let row = Rect::new(
                x + 6.0,
                list.y + ABOUT_LIST_PAD + index as f32 * ABOUT_ROW_H,
                (width - 12.0).max(0.0),
                ABOUT_ROW_H,
            );
            let hover = self.hover_level_of(ABOUT_THIRD_PARTY, index as u64);
            if hover > 0.001 {
                let alpha = (theme.glass.3 as f32 * hover).round().clamp(0.0, 255.0) as u8;
                painter.rounded_rect(row, 9.0, theme.glass.with_alpha(alpha))?;
            }
            let name_w = painter.measure_text(item.name, 12.0, 600);
            painter.text(
                item.name,
                Rect::new(row.x + 10.0, row.y, name_w + 2.0, row.h),
                TextStyle::new(12.0, 600, theme.text, Align::Left),
            )?;
            let license_w = painter.measure_text(item.license, 10.5, 600) + 18.0;
            let license_rect = Rect::new(
                row.x + row.w - 8.0 - license_w,
                row.y + (row.h - 20.0) / 2.0,
                license_w,
                20.0,
            );
            let version_x = row.x + 10.0 + name_w + 8.0;
            let version_w = (license_rect.x - 8.0 - version_x).max(0.0);
            if version_w >= painter.measure_text(item.version, 10.5, 400) {
                painter.text(
                    item.version,
                    Rect::new(version_x, row.y, version_w, row.h),
                    TextStyle::new(10.5, 400, theme.muted_faint, Align::Left),
                )?;
            }
            painter.rounded_rect(license_rect, 10.0, theme.track)?;
            painter.text(
                item.license,
                license_rect,
                TextStyle::new(10.5, 600, theme.text, Align::Center),
            )?;
            painter.region_with(ABOUT_THIRD_PARTY, row, index as u64);
        }

        // Pie: enlace a los avisos completos a la izquierda y copyright a la derecha.
        let footer_y = list.y + list.h + 10.0;
        let notices = i18n::t("about.third_party.full");
        let notices_w = painter.measure_text(&notices, 10.5, 500) + 6.0;
        let notices_hover = self.hover_level_of(ABOUT_NOTICES, 0);
        let notices_rect = Rect::new(x + 4.0, footer_y, notices_w, 16.0);
        painter.text(
            &notices,
            notices_rect,
            TextStyle::new(
                10.5,
                500,
                theme.muted.lerp(theme.text, notices_hover),
                Align::Left,
            ),
        )?;
        painter.region(ABOUT_NOTICES, notices_rect);
        let copyright = i18n::t("about.copyright");
        let copyright_w = painter.measure_text(&copyright, 10.5, 400) + 4.0;
        painter.text(
            &copyright,
            Rect::new(x + width - copyright_w, footer_y, copyright_w, 16.0),
            TextStyle::new(10.5, 400, theme.muted_faint, Align::Right),
        )?;
        Ok(())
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
        self.draw_toggle_row_enabled(painter, theme, x, y, width, id, title, hint, on, true)
    }

    /// Fila con interruptor; si `enabled` es falso se dibuja translúcida y no registra región.
    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_row_enabled(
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
        enabled: bool,
    ) -> Result<()> {
        let hovered = if enabled {
            self.hover_level_of(id, 0)
        } else {
            0.0
        };
        if hovered > 0.001 {
            draw_row_hover(painter, theme, x, y, width, hovered)?;
        }
        draw_row_styled(painter, theme, x, y, width, title, hint, SWITCH_W, enabled)?;
        if width < 120.0 {
            return Ok(());
        }
        let switch = switch_rect(x, y, width);
        if enabled {
            widgets::switch_hover_mix(painter, theme, id, switch, on, hovered)?;
            // Toda la fila comparte el id del interruptor para ampliar la zona clicable.
            painter.region(
                id,
                Rect::new(x + 6.0, y + 4.0, (width - 12.0).max(0.0), ROW_H - 8.0),
            );
        } else {
            draw_switch_disabled(painter, theme, switch, on)?;
        }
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
        let hovered = self.hover_level_any(ids);
        if hovered > 0.001 {
            draw_row_hover(painter, theme, x, y, width, hovered)?;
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
    level: f32,
) -> Result<()> {
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if level <= 0.001 {
        return Ok(());
    }
    let rect = Rect::new(x + 6.0, y + 4.0, (width - 12.0).max(0.0), ROW_H - 8.0);
    let alpha = (theme.glass.3 as f32 * level).round().clamp(0.0, 255.0) as u8;
    if alpha == 0 {
        return Ok(());
    }
    painter.rounded_rect(rect, 10.0, theme.glass.with_alpha(alpha))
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
    hover: f32,
) -> Result<()> {
    let hover = if hover.is_finite() {
        hover.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if active {
        painter.rounded_rect(rect, 12.0, theme.glass_strong)?;
        let bar = Rect::new(rect.x + 1.0, rect.y + 13.0, 3.0, (rect.h - 26.0).max(0.0));
        painter.rounded_rect(bar, 1.5, theme.accent)?;
    } else if hover > 0.001 {
        let alpha = (theme.glass.3 as f32 * hover).round().clamp(0.0, 255.0) as u8;
        painter.rounded_rect(rect, 12.0, theme.glass.with_alpha(alpha))?;
    }
    let emphasis = if active { 1.0 } else { hover };
    let icon_color = theme.muted.lerp(theme.text, emphasis);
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
            theme.muted.lerp(theme.text, emphasis),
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
    draw_row_colors(
        painter,
        theme,
        x,
        y,
        width,
        title,
        hint,
        control_w,
        theme.text,
        theme.muted,
    )
}

/// Fila de tarjeta con colores explícitos; `enabled` falso la pinta atenuada.
#[allow(clippy::too_many_arguments)]
fn draw_row_styled(
    painter: &mut Painter<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    title: &str,
    hint: &str,
    control_w: f32,
    enabled: bool,
) -> Result<()> {
    let (title_color, hint_color) = if enabled {
        (theme.text, theme.muted)
    } else {
        (theme.text.with_alpha(110), theme.muted.with_alpha(120))
    };
    draw_row_colors(
        painter,
        theme,
        x,
        y,
        width,
        title,
        hint,
        control_w,
        title_color,
        hint_color,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_row_colors(
    painter: &mut Painter<'_>,
    _theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    title: &str,
    hint: &str,
    control_w: f32,
    title_color: Rgba,
    hint_color: Rgba,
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
        TextStyle::new(13.5, 600, title_color, Align::Left),
    )?;
    if let Some(lines) = &wrapped {
        if multiline {
            for (index, line) in lines.iter().enumerate() {
                painter.text(
                    line,
                    Rect::new(x + 20.0, y + 32.0 + index as f32 * 14.0, text_w, 15.0),
                    TextStyle::new(hint_size, 400, hint_color, Align::Left),
                )?;
            }
        } else {
            painter.text(
                hint,
                Rect::new(x + 20.0, y + 35.0, text_w, 16.0),
                TextStyle::new(hint_size, 400, hint_color, Align::Left),
            )?;
        }
    }
    Ok(())
}

/// Interruptor atenuado de una fila deshabilitada: no registra región de clic.
fn draw_switch_disabled(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    on: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let track = if on {
        theme.accent.with_alpha(64)
    } else {
        theme.track.with_alpha(120)
    };
    painter.rounded_rect(rect, radius, track)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.line.with_alpha(110))?;
    let knob = (rect.h - 6.0).max(2.0).min(rect.w);
    let x = if on {
        rect.x + rect.w - 3.0 - knob
    } else {
        rect.x + 3.0
    };
    let y = rect.y + (rect.h - knob) / 2.0;
    painter.rounded_rect(
        Rect::new(x, y, knob, knob),
        knob / 2.0,
        theme.text.with_alpha(86),
    )
}

/// Rectángulo del botón de acción de una fila, pegado a su derecha.
fn action_button_rect(x: f32, y: f32, width: f32, button_w: f32) -> Rect {
    Rect::new(
        x + width - 20.0 - button_w,
        y + (ROW_H - ACTION_BTN_H) / 2.0,
        button_w,
        ACTION_BTN_H,
    )
}

/// Botón pill secundario de una fila de Ajustes; si `enabled` es falso no registra región.
fn draw_action_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    label: &str,
    hover: f32,
    enabled: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let hover = if hover.is_finite() {
        hover.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fill = if !enabled {
        theme.glass.with_alpha(90)
    } else {
        theme.glass_strong.lerp(theme.glass_hover, hover)
    };
    painter.rounded_rect(rect, radius, fill)?;
    painter.round_rect_stroke(
        rect,
        radius,
        1.0,
        if enabled {
            theme.border
        } else {
            theme.border.with_alpha(90)
        },
    )?;
    painter.text(
        label,
        rect,
        TextStyle::new(
            13.0,
            600,
            if enabled {
                theme.text
            } else {
                theme.text.with_alpha(100)
            },
            Align::Center,
        ),
    )?;
    if enabled {
        painter.region(id, rect);
    }
    Ok(())
}

/// Atajo a partir de una tecla virtual y los modificadores pulsados; `None` si la
/// combinación no sirve (sin modificador, tecla vacía, fuera de rango o solo modificadores).
pub fn shortcut_from_key(vk: u32, mods: KeyMods) -> Option<HotkeyShortcut> {
    let mut modifiers = 0;
    if mods.ctrl {
        modifiers |= HOTKEY_MOD_CONTROL;
    }
    if mods.alt {
        modifiers |= HOTKEY_MOD_ALT;
    }
    if mods.shift {
        modifiers |= HOTKEY_MOD_SHIFT;
    }
    if mods.win {
        modifiers |= HOTKEY_MOD_WIN;
    }
    normalize_shortcut(HotkeyShortcut { modifiers, vk })
}

/// Texto legible de un atajo, con modificadores en orden Ctrl+Alt+Mayús+Win
/// ("Ctrl+Alt+Espacio"). Las teclas desconocidas llevan un nombre genérico.
pub fn format_shortcut(shortcut: HotkeyShortcut) -> String {
    let labels = [
        (HOTKEY_MOD_CONTROL, "hotkeys.mod.ctrl", "Ctrl"),
        (HOTKEY_MOD_ALT, "hotkeys.mod.alt", "Alt"),
        (HOTKEY_MOD_SHIFT, "hotkeys.mod.shift", "Mayús"),
        (HOTKEY_MOD_WIN, "hotkeys.mod.win", "Win"),
    ];
    let mut parts: Vec<String> = labels
        .into_iter()
        .filter(|(bit, ..)| shortcut.modifiers & bit != 0)
        .map(|(_, key, fallback)| tr(key, fallback))
        .collect();
    parts.push(shortcut_key_label(shortcut.vk));
    parts.join("+")
}

/// Nombre legible de una tecla virtual Win32.
fn shortcut_key_label(vk: u32) -> String {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        0x20 => tr("hotkeys.key.space", "Espacio"),
        0x09 => tr("hotkeys.key.tab", "Tab"),
        0x0D => tr("hotkeys.key.enter", "Intro"),
        0x1B => tr("hotkeys.key.esc", "Esc"),
        0x08 => tr("hotkeys.key.backspace", "Retroceso"),
        0x2E => tr("hotkeys.key.delete", "Supr"),
        0x2D => tr("hotkeys.key.insert", "Insert"),
        0x21 => tr("hotkeys.key.pageup", "RePág"),
        0x22 => tr("hotkeys.key.pagedown", "AvPág"),
        0x24 => tr("hotkeys.key.home", "Inicio"),
        0x23 => tr("hotkeys.key.end", "Fin"),
        0x25 => tr("hotkeys.key.left", "←"),
        0x26 => tr("hotkeys.key.up", "↑"),
        0x27 => tr("hotkeys.key.right", "→"),
        0x28 => tr("hotkeys.key.down", "↓"),
        _ => tr("hotkeys.key.generic", "Tecla {vk}").replace("{vk}", &vk.to_string()),
    }
}

/// Tecla virtual Win32 de edición del campo de texto (retroceso, flechas, Inicio/Fin, Supr).
fn edit_key_for(vk: u32) -> Option<EditKey> {
    match vk {
        0x08 => Some(EditKey::Backspace),
        0x2E => Some(EditKey::Delete),
        0x25 => Some(EditKey::Left),
        0x27 => Some(EditKey::Right),
        0x24 => Some(EditKey::Home),
        0x23 => Some(EditKey::End),
        _ => None,
    }
}

/// Respaldo en español de las filas nuevas de Ajustes → Inicio.
fn settings_home_fallback(key: &str) -> &'static str {
    match key {
        "settings.home" => "Inicio",
        "settings.home.hint" => {
            "Elige los bloques que se ven en Inicio y tu nombre para el saludo."
        }
        "nav.home" => "Inicio",
        "nav.home.hint" => "Bloques y nombre de Inicio",
        "settings.group.home.name" => "Saludo",
        "settings.group.home.blocks" => "Bloques de Inicio",
        "settings.home.name" => "Tu nombre (opcional)",
        "settings.home.name.hint" => "Aparece en el saludo de Inicio.",
        "settings.home.name.placeholder" => "Escribe tu nombre",
        "settings.home.summary" => "Resumen del sistema",
        "settings.home.summary.hint" => "CPU, memoria, disco, red y GPU.",
        "settings.home.weather" => "Clima",
        "settings.home.weather.hint" => "Tiempo actual de tu ciudad.",
        "settings.home.weather.locked" => "Actívalo en Varios.",
        "settings.home.events" => "Próximos eventos",
        "settings.home.events.hint" => "Tus siguientes eventos del calendario.",
        "settings.home.events.locked" => "Activa Calendario en Apartados.",
        "settings.home.tasks" => "Tareas",
        "settings.home.tasks.hint" => "La tarea en curso o el estado «Todo al día».",
        "settings.home.tasks.locked" => "Activa Tareas en Apartados.",
        _ => "",
    }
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
        "settings.hotkeys.shortcut.toggle_hint" => {
            "{shortcut} · funciona con DUX en segundo plano."
        }
        "settings.hotkeys.arrow_tabs" => "Cambiar de apartado con ← →",
        "settings.hotkeys.arrow_tabs.hint" => "Con la isla abierta y sin escribir en un campo.",
        "settings.hotkeys.shortcut.group" => "Atajo global",
        "settings.hotkeys.shortcut.current" => "Atajo para abrir o cerrar la isla",
        "settings.hotkeys.shortcut.hint" => "Actual: {shortcut}",
        "settings.hotkeys.shortcut.capturing" => "Pulsa la combinación… · Esc cancela",
        "settings.hotkeys.shortcut.change" => "Cambiar atajo",
        "settings.hotkeys.shortcut.reset" => "Restablecer",
        "settings.hotkeys.shortcut.reset.hint" => "Vuelve a Ctrl+Alt+Espacio.",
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
    let fallback = settings_home_fallback(key);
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

/// Margen en DIPs por debajo del cual el scroll suave se considera llegado.
const SCROLL_EPS: f32 = 0.25;

/// Acerca `current` a `target` con suavizado exponencial; devuelve `true` si aún
/// queda recorrido para el siguiente tick.
fn smooth_scroll_step(current: &mut f32, target: f32, dt_ms: f32) -> bool {
    if !target.is_finite() {
        return false;
    }
    if !current.is_finite() {
        *current = target;
        return false;
    }
    if (target - *current).abs() <= SCROLL_EPS {
        *current = target;
        return false;
    }
    if dt_ms.is_finite() && dt_ms > 0.0 {
        let next = motion::approach(*current, target, dt_ms, motion::SCROLL_TAU_MS);
        if (target - next).abs() <= SCROLL_EPS {
            *current = target;
            return false;
        }
        *current = next;
    }
    true
}

/// Claves i18n del título y la descripción de cada sección de Ajustes.
fn section_texts(section: Section) -> (&'static str, &'static str) {
    match section {
        Section::General => ("settings.general", "settings.general.hint"),
        Section::Island => ("settings.island", "settings.island.hint"),
        Section::Home => ("settings.home", "settings.home.hint"),
        Section::Hotkeys => ("settings.hotkeys", "settings.hotkeys.hint"),
        Section::Tabs => ("settings.tabs", "settings.tabs.hint"),
        Section::Extras => ("settings.extras", "settings.extras.hint"),
        Section::ScreenTime => ("settings.screentime", "settings.screentime.desc"),
        Section::About => ("settings.about", "settings.about.hint"),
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
    hover: f32,
    extra: u64,
    clip: Rect,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let hover = if hover.is_finite() {
        hover.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fill = theme.glass_strong.lerp(theme.glass_hover, hover);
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

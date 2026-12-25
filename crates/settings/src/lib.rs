//! Ventana de ajustes de DUX: secciones General, Isla, Tiempo de pantalla y Acerca de.

use dux_core::clock::ClockFormat;
use dux_core::config::AppConfig;
use dux_core::i18n;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

/// Tamaño cliente inicial de la ventana de ajustes en DIPs.
pub const SIZE: (f32, f32) = (820.0, 560.0);

/// Sección visible de los ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
    Island,
    ScreenTime,
    About,
}

/// Ids de región de navegación y opciones.
pub const NAV_GENERAL: &str = "nav.general";
pub const NAV_ISLAND: &str = "nav.island";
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
pub const TOGGLE_SCREENTIME: &str = "toggle.screentime";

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

/// Estado de la vista de ajustes: copia de la configuración, sección activa y hover.
#[derive(Clone, Debug)]
pub struct SettingsView {
    config: AppConfig,
    section: Section,
    hover: Option<&'static str>,
}

impl SettingsView {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            config: config.clone(),
            section: Section::General,
            hover: None,
        }
    }

    /// Sincroniza la vista con la configuración vigente (por ejemplo tras recargar el archivo).
    pub fn set_config(&mut self, config: &AppConfig) {
        self.config = config.clone();
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// Id de región bajo el ratón, si lo hay, para el resaltado de hover.
    pub fn hover(&self) -> Option<&'static str> {
        self.hover
    }

    /// Fija la región bajo el ratón; `None` limpia el hover.
    pub fn set_hover(&mut self, hit: Option<&'static str>) {
        self.hover = hit;
    }

    /// Aplica un clic por id de región. Devuelve la configuración nueva si cambió alguna
    /// opción; la navegación devuelve `None` y un id desconocido no hace nada.
    pub fn click(&mut self, hit: &str) -> Option<AppConfig> {
        match hit {
            NAV_GENERAL => {
                self.section = Section::General;
                None
            }
            NAV_ISLAND => {
                self.section = Section::Island;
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
            TOGGLE_SCREENTIME => {
                self.config.screentime.enabled = !self.config.screentime.enabled;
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
            Section::ScreenTime => ("settings.screentime", "settings.screentime.desc"),
            Section::About => ("settings.about", "settings.about.hint"),
        };
        painter.text(
            &i18n::t(title_key),
            Rect::new(content_x, HEADER_Y, content_w, 32.0),
            TextStyle::new(24.0, 700, theme.text, Align::Left),
        )?;
        painter.text(
            &i18n::t(desc_key),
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
                &i18n::t(label_key),
                &i18n::t(hint_key),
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
            &i18n::t("settings.screentime.enable.hint"),
            self.config.screentime.enabled,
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
        painter.text(
            &i18n::t(key).to_uppercase(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn bool_field(config: &AppConfig, hit: &str) -> bool {
        match hit {
            TOGGLE_START_WITH_WINDOWS => config.general.start_with_windows,
            TOGGLE_TRAY_ICON => config.general.show_tray_icon,
            TOGGLE_SHOW_CLOCK => config.island.show_clock,
            TOGGLE_SHOW_DATE => config.island.show_date,
            TOGGLE_HIDE_FULLSCREEN => config.island.hide_in_fullscreen,
            TOGGLE_EXPAND_FROM_NOTCH => config.island.expand_from_notch,
            TOGGLE_SCREENTIME => config.screentime.enabled,
            otro => panic!("toggle inesperado: {otro}"),
        }
    }

    #[test]
    fn navegacion_cambia_seccion_y_no_devuelve_config() {
        let mut view = SettingsView::new(&AppConfig::default());
        assert_eq!(view.section(), Section::General);
        assert_eq!(view.click(NAV_ISLAND), None);
        assert_eq!(view.section(), Section::Island);
        assert_eq!(view.click(NAV_ISLAND), None);
        assert_eq!(view.section(), Section::Island);
        assert_eq!(view.click(NAV_SCREENTIME), None);
        assert_eq!(view.section(), Section::ScreenTime);
        assert_eq!(view.click(NAV_ABOUT), None);
        assert_eq!(view.section(), Section::About);
        assert_eq!(view.click(NAV_GENERAL), None);
        assert_eq!(view.section(), Section::General);
    }

    #[test]
    fn click_desconocido_no_hace_nada() {
        let mut view = SettingsView::new(&AppConfig::default());
        let before = view.clone();
        assert_eq!(view.click("no.existe"), None);
        assert_eq!(view.click(""), None);
        assert_eq!(view.section(), before.section());
        assert_eq!(view.config, before.config);
    }

    #[test]
    fn idioma_devuelve_config_solo_si_cambia() {
        let mut view = SettingsView::new(&AppConfig::default());
        assert_eq!(view.config.general.language, "es");
        assert_eq!(view.click(LANG_ES), None);
        let next = view.click(LANG_EN).expect("debe cambiar a inglés");
        assert_eq!(next.general.language, "en");
        assert_eq!(view.click(LANG_EN), None);
        let back = view.click(LANG_ES).expect("debe volver a español");
        assert_eq!(back.general.language, "es");
        assert_eq!(back, AppConfig::default());
    }

    #[test]
    fn formato_hora_devuelve_config_solo_si_cambia() {
        let mut view = SettingsView::new(&AppConfig::default());
        assert_eq!(view.click(CLOCK_24H), None);
        let next = view.click(CLOCK_12H).expect("debe cambiar a 12h");
        assert_eq!(next.general.clock_format, ClockFormat::H12);
        assert_eq!(view.click(CLOCK_12H), None);
        let back = view.click(CLOCK_24H).expect("debe volver a 24h");
        assert_eq!(back.general.clock_format, ClockFormat::H24);
    }

    #[test]
    fn cada_toggle_alterna_su_opcion() {
        let hits = [
            TOGGLE_START_WITH_WINDOWS,
            TOGGLE_TRAY_ICON,
            TOGGLE_SHOW_CLOCK,
            TOGGLE_SHOW_DATE,
            TOGGLE_HIDE_FULLSCREEN,
            TOGGLE_EXPAND_FROM_NOTCH,
            TOGGLE_SCREENTIME,
        ];
        for hit in hits {
            let default = AppConfig::default();
            let mut view = SettingsView::new(&default);
            let before = bool_field(&default, hit);
            let changed = view.click(hit).expect("el toggle debe devolver config");
            assert_eq!(bool_field(&changed, hit), !before, "toggle {hit}");
            // Solo cambia el campo pulsado.
            for other in hits {
                if other != hit {
                    assert_eq!(
                        bool_field(&changed, other),
                        bool_field(&default, other),
                        "el toggle {hit} no debe afectar a {other}"
                    );
                }
            }
            let restored = view
                .click(hit)
                .expect("el segundo clic debe devolver config");
            assert_eq!(bool_field(&restored, hit), before);
            assert_eq!(restored, default, "toggle {hit}");
        }
    }

    #[test]
    fn screentime_se_desactiva_y_vuelve_a_activar() {
        let mut view = SettingsView::new(&AppConfig::default());
        assert!(view.config.screentime.enabled);
        let off = view.click(TOGGLE_SCREENTIME).expect("debe desactivarse");
        assert!(!off.screentime.enabled);
        assert_eq!(view.click(TOGGLE_SCREENTIME).unwrap(), AppConfig::default());
        assert!(view.config.screentime.enabled);
    }

    #[test]
    fn set_config_y_seccion_se_conservan() {
        let mut view = SettingsView::new(&AppConfig::default());
        view.click(NAV_ISLAND);
        let mut config = AppConfig::default();
        config.general.language = "en".into();
        config.island.show_clock = false;
        view.set_config(&config);
        assert_eq!(view.section(), Section::Island);
        assert_eq!(view.config, config);
        // Al pulsar el valor ya activo no hay cambio.
        assert_eq!(view.click(LANG_EN), None);
        let mut expected = config.clone();
        expected.island.show_clock = true;
        assert_eq!(view.click(TOGGLE_SHOW_CLOCK).unwrap(), expected);
    }

    #[test]
    fn hover_guarda_y_limpia_la_region() {
        let mut view = SettingsView::new(&AppConfig::default());
        assert_eq!(view.hover(), None);
        view.set_hover(Some(NAV_ABOUT));
        assert_eq!(view.hover(), Some(NAV_ABOUT));
        assert!(view.hovered(&[NAV_ABOUT]));
        assert!(!view.hovered(&[NAV_GENERAL]));
        view.set_hover(None);
        assert_eq!(view.hover(), None);
        assert!(!view.hovered(&[NAV_ABOUT]));
    }

    #[test]
    fn avisos_largos_se_parten_en_dos_lineas() {
        let measure = |text: &str| text.chars().count() as f32 * 5.0;
        assert_eq!(wrap_lines(&measure, "uno dos", 50.0, 2), vec!["uno dos"]);
        assert_eq!(
            wrap_lines(&measure, "uno dos tres", 50.0, 2),
            vec!["uno dos", "tres"]
        );
        let wrapped = wrap_lines(&measure, "uno dos tres cuatro cinco", 50.0, 2);
        assert_eq!(wrapped.len(), 2);
        assert!(wrapped[1].ends_with('…'));
        assert!(wrap_lines(&measure, "", 50.0, 2).is_empty());
    }

    #[test]
    fn tamano_inicial_es_el_esperado() {
        assert_eq!(SIZE, (820.0, 560.0));
    }
}

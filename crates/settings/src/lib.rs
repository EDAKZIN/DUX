//! Ventana de ajustes de DUX: secciones General e Isla, con vista y lógica de clics.

use dux_core::clock::ClockFormat;
use dux_core::config::AppConfig;
use dux_core::i18n;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};

/// Tamaño cliente inicial de la ventana de ajustes en DIPs.
pub const SIZE: (f32, f32) = (760.0, 520.0);

/// Sección visible de los ajustes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
    Island,
}

/// Ids de región de navegación y opciones.
pub const NAV_GENERAL: &str = "nav.general";
pub const NAV_ISLAND: &str = "nav.island";
pub const LANG_ES: &str = "lang.es";
pub const LANG_EN: &str = "lang.en";
pub const CLOCK_24H: &str = "clock.24h";
pub const CLOCK_12H: &str = "clock.12h";
pub const TOGGLE_START_WITH_WINDOWS: &str = "toggle.start_with_windows";
pub const TOGGLE_TRAY_ICON: &str = "toggle.tray_icon";
pub const TOGGLE_SHOW_CLOCK: &str = "toggle.show_clock";
pub const TOGGLE_SHOW_DATE: &str = "toggle.show_date";
pub const TOGGLE_HIDE_FULLSCREEN: &str = "toggle.hide_fullscreen";
pub const TOGGLE_SHRINK: &str = "toggle.shrink";

const SIDEBAR_W: f32 = 212.0;
const CARD_Y: f32 = 104.0;
const ROW_H: f32 = 64.0;
const SWITCH_W: f32 = 44.0;
const SEGMENTED_W: f32 = 150.0;

/// Estado de la vista de ajustes: copia de la configuración y sección activa.
#[derive(Clone, Debug)]
pub struct SettingsView {
    config: AppConfig,
    section: Section,
}

impl SettingsView {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            config: config.clone(),
            section: Section::General,
        }
    }

    /// Sincroniza la vista con la configuración vigente (por ejemplo tras recargar el archivo).
    pub fn set_config(&mut self, config: &AppConfig) {
        self.config = config.clone();
    }

    pub fn section(&self) -> Section {
        self.section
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
            TOGGLE_SHRINK => {
                self.config.island.shrink_on_maximized = !self.config.island.shrink_on_maximized;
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

    /// Dibuja la vista completa en `size` DIPs (el tamaño del área cliente).
    pub fn draw(&self, painter: &mut Painter<'_>, theme: &Theme, size: (f32, f32)) -> Result<()> {
        let (width, height) = size;
        painter.clear(theme.window);

        let sidebar_w = SIDEBAR_W.min(width.max(0.0));
        painter.linear_gradient(
            Rect::new(0.0, 0.0, sidebar_w, height),
            0.0,
            &[
                (0.0, theme.card),
                (1.0, theme.card.with_alpha(theme.card.3.saturating_sub(18))),
            ],
        )?;
        painter.rounded_rect(
            Rect::new(sidebar_w - 1.0, 0.0, 1.0, height),
            0.0,
            theme.line,
        )?;

        // Cabecera de la barra lateral: emblema, nombre y subtítulo.
        let logo = Rect::new(18.0, 18.0, 30.0, 30.0);
        painter.rounded_rect(logo, 9.0, theme.accent)?;
        painter.text(
            "D",
            logo,
            TextStyle::new(16.0, 700, theme.on_accent, Align::Center),
        )?;
        painter.text(
            "DUX",
            Rect::new(58.0, 16.0, sidebar_w - 70.0, 22.0),
            TextStyle::new(16.0, 700, theme.text, Align::Left),
        )?;
        painter.text(
            &i18n::t("settings.title"),
            Rect::new(58.0, 37.0, sidebar_w - 70.0, 16.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;

        // Navegación entre secciones.
        let general = i18n::t("settings.general");
        let island = i18n::t("settings.island");
        draw_nav(
            painter,
            theme,
            NAV_GENERAL,
            Rect::new(12.0, 84.0, sidebar_w - 24.0, 38.0),
            "\u{E713}",
            &general,
            self.section == Section::General,
        )?;
        draw_nav(
            painter,
            theme,
            NAV_ISLAND,
            Rect::new(12.0, 128.0, sidebar_w - 24.0, 38.0),
            "\u{E7F4}",
            &island,
            self.section == Section::Island,
        )?;
        let version = format!("DUX {}", env!("CARGO_PKG_VERSION"));
        painter.text(
            &version,
            Rect::new(20.0, height - 34.0, sidebar_w - 40.0, 18.0),
            TextStyle::new(11.0, 500, theme.muted, Align::Left),
        )?;

        // Contenido de la sección activa.
        let content_x = sidebar_w + 32.0;
        let content_w = (width - content_x - 32.0).max(0.0);
        if content_w < 100.0 {
            return Ok(());
        }
        let (title_key, hint_key) = match self.section {
            Section::General => ("settings.general", "settings.general.hint"),
            Section::Island => ("settings.island", "settings.island.hint"),
        };
        painter.text(
            &i18n::t(title_key),
            Rect::new(content_x, 26.0, content_w, 36.0),
            TextStyle::new(26.0, 700, theme.text, Align::Left),
        )?;
        painter.text(
            &i18n::t(hint_key),
            Rect::new(content_x, 66.0, content_w, 20.0),
            TextStyle::new(12.5, 400, theme.muted, Align::Left),
        )?;

        match self.section {
            Section::General => self.draw_general(painter, theme, content_x, content_w)?,
            Section::Island => self.draw_island(painter, theme, content_x, content_w)?,
        }

        // Pie: recordatorio de dónde se guardan los cambios.
        let dot = Rect::new(content_x, height - 32.0, 6.0, 6.0);
        painter.rounded_rect(dot, 3.0, theme.accent)?;
        painter.text(
            &i18n::t("settings.saved_hint"),
            Rect::new(content_x + 12.0, height - 40.0, content_w - 12.0, 22.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
        Ok(())
    }

    fn draw_general(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        x: f32,
        width: f32,
    ) -> Result<()> {
        let rows = 4usize;
        painter.rounded_rect(
            Rect::new(x, CARD_Y, width, ROW_H * rows as f32),
            16.0,
            theme.card,
        )?;
        let mut y = CARD_Y;

        draw_row(
            painter,
            theme,
            x,
            y,
            width,
            &i18n::t("settings.language"),
            "",
            SEGMENTED_W,
        )?;
        let languages = [
            i18n::t("settings.language.es"),
            i18n::t("settings.language.en"),
        ];
        let selected = usize::from(self.config.general.language == "en");
        if width >= 240.0 {
            let labels = [languages[0].as_str(), languages[1].as_str()];
            widgets::segmented(
                painter,
                theme,
                LANG_ES,
                &[LANG_ES, LANG_EN],
                segmented_rect(x, y, width),
                &labels,
                selected,
            )?;
        }
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;

        draw_row(
            painter,
            theme,
            x,
            y,
            width,
            &i18n::t("settings.clock_format"),
            "",
            SEGMENTED_W,
        )?;
        let clocks = [i18n::t("settings.clock_24h"), i18n::t("settings.clock_12h")];
        let selected = match self.config.general.clock_format {
            ClockFormat::H24 => 0,
            ClockFormat::H12 => 1,
        };
        if width >= 240.0 {
            let labels = [clocks[0].as_str(), clocks[1].as_str()];
            widgets::segmented(
                painter,
                theme,
                CLOCK_24H,
                &[CLOCK_24H, CLOCK_12H],
                segmented_rect(x, y, width),
                &labels,
                selected,
            )?;
        }
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;

        draw_toggle_row(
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

        draw_toggle_row(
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
        let rows = 4usize;
        painter.rounded_rect(
            Rect::new(x, CARD_Y, width, ROW_H * rows as f32),
            16.0,
            theme.card,
        )?;
        let mut y = CARD_Y;
        draw_toggle_row(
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
        draw_toggle_row(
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
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;
        draw_toggle_row(
            painter,
            theme,
            x,
            y,
            width,
            TOGGLE_HIDE_FULLSCREEN,
            &i18n::t("settings.hide_fullscreen"),
            &i18n::t("settings.hide_fullscreen.hint"),
            self.config.island.hide_in_fullscreen,
        )?;
        y += ROW_H;
        draw_separator(painter, theme, x, y, width)?;
        draw_toggle_row(
            painter,
            theme,
            x,
            y,
            width,
            TOGGLE_SHRINK,
            &i18n::t("settings.shrink"),
            &i18n::t("settings.shrink.hint"),
            self.config.island.shrink_on_maximized,
        )
    }
}

fn draw_nav(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
    label: &str,
    active: bool,
) -> Result<()> {
    if active {
        painter.rounded_rect(rect, 10.0, theme.glass_strong)?;
    }
    let icon_color = if active { theme.accent } else { theme.muted };
    painter.icon(
        glyph,
        Rect::new(rect.x + 14.0, rect.y, 16.0, rect.h),
        14.0,
        icon_color,
        Align::Left,
    )?;
    let label_w = painter.measure_text(label, 13.0, 600);
    painter.text(
        label,
        Rect::new(
            rect.x + 40.0,
            rect.y,
            (label_w + 2.0).min(rect.w - 48.0),
            rect.h,
        ),
        TextStyle::new(
            13.0,
            600,
            if active { theme.text } else { theme.muted },
            Align::Left,
        ),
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
    let text_w = (width - 20.0 - control_w - 20.0 - 20.0).max(0.0);
    if text_w <= 20.0 {
        return Ok(());
    }
    let has_hint = !hint.is_empty();
    let title_y = if has_hint {
        y + 15.0
    } else {
        y + (ROW_H - 22.0) / 2.0
    };
    painter.text(
        title,
        Rect::new(x + 20.0, title_y, text_w, 22.0),
        TextStyle::new(14.0, 600, theme.text, Align::Left),
    )?;
    if has_hint {
        painter.text(
            hint,
            Rect::new(x + 20.0, y + 37.0, text_w, 18.0),
            TextStyle::new(12.0, 400, theme.muted, Align::Left),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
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
    draw_row(painter, theme, x, y, width, title, hint, SWITCH_W)?;
    if width < 120.0 {
        return Ok(());
    }
    widgets::switch(painter, theme, id, switch_rect(x, y, width), on)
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
            TOGGLE_SHRINK => config.island.shrink_on_maximized,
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
            TOGGLE_SHRINK,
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
    fn tamano_inicial_es_el_esperado() {
        assert_eq!(SIZE, (760.0, 520.0));
    }
}

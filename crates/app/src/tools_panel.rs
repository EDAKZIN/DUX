//! Ventana de Herramientas: catalogo con busqueda, favoritos y formulario declarativo.
//!
//! Regiones registradas por el propio panel: `tools.search`, `tools.chip`, `tools.fav`,
//! `tools.execute`, `tools.clear`, `tools.copy`, `tools.save`, `tools.back`, `tools.file`
//! y `tools.folder`.

use dux_contracts::tool::{Category, FieldKind, ToolDescriptor, ToolField, ToolInput, ToolOutput};
use dux_core::{i18n, logging, storage};
use dux_platform::dialog;
use dux_tools::ToolRegistry;
use dux_ui::form::{FormAction, FormState, PickKind};
use dux_ui::input::{Key, TextField};
use dux_ui::list::{ListState, draw_list};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Theme};
use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;

pub const SEARCH_ID: &str = "tools.search";
pub const CHIP_ID: &str = "tools.chip";
pub const ITEM_ID: &str = "tools.item";
pub const FAV_ID: &str = "tools.fav";
pub const EXECUTE_ID: &str = "tools.execute";
pub const CLEAR_ID: &str = "tools.clear";
pub const COPY_ID: &str = "tools.copy";
pub const SAVE_ID: &str = "tools.save";
pub const BACK_ID: &str = "tools.back";
pub const FILE_ID: &str = "tools.file";
pub const FOLDER_ID: &str = "tools.folder";

const PAD: f32 = 24.0;
const LEFT_W: f32 = 248.0;
const COL_GAP: f32 = 18.0;
const CONTENT_TOP: f32 = 80.0;
const SEARCH_H: f32 = 34.0;
const CHIP_H: f32 = 24.0;
const CHIP_GAP: f32 = 6.0;
const ROW_H: f32 = 56.0;
const RIGHT_TOP: f32 = 80.0;
const CARD_TOP: f32 = 140.0;
const BUTTON_H: f32 = 32.0;
const BOTTOM_PAD: f32 = 20.0;
const LINE_H: f32 = 18.0;
const RECENT_LIMIT: usize = 12;
const MAX_LINKS: usize = 4;
const TXT_FILTER: &[&str] = &["txt"];
const ICON_TOOLS: &str = "\u{E90F}";
const ICON_STAR: &str = "\u{E734}";
const ICON_STAR_FILLED: &str = "\u{E735}";
const ICON_FILE: &str = "\u{E8A5}";
const ICON_FOLDER: &str = "\u{E8B7}";

/// Accion que la app debe ejecutar tras un clic del panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolsAction {
    Copy(String),
    Open(String),
}

/// Peticion de ejecucion que el panel entrega a la app.
#[derive(Clone, Debug)]
pub struct ToolRunRequest {
    pub id: &'static str,
    pub title: String,
    pub input: ToolInput,
}

enum RunStatus {
    Idle,
    Running {
        tool_id: &'static str,
        fraction: Option<f32>,
        message: Option<String>,
    },
    Done {
        tool_id: &'static str,
        result: std::result::Result<ToolOutput, String>,
    },
}

enum RightView {
    Form,
    Running {
        fraction: Option<f32>,
        message: Option<String>,
    },
    Done(std::result::Result<ToolOutput, String>),
}

/// Estado de la ventana de Herramientas.
pub struct ToolsPanel {
    descriptors: Vec<ToolDescriptor>,
    categories_present: Vec<Category>,
    owner: Option<HWND>,
    favorites: Vec<String>,
    favorites_dirty: bool,
    recent: Vec<String>,
    recent_path: PathBuf,
    selected_id: Option<&'static str>,
    filtered: Vec<&'static str>,
    search: TextField,
    search_focused: bool,
    category_filter: Option<Category>,
    list: ListState,
    form: Option<FormState>,
    status: RunStatus,
    phase: f32,
    run_request: Option<ToolRunRequest>,
    regions: Vec<Region>,
    link_targets: Vec<String>,
    result_scroll: f32,
    result_max_scroll: f32,
    list_rect: Rect,
    form_area: Rect,
    pointer: (f32, f32),
    row_h: f32,
}

impl ToolsPanel {
    /// Crea el panel; `favorites` viene de la configuracion y los recientes del archivo JSON.
    pub fn new(
        registry: &ToolRegistry,
        favorites: Vec<String>,
        recent_path: PathBuf,
        owner: Option<HWND>,
    ) -> Self {
        let descriptors = registry.descriptors();
        let categories_present: Vec<Category> = Category::ALL
            .iter()
            .copied()
            .filter(|category| {
                descriptors
                    .iter()
                    .any(|descriptor| descriptor.categories.contains(category))
            })
            .collect();
        let recent = load_recent(&recent_path);
        let mut panel = Self {
            descriptors,
            categories_present,
            owner,
            favorites,
            favorites_dirty: false,
            recent,
            recent_path,
            selected_id: None,
            filtered: Vec::new(),
            search: TextField::new(true),
            search_focused: false,
            category_filter: None,
            list: ListState::new(),
            form: None,
            status: RunStatus::Idle,
            phase: 0.0,
            run_request: None,
            regions: Vec::new(),
            link_targets: Vec::new(),
            result_scroll: 0.0,
            result_max_scroll: 0.0,
            list_rect: Rect::default(),
            form_area: Rect::default(),
            pointer: (0.0, 0.0),
            row_h: ROW_H,
        };
        panel.refresh_filtered();
        panel
    }

    /// Selecciona una herramienta por id (por ejemplo desde Buscar); limpia filtros si hace falta.
    pub fn select_tool(&mut self, id: &str) -> bool {
        let Some(descriptor) = self
            .descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .copied()
        else {
            return false;
        };
        if !self.filtered.contains(&descriptor.id) {
            self.search.edit.set_text("");
            self.category_filter = None;
        }
        self.selected_id = Some(descriptor.id);
        self.form = Some(FormState::new(&descriptor));
        self.result_scroll = 0.0;
        self.refresh_filtered();
        true
    }

    /// Devuelve la peticion de ejecucion pendiente y la consume.
    pub fn take_run_request(&mut self) -> Option<ToolRunRequest> {
        self.run_request.take()
    }

    /// Favoritos modificados desde el ultimo aviso (para guardarlos en config.toml).
    pub fn take_favorites_change(&mut self) -> Option<Vec<String>> {
        if self.favorites_dirty {
            self.favorites_dirty = false;
            Some(self.favorites.clone())
        } else {
            None
        }
    }

    pub fn set_progress(&mut self, fraction: Option<f32>, message: Option<String>) {
        if let RunStatus::Running {
            fraction: current,
            message: current_message,
            ..
        } = &mut self.status
        {
            *current = fraction.map(|value| value.clamp(0.0, 1.0));
            if message.is_some() {
                *current_message = message;
            }
        }
    }

    pub fn set_result(&mut self, result: std::result::Result<ToolOutput, String>) {
        let tool_id = match &self.status {
            RunStatus::Running { tool_id, .. } => *tool_id,
            RunStatus::Done { tool_id, .. } => *tool_id,
            RunStatus::Idle => match self.selected_id {
                Some(id) => id,
                None => return,
            },
        };
        self.status = RunStatus::Done { tool_id, result };
        self.result_scroll = 0.0;
        self.result_max_scroll = 0.0;
    }

    /// Verdadero si hay un campo del formulario o la busqueda con foco de texto.
    pub fn is_typing(&self) -> bool {
        self.search_focused
            || self
                .form
                .as_ref()
                .is_some_and(|form| form.focused().is_some())
    }

    pub fn wants_ticks(&self) -> bool {
        matches!(self.status, RunStatus::Running { .. })
    }

    pub fn tick(&mut self) {
        if matches!(self.status, RunStatus::Running { .. }) {
            self.phase = (self.phase + 0.12) % 1.0;
        }
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
    }

    fn descriptor(&self, id: &str) -> Option<ToolDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .copied()
    }

    fn selected_descriptor(&self) -> Option<ToolDescriptor> {
        self.selected_id.and_then(|id| self.descriptor(id))
    }

    fn is_result_view(&self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        matches!(&self.status, RunStatus::Done { tool_id, .. } if *tool_id == id)
    }

    fn result_text(&self) -> Option<String> {
        match &self.status {
            RunStatus::Done {
                result: Ok(output), ..
            } => output.text.clone().filter(|text| !text.is_empty()),
            _ => None,
        }
    }

    fn refresh_filtered(&mut self) {
        let query = self.search.edit.text().trim().to_lowercase();
        let category = self.category_filter;
        let mut order: Vec<&'static str> = Vec::new();
        for favorite in &self.favorites {
            if let Some(descriptor) = self
                .descriptors
                .iter()
                .find(|descriptor| descriptor.id == favorite.as_str())
                && !order.contains(&descriptor.id)
            {
                order.push(descriptor.id);
            }
        }
        for recent in &self.recent {
            if let Some(descriptor) = self
                .descriptors
                .iter()
                .find(|descriptor| descriptor.id == recent.as_str())
                && !order.contains(&descriptor.id)
            {
                order.push(descriptor.id);
            }
        }
        for descriptor in &self.descriptors {
            if !order.contains(&descriptor.id) {
                order.push(descriptor.id);
            }
        }
        let matches = |descriptor: &ToolDescriptor| -> bool {
            if let Some(wanted) = category
                && !descriptor.categories.contains(&wanted)
            {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            i18n::t(descriptor.name_key).to_lowercase().contains(&query)
                || i18n::t(descriptor.description_key)
                    .to_lowercase()
                    .contains(&query)
                || descriptor.id.to_lowercase().contains(&query)
        };
        let filtered: Vec<&'static str> = order
            .into_iter()
            .filter(|id| {
                self.descriptors
                    .iter()
                    .find(|descriptor| descriptor.id == *id)
                    .is_some_and(matches)
            })
            .collect();
        self.filtered = filtered;
        let selected_ok = self
            .selected_id
            .is_some_and(|id| self.filtered.contains(&id));
        if !selected_ok {
            self.selected_id = self.filtered.first().copied();
            self.form = self
                .selected_id
                .and_then(|id| self.descriptor(id))
                .map(|descriptor| FormState::new(&descriptor));
            self.result_scroll = 0.0;
        }
        if let Some(id) = self.selected_id
            && let Some(index) = self.filtered.iter().position(|item| *item == id)
        {
            self.list.selected = Some(index);
            if self.list_rect.h > 0.0 {
                self.list
                    .scroll_to(index, self.row_h, self.filtered.len(), self.list_rect.h);
            }
        } else {
            self.list.selected = None;
        }
    }

    fn toggle_favorite(&mut self, id: &'static str) {
        if let Some(position) = self.favorites.iter().position(|item| item == id) {
            self.favorites.remove(position);
        } else {
            self.favorites.insert(0, id.to_string());
        }
        self.favorites_dirty = true;
        self.refresh_filtered();
    }

    fn record_recent(&mut self, id: &'static str) {
        self.recent.retain(|item| item != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(RECENT_LIMIT);
        if let Err(error) = storage::save(&self.recent_path, &self.recent) {
            logging::warn(&format!(
                "tools: no se pudieron guardar los recientes: {error}"
            ));
        }
    }

    fn register(&mut self, id: &'static str, rect: Rect, extra: u64) {
        self.regions.push(Region { id, rect, extra });
    }

    fn draw_button(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        id: &'static str,
        rect: Rect,
        label: &str,
        primary: bool,
    ) -> Result<()> {
        widgets::button(painter, theme, id, rect, label, primary)?;
        self.register(id, rect, 0);
        Ok(())
    }

    /// Dibuja el panel embebido en la isla: sin fondo opaco ni cabecera, con tarjetas de
    /// vidrio y medidas compactas para caber en el area de la pestana.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        self.draw_view(painter, theme, size, true)
    }

    fn draw_view(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Result<()> {
        let (width, height) = (size.0.max(0.0), size.1.max(0.0));
        self.regions.clear();
        self.link_targets.clear();
        self.list_rect = Rect::default();
        self.form_area = Rect::default();
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        let pad = if embedded { 12.0 } else { PAD };
        let left_w = if embedded { 206.0 } else { LEFT_W };
        let col_gap = if embedded { 12.0 } else { COL_GAP };
        let content_top = if embedded { 10.0 } else { CONTENT_TOP };
        let search_h = if embedded { 30.0 } else { SEARCH_H };
        let chip_h = if embedded { 20.0 } else { CHIP_H };
        let chip_gap = if embedded { 4.0 } else { CHIP_GAP };
        let chip_font = if embedded { 10.5 } else { 11.5 };
        let chip_pad = if embedded { 12.0 } else { 20.0 };
        let row_h = if embedded { 38.0 } else { ROW_H };
        let right_top = if embedded { 0.0 } else { RIGHT_TOP };
        let card_top = if embedded { 42.0 } else { CARD_TOP };
        let button_h = if embedded { 28.0 } else { BUTTON_H };
        let bottom_pad = if embedded { 12.0 } else { BOTTOM_PAD };
        let card_radius = if embedded { 14.0 } else { 16.0 };
        self.row_h = row_h;
        // Campos y busqueda usan vidrio derivado cuando la isla ya aporta fondo. El relleno
        // debe ser opaco para tapar el borde de foco que se pinta debajo.
        let field_theme = if embedded {
            let base = theme.window;
            let top = theme.glass_strong;
            let a = u32::from(top.3);
            let inv = 255 - a;
            let opaque = dux_ui::Rgba(
                ((u32::from(top.0) * a + u32::from(base.0) * inv) / 255) as u8,
                ((u32::from(top.1) * a + u32::from(base.1) * inv) / 255) as u8,
                ((u32::from(top.2) * a + u32::from(base.2) * inv) / 255) as u8,
                255,
            );
            let mut derived = *theme;
            derived.card = opaque;
            derived.track = theme.glass;
            derived
        } else {
            *theme
        };

        if !embedded {
            // Cabecera.
            let icon_rect = Rect::new(PAD, 20.0, 36.0, 36.0);
            painter.rounded_rect(icon_rect, 10.0, theme.accent_soft)?;
            painter.icon(ICON_TOOLS, icon_rect, 18.0, theme.accent, Align::Center)?;
            let title = i18n::t("tools.panel.title");
            let subtitle = i18n::t("tools.panel.subtitle");
            let text_x = PAD + 36.0 + 12.0;
            let text_w = (width - text_x - PAD).max(0.0);
            let fitted_title = fit_text(painter, &title, 24.0, 700, text_w);
            painter.text(
                &fitted_title,
                Rect::new(text_x, 14.0, text_w, 34.0),
                TextStyle::new(24.0, 700, theme.text, Align::Left),
            )?;
            let fitted_subtitle = fit_text(painter, &subtitle, 12.0, 400, text_w);
            painter.text(
                &fitted_subtitle,
                Rect::new(text_x, 46.0, text_w, 18.0),
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
        }

        // Columna izquierda: buscador, chips y catalogo.
        let left_x = pad;
        let search_rect = Rect::new(left_x, content_top, left_w, search_h);
        let placeholder = i18n::t("tools.panel.search_placeholder");
        self.search.blink_on = true;
        self.search.draw(
            painter,
            &field_theme,
            SEARCH_ID,
            search_rect,
            self.search_focused,
            Some(&placeholder),
        )?;
        self.register(SEARCH_ID, search_rect, 0);

        let mut chip_labels: Vec<(Option<Category>, String)> = Vec::new();
        chip_labels.push((None, i18n::t("tools.panel.all")));
        for category in &self.categories_present {
            chip_labels.push((Some(*category), i18n::t(category.key())));
        }
        let mut chip_x = left_x;
        let mut chip_y = content_top + search_h + if embedded { 6.0 } else { 8.0 };
        for (index, (category, label)) in chip_labels.iter().enumerate() {
            let chip_w = painter.measure_text(label, chip_font, 600) + chip_pad;
            if chip_x + chip_w > left_x + left_w && chip_x > left_x {
                chip_x = left_x;
                chip_y += chip_h + chip_gap;
            }
            let chip = Rect::new(chip_x, chip_y, chip_w, chip_h);
            let active = *category == self.category_filter;
            let (fill, color) = if active {
                (theme.accent, theme.on_accent)
            } else if embedded {
                (theme.glass, theme.muted)
            } else {
                (theme.track, theme.muted)
            };
            painter.rounded_rect(chip, chip_h / 2.0, fill)?;
            painter.text(
                label,
                chip,
                TextStyle::new(chip_font, 600, color, Align::Center),
            )?;
            self.register(CHIP_ID, chip, index as u64);
            chip_x += chip_w + chip_gap;
        }
        let list_y = chip_y + chip_h + if embedded { 6.0 } else { 8.0 };
        let list_card = Rect::new(
            left_x,
            list_y,
            left_w,
            (height - bottom_pad - list_y).max(0.0),
        );
        if list_card.h > 24.0 {
            if embedded {
                widgets::glass_card(painter, theme, list_card, card_radius, None)?;
            } else {
                painter.rounded_rect(list_card, 16.0, theme.card)?;
            }
            let inset = if embedded { 5.0 } else { 6.0 };
            let list_rect = Rect::new(
                list_card.x + inset,
                list_card.y + inset,
                (list_card.w - inset * 2.0).max(0.0),
                (list_card.h - inset * 2.0).max(0.0),
            );
            self.list_rect = list_rect;
            if self.filtered.is_empty() {
                let empty = i18n::t("tools.panel.empty");
                let hint = i18n::t("tools.panel.empty_hint");
                painter.text(
                    &empty,
                    Rect::new(list_rect.x, list_rect.y + 18.0, list_rect.w, 22.0),
                    TextStyle::new(13.0, 600, theme.text, Align::Center),
                )?;
                painter.text(
                    &hint,
                    Rect::new(
                        list_rect.x + 8.0,
                        list_rect.y + 42.0,
                        list_rect.w - 16.0,
                        18.0,
                    ),
                    TextStyle::new(11.0, 400, theme.muted, Align::Center),
                )?;
            } else {
                let descriptors = &self.descriptors;
                let filtered = &self.filtered;
                let favorites = &self.favorites;
                let list = &mut self.list;
                draw_list(
                    painter,
                    theme,
                    list,
                    ITEM_ID,
                    list_rect,
                    filtered.len(),
                    row_h,
                    |painter, row, index, selected| {
                        let Some(id) = filtered.get(index).copied() else {
                            return Ok(());
                        };
                        let Some(descriptor) =
                            descriptors.iter().find(|descriptor| descriptor.id == id)
                        else {
                            return Ok(());
                        };
                        let inset = if embedded { 1.0 } else { 2.0 };
                        let background =
                            Rect::new(row.x, row.y + inset, row.w, (row.h - inset * 2.0).max(0.0));
                        painter.rounded_rect(
                            background,
                            if embedded { 8.0 } else { 10.0 },
                            if selected {
                                theme.accent_soft
                            } else {
                                theme.glass
                            },
                        )?;
                        let text_w = (row.w - if embedded { 36.0 } else { 40.0 }).max(0.0);
                        let name = i18n::t(descriptor.name_key);
                        let name_size = if embedded { 11.5 } else { 12.5 };
                        let name = fit_text(painter, &name, name_size, 600, text_w);
                        painter.text(
                            &name,
                            Rect::new(
                                row.x + 12.0,
                                row.y + if embedded { 4.0 } else { 8.0 },
                                text_w,
                                if embedded { 16.0 } else { 18.0 },
                            ),
                            TextStyle::new(name_size, 600, theme.text, Align::Left),
                        )?;
                        let description = i18n::t(descriptor.description_key);
                        let desc_size = if embedded { 9.5 } else { 10.5 };
                        let description = fit_text(painter, &description, desc_size, 400, text_w);
                        painter.text(
                            &description,
                            Rect::new(
                                row.x + 12.0,
                                row.y + if embedded { 20.0 } else { 29.0 },
                                text_w,
                                if embedded { 14.0 } else { 16.0 },
                            ),
                            TextStyle::new(desc_size, 400, theme.muted, Align::Left),
                        )?;
                        let is_favorite = favorites.iter().any(|item| item == id);
                        painter.icon(
                            if is_favorite {
                                ICON_STAR_FILLED
                            } else {
                                ICON_STAR
                            },
                            Rect::new(
                                row.x + row.w - if embedded { 26.0 } else { 28.0 },
                                row.y,
                                if embedded { 18.0 } else { 20.0 },
                                row.h,
                            ),
                            if embedded { 13.0 } else { 14.0 },
                            if is_favorite {
                                theme.accent
                            } else {
                                theme.muted
                            },
                            Align::Center,
                        )?;
                        Ok(())
                    },
                )?;
            }
        }

        // Columna derecha.
        let right_x = left_x + left_w + col_gap;
        let right_w = (width - right_x - pad).max(0.0);
        let buttons_y = height - bottom_pad - button_h;
        let content_h = (buttons_y - 12.0 - card_top).max(0.0);
        let content_rect = Rect::new(right_x, card_top, right_w, content_h);
        if right_w <= 40.0 {
            return Ok(());
        }

        let Some(descriptor) = self.selected_descriptor() else {
            if embedded {
                widgets::glass_card(painter, theme, content_rect, card_radius, None)?;
            } else {
                painter.rounded_rect(content_rect, 16.0, theme.card)?;
            }
            let hint = i18n::t("tools.panel.no_selection");
            painter.text(
                &hint,
                content_rect,
                TextStyle::new(13.0, 500, theme.muted, Align::Center),
            )?;
            return Ok(());
        };

        let name = i18n::t(descriptor.name_key);
        let description = i18n::t(descriptor.description_key);
        let is_favorite = self.favorites.iter().any(|item| item == descriptor.id);
        let star_side = if embedded { 26.0 } else { 32.0 };
        let star_rect = Rect::new(
            right_x + right_w - star_side - 2.0,
            right_top,
            star_side,
            star_side,
        );
        let name_w = (right_w - star_side - 12.0).max(0.0);
        let name_size = if embedded { 15.5 } else { 21.0 };
        let name_fit = fit_text(painter, &name, name_size, 700, name_w);
        let title_h = if embedded { 22.0 } else { 30.0 };
        painter.text(
            &name_fit,
            Rect::new(right_x, right_top, name_w, title_h),
            TextStyle::new(name_size, 700, theme.text, Align::Left),
        )?;
        let desc_size = if embedded { 11.0 } else { 12.0 };
        let desc_h = if embedded { 14.0 } else { 18.0 };
        let desc_fit = fit_text(painter, &description, desc_size, 400, right_w);
        painter.text(
            &desc_fit,
            Rect::new(right_x, right_top + title_h, right_w, desc_h),
            TextStyle::new(desc_size, 400, theme.muted, Align::Left),
        )?;
        painter.rounded_rect(star_rect, if embedded { 8.0 } else { 10.0 }, theme.glass)?;
        painter.icon(
            if is_favorite {
                ICON_STAR_FILLED
            } else {
                ICON_STAR
            },
            star_rect,
            if embedded { 13.0 } else { 15.0 },
            if is_favorite {
                theme.accent
            } else {
                theme.muted
            },
            Align::Center,
        )?;
        self.register(FAV_ID, star_rect, 0);

        let view = match &self.status {
            RunStatus::Running {
                tool_id,
                fraction,
                message,
            } if *tool_id == descriptor.id => RightView::Running {
                fraction: *fraction,
                message: message.clone(),
            },
            RunStatus::Done { tool_id, result } if *tool_id == descriptor.id => {
                RightView::Done(result.clone())
            }
            _ => RightView::Form,
        };

        match view {
            RightView::Running { fraction, message } => {
                self.draw_running(
                    painter,
                    theme,
                    content_rect,
                    fraction,
                    message.as_deref(),
                    embedded,
                )?;
            }
            RightView::Done(result) => {
                self.draw_result(painter, theme, content_rect, &result, embedded)?;
                let copy_label = i18n::t("tools.panel.copy");
                let save_label = i18n::t("tools.panel.save");
                let clear_label = i18n::t("tools.panel.clear");
                let back_label = i18n::t("tools.panel.back");
                let has_text = matches!(
                    &result,
                    Ok(output) if output.text.as_deref().is_some_and(|text| !text.is_empty())
                );
                let button_font = if embedded { 12.0 } else { 13.0 };
                let button_pad = if embedded { 24.0 } else { 32.0 };
                let mut left_x_cursor = right_x;
                if has_text {
                    let copy_w = (painter.measure_text(&copy_label, button_font, 600) + button_pad)
                        .max(if embedded { 72.0 } else { 82.0 });
                    let copy_rect = Rect::new(left_x_cursor, buttons_y, copy_w, button_h);
                    self.draw_button(painter, theme, COPY_ID, copy_rect, &copy_label, true)?;
                    left_x_cursor += copy_w + 8.0;
                    let save_w = (painter.measure_text(&save_label, button_font, 600) + button_pad)
                        .max(if embedded { 104.0 } else { 118.0 });
                    let save_rect = Rect::new(left_x_cursor, buttons_y, save_w, button_h);
                    self.draw_button(painter, theme, SAVE_ID, save_rect, &save_label, false)?;
                }
                let back_w = (painter.measure_text(&back_label, button_font, 600) + button_pad)
                    .max(if embedded { 74.0 } else { 88.0 });
                let back_rect = Rect::new(right_x + right_w - back_w, buttons_y, back_w, button_h);
                self.draw_button(painter, theme, BACK_ID, back_rect, &back_label, false)?;
                let clear_w = (painter.measure_text(&clear_label, button_font, 600) + button_pad)
                    .max(if embedded { 74.0 } else { 88.0 });
                let clear_rect =
                    Rect::new(back_rect.x - 8.0 - clear_w, buttons_y, clear_w, button_h);
                self.draw_button(painter, theme, CLEAR_ID, clear_rect, &clear_label, false)?;
            }
            RightView::Form => {
                if embedded {
                    widgets::glass_card(painter, theme, content_rect, card_radius, None)?;
                } else {
                    painter.rounded_rect(content_rect, 16.0, theme.card)?;
                }
                let inner = Rect::new(
                    content_rect.x + 10.0,
                    content_rect.y + 8.0,
                    (content_rect.w - 20.0).max(0.0),
                    (content_rect.h - 16.0).max(0.0),
                );
                self.form_area = inner;
                if descriptor.fields.is_empty() {
                    let hint = i18n::t("tools.panel.no_fields");
                    painter.text(
                        &hint,
                        inner,
                        TextStyle::new(12.5, 500, theme.muted, Align::Center),
                    )?;
                } else if let Some(form) = &mut self.form {
                    form.set_blink(true);
                    form.draw(painter, &field_theme, &descriptor, inner, &|key| {
                        i18n::t(key)
                    })?;
                }
                let execute_label = i18n::t("tools.panel.execute");
                let clear_label = i18n::t("tools.panel.clear");
                let running = matches!(self.status, RunStatus::Running { .. });
                let button_font = if embedded { 12.0 } else { 13.0 };
                let button_pad = if embedded { 26.0 } else { 36.0 };
                let execute_w = (painter.measure_text(&execute_label, button_font, 600)
                    + button_pad)
                    .max(if embedded { 84.0 } else { 100.0 });
                let clear_w = (painter.measure_text(&clear_label, button_font, 600) + button_pad)
                    .max(if embedded { 74.0 } else { 88.0 });
                let execute_rect = Rect::new(
                    right_x + right_w - execute_w,
                    buttons_y,
                    execute_w,
                    button_h,
                );
                let clear_rect =
                    Rect::new(execute_rect.x - 8.0 - clear_w, buttons_y, clear_w, button_h);
                if running {
                    painter.rounded_rect(execute_rect, 12.0, theme.track)?;
                    painter.text(
                        &execute_label,
                        execute_rect,
                        TextStyle::new(button_font, 600, theme.muted, Align::Center),
                    )?;
                } else {
                    self.draw_button(
                        painter,
                        theme,
                        EXECUTE_ID,
                        execute_rect,
                        &execute_label,
                        true,
                    )?;
                }
                self.draw_button(painter, theme, CLEAR_ID, clear_rect, &clear_label, false)?;
            }
        }
        Ok(())
    }

    fn draw_running(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        fraction: Option<f32>,
        message: Option<&str>,
        embedded: bool,
    ) -> Result<()> {
        if embedded {
            widgets::glass_card(painter, theme, rect, 14.0, None)?;
        } else {
            painter.rounded_rect(rect, 16.0, theme.card)?;
        }
        let label = i18n::t("tools.panel.running");
        painter.text(
            &label,
            Rect::new(rect.x + 16.0, rect.y + 18.0, rect.w - 32.0, 26.0),
            TextStyle::new(15.0, 600, theme.text, Align::Left),
        )?;
        if let Some(message) = message.filter(|text| !text.is_empty()) {
            let message = fit_text(painter, message, 12.0, 400, (rect.w - 32.0).max(0.0));
            painter.text(
                &message,
                Rect::new(rect.x + 16.0, rect.y + 46.0, rect.w - 32.0, 18.0),
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
        }
        let bar = Rect::new(rect.x + 16.0, rect.y + 84.0, (rect.w - 32.0).max(0.0), 8.0);
        widgets::progress(painter, theme, bar, fraction, self.phase)?;
        if let Some(value) = fraction {
            let pct = format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as i32);
            painter.text(
                &pct,
                Rect::new(rect.x + 16.0, rect.y + 100.0, rect.w - 32.0, 18.0),
                TextStyle::new(12.0, 600, theme.accent, Align::Right),
            )?;
        }
        Ok(())
    }

    fn draw_result(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        result: &std::result::Result<ToolOutput, String>,
        embedded: bool,
    ) -> Result<()> {
        if embedded {
            widgets::glass_card(painter, theme, rect, 14.0, None)?;
        } else {
            painter.rounded_rect(rect, 16.0, theme.card)?;
        }
        let is_error = result.is_err();
        let heading = i18n::t(if is_error {
            "tools.panel.error"
        } else {
            "tools.panel.result"
        });
        painter.text(
            &heading,
            Rect::new(rect.x + 16.0, rect.y + 12.0, rect.w - 32.0, 22.0),
            TextStyle::new(
                14.0,
                600,
                if is_error { theme.danger } else { theme.text },
                Align::Left,
            ),
        )?;

        let (text, files, folder): (Option<String>, Vec<PathBuf>, Option<PathBuf>) = match result {
            Ok(output) => (
                output.text.clone().filter(|text| !text.is_empty()),
                output.files.clone(),
                output.folder.clone(),
            ),
            Err(message) => (
                Some(message.clone()).filter(|text| !text.is_empty()),
                Vec::new(),
                None,
            ),
        };

        // Enlaces a archivos y carpeta.
        let mut links: Vec<(&'static str, &'static str, String)> = Vec::new();
        for file in &files {
            links.push((FILE_ID, ICON_FILE, file.to_string_lossy().into_owned()));
        }
        if let Some(folder) = &folder {
            links.push((
                FOLDER_ID,
                ICON_FOLDER,
                folder.to_string_lossy().into_owned(),
            ));
        }
        let shown_links = links.len().min(MAX_LINKS);
        let hidden_links = links.len().saturating_sub(shown_links);
        let links_h = if links.is_empty() {
            0.0
        } else {
            20.0 + shown_links as f32 * 24.0 + if hidden_links > 0 { 16.0 } else { 0.0 }
        };
        let links_y = rect.y + rect.h - 14.0 - links_h;
        let text_rect = Rect::new(
            rect.x + 16.0,
            rect.y + 42.0,
            (rect.w - 32.0).max(0.0),
            (links_y - 8.0 - (rect.y + 42.0)).max(0.0),
        );

        let lines: Vec<String> = match &text {
            Some(text) => text.split('\n').map(|line| line.to_string()).collect(),
            None => Vec::new(),
        };
        if lines.is_empty() {
            let hint = i18n::t(if is_error {
                "tools.panel.error"
            } else {
                "tools.panel.no_result"
            });
            painter.text(
                &hint,
                Rect::new(text_rect.x, text_rect.y, text_rect.w, text_rect.h.min(24.0)),
                TextStyle::new(12.0, 500, theme.muted, Align::Left),
            )?;
            self.result_max_scroll = 0.0;
        } else if text_rect.h >= LINE_H && text_rect.w > 0.0 {
            let visible_lines = ((text_rect.h / LINE_H).floor() as usize).max(1);
            let max_scroll = lines.len().saturating_sub(visible_lines) as f32 * LINE_H;
            self.result_max_scroll = max_scroll;
            self.result_scroll = self.result_scroll.clamp(0.0, max_scroll);
            let first = (self.result_scroll / LINE_H).floor() as usize;
            painter.push_clip(text_rect);
            for (offset, line) in lines.iter().skip(first).take(visible_lines).enumerate() {
                let fitted = fit_text(painter, line, 12.5, 400, text_rect.w);
                painter.text(
                    &fitted,
                    Rect::new(
                        text_rect.x,
                        text_rect.y + offset as f32 * LINE_H,
                        text_rect.w,
                        LINE_H,
                    ),
                    TextStyle::new(
                        12.5,
                        400,
                        if is_error { theme.danger } else { theme.text },
                        Align::Left,
                    ),
                )?;
            }
            painter.pop_clip();
        }

        if !links.is_empty() && links_y > rect.y + 20.0 {
            let files_label = i18n::t("tools.panel.files");
            painter.text(
                &files_label,
                Rect::new(rect.x + 16.0, links_y, rect.w - 32.0, 18.0),
                TextStyle::new(11.5, 600, theme.muted, Align::Left),
            )?;
            let mut y = links_y + 20.0;
            for (id, glyph, target) in links.into_iter().take(shown_links) {
                let row = Rect::new(rect.x + 12.0, y, (rect.w - 24.0).max(0.0), 24.0);
                painter.icon(
                    glyph,
                    Rect::new(row.x + 4.0, row.y, 16.0, row.h),
                    12.0,
                    theme.accent,
                    Align::Left,
                )?;
                let text_w = (row.w - 28.0).max(0.0);
                let fitted = fit_text(painter, &target, 12.0, 500, text_w);
                painter.text(
                    &fitted,
                    Rect::new(row.x + 24.0, row.y, text_w, row.h),
                    TextStyle::new(12.0, 500, theme.accent, Align::Left),
                )?;
                let extra = self.link_targets.len() as u64;
                self.link_targets.push(target);
                self.register(id, row, extra);
                y += 24.0;
            }
            if hidden_links > 0 {
                let more = format!("+{hidden_links}");
                painter.text(
                    &more,
                    Rect::new(rect.x + 20.0, y, rect.w - 40.0, 16.0),
                    TextStyle::new(11.0, 500, theme.muted, Align::Left),
                )?;
            }
        }
        Ok(())
    }

    fn pick_path(&mut self, field_key: &'static str, kind: PickKind) {
        let Some(descriptor) = self.selected_descriptor() else {
            return;
        };
        let Some(field) = descriptor
            .fields
            .iter()
            .find(|field| field.key == field_key)
        else {
            return;
        };
        let title = i18n::t(field.label_key);
        let owned_filters = filters_for_field(field);
        let filters: Vec<(&str, &[&str])> = owned_filters
            .iter()
            .map(|(name, extensions)| (name.as_str(), extensions.as_slice()))
            .collect();
        let owner = self.owner;
        let picked: Option<String> = match kind {
            PickKind::OpenFile => dialog::open_file(owner, &title, &filters)
                .map(|path| path.to_string_lossy().into_owned()),
            PickKind::OpenFiles => {
                let files = dialog::open_files(owner, &title, &filters);
                if files.is_empty() {
                    None
                } else {
                    Some(
                        files
                            .iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                }
            }
            PickKind::Folder => {
                dialog::pick_folder(owner, &title).map(|path| path.to_string_lossy().into_owned())
            }
            PickKind::SaveFile => dialog::save_file(owner, &title, &filters, None)
                .map(|path| path.to_string_lossy().into_owned()),
        };
        if let Some(value) = picked
            && let Some(form) = &mut self.form
        {
            form.set_value(field_key, value);
        }
    }

    fn save_result(&mut self) {
        let Some(text) = self.result_text() else {
            return;
        };
        let title = i18n::t("tools.panel.save_title");
        let filter_name = i18n::t("tools.panel.save_filter");
        let specs: [(&str, &[&str]); 1] = [(&filter_name, TXT_FILTER)];
        let default_name = format!("{}.txt", i18n::t("tools.panel.save_filename"));
        let Some(path) = dialog::save_file(self.owner, &title, &specs, Some(&default_name)) else {
            return;
        };
        if let Err(error) = fs::write(&path, text.as_bytes()) {
            logging::warn(&format!(
                "tools: no se pudo guardar el resultado en {}: {error}",
                path.display()
            ));
        } else {
            logging::info(&format!("tools: resultado guardado en {}", path.display()));
        }
    }

    pub fn click(&mut self, x: f32, y: f32) -> Option<ToolsAction> {
        self.pointer = (x, y);
        let hit = self
            .regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied();
        if let Some(region) = hit {
            match region.id {
                CHIP_ID => {
                    let index = region.extra as usize;
                    self.category_filter = if index == 0 {
                        None
                    } else {
                        self.categories_present.get(index - 1).copied()
                    };
                    self.refresh_filtered();
                }
                FAV_ID => {
                    if let Some(id) = self.selected_id {
                        self.toggle_favorite(id);
                    }
                }
                SEARCH_ID => {
                    self.search_focused = true;
                    if let Some(form) = &mut self.form {
                        form.click(-1000.0, -1000.0);
                    }
                }
                EXECUTE_ID => {
                    if matches!(self.status, RunStatus::Running { .. }) {
                        return None;
                    }
                    let descriptor = self.selected_descriptor()?;
                    let Some(form) = &self.form else {
                        return None;
                    };
                    let input = form.to_input(&descriptor);
                    let title = i18n::t(descriptor.name_key);
                    self.run_request = Some(ToolRunRequest {
                        id: descriptor.id,
                        title,
                        input,
                    });
                    self.status = RunStatus::Running {
                        tool_id: descriptor.id,
                        fraction: None,
                        message: None,
                    };
                    self.phase = 0.0;
                    self.record_recent(descriptor.id);
                    self.refresh_filtered();
                }
                CLEAR_ID => {
                    if matches!(self.status, RunStatus::Running { .. }) {
                        return None;
                    }
                    if let Some(descriptor) = self.selected_descriptor()
                        && let Some(form) = &mut self.form
                    {
                        form.reset(&descriptor);
                    }
                    self.status = RunStatus::Idle;
                    self.result_scroll = 0.0;
                    self.result_max_scroll = 0.0;
                }
                BACK_ID => {
                    self.status = RunStatus::Idle;
                    self.result_scroll = 0.0;
                    self.result_max_scroll = 0.0;
                }
                COPY_ID => {
                    if let Some(text) = self.result_text() {
                        return Some(ToolsAction::Copy(text));
                    }
                }
                SAVE_ID => self.save_result(),
                FILE_ID | FOLDER_ID => {
                    if let Some(target) = self.link_targets.get(region.extra as usize) {
                        return Some(ToolsAction::Open(target.clone()));
                    }
                }
                _ => {}
            }
            return None;
        }

        // Zona del catalogo: seleccionar herramienta o alternar estrella.
        let list_rect = self.list_rect;
        if list_rect.contains(x, y) && !self.filtered.is_empty() {
            let offset = y - list_rect.y + self.list.scroll;
            if offset >= 0.0 {
                let index = (offset / self.row_h).floor() as usize;
                if index < self.filtered.len() {
                    let id = self.filtered[index];
                    if x >= list_rect.x + list_rect.w - 30.0 {
                        self.toggle_favorite(id);
                    } else if self.selected_id != Some(id) {
                        self.selected_id = Some(id);
                        self.form = self
                            .descriptor(id)
                            .map(|descriptor| FormState::new(&descriptor));
                        self.result_scroll = 0.0;
                        self.result_max_scroll = 0.0;
                        self.list.selected = Some(index);
                    } else {
                        self.list.selected = Some(index);
                    }
                    self.search_focused = false;
                    if let Some(form) = &mut self.form {
                        form.click(-1000.0, -1000.0);
                    }
                }
            }
            return None;
        }

        // Formulario.
        if self.form_area.contains(x, y) && !self.is_result_view() {
            self.search_focused = false;
            let action = self.form.as_mut().and_then(|form| form.click(x, y));
            if let Some(FormAction::PickPath { field, kind }) = action {
                self.pick_path(field, kind);
            } else if let Some(FormAction::Submit) = action {
                // Reservado: el formulario no emite Submit todavia.
            }
            return None;
        }

        // Clic en zona vacia: quitar foco.
        self.search_focused = false;
        if let Some(form) = &mut self.form {
            form.click(-1000.0, -1000.0);
        }
        None
    }

    fn search_key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        let changed = if ctrl {
            match vk {
                0x41 => {
                    self.search.edit.select_all();
                    false
                }
                0x5A => {
                    if shift {
                        self.search.edit.redo()
                    } else {
                        self.search.edit.undo()
                    }
                }
                0x59 => self.search.edit.redo(),
                _ => map_edit_key(vk).is_some_and(|key| self.search.edit.key(key, ctrl, shift)),
            }
        } else {
            map_edit_key(vk).is_some_and(|key| self.search.edit.key(key, ctrl, shift))
        };
        if changed {
            self.refresh_filtered();
        }
        changed
    }

    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if self.search_focused {
            return self.search_key(vk, ctrl, shift);
        }
        if self.is_result_view() {
            let step = match vk {
                0x26 => -LINE_H,
                0x28 => LINE_H,
                0x21 => -LINE_H * 4.0,
                0x22 => LINE_H * 4.0,
                _ => return false,
            };
            let next = (self.result_scroll + step).clamp(0.0, self.result_max_scroll);
            let changed = (next - self.result_scroll).abs() > f32::EPSILON;
            self.result_scroll = next;
            return changed;
        }
        let Some(form) = &mut self.form else {
            return false;
        };
        form.key(vk, ctrl, shift)
    }

    pub fn char_input(&mut self, ch: char) -> bool {
        if self.search_focused {
            let changed = self.search.edit.insert_char(ch);
            if changed {
                self.refresh_filtered();
            }
            return changed;
        }
        if self.is_result_view() {
            return false;
        }
        self.form.as_mut().is_some_and(|form| form.char_input(ch))
    }

    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.is_result_view() {
            let step = delta as f32 / 120.0 * LINE_H * 3.0;
            let next = (self.result_scroll - step).clamp(0.0, self.result_max_scroll);
            let changed = (next - self.result_scroll).abs() > f32::EPSILON;
            self.result_scroll = next;
            return changed;
        }
        let (px, py) = self.pointer;
        if self.list_rect.contains(px, py) {
            let before = self.list.scroll;
            self.list
                .wheel(delta, self.row_h, self.filtered.len(), self.list_rect.h);
            return (self.list.scroll - before).abs() > f32::EPSILON;
        }
        if self.form_area.contains(px, py)
            && let Some(form) = &mut self.form
        {
            return form.wheel(delta, self.form_area.h);
        }
        false
    }

    pub fn paste(&mut self, text: &str) -> bool {
        if self.search_focused {
            let changed = self.search.edit.paste(text);
            if changed {
                self.refresh_filtered();
            }
            return changed;
        }
        if self.is_result_view() {
            return false;
        }
        self.form.as_mut().is_some_and(|form| form.paste(text))
    }

    pub fn copy(&self) -> Option<String> {
        if self.is_result_view() {
            return self.result_text();
        }
        if self.search_focused {
            return self.search.edit.copy();
        }
        self.form.as_ref().and_then(|form| form.copy())
    }
}

fn load_recent(path: &Path) -> Vec<String> {
    storage::load_or_recover::<Vec<String>>(path).data
}

fn filters_for_field(field: &ToolField) -> Vec<(String, Vec<&'static str>)> {
    let filters = match field.kind {
        FieldKind::File(filters) | FieldKind::Files(filters) | FieldKind::SaveFile(filters) => {
            filters
        }
        FieldKind::Folder => &[] as &[dux_contracts::tool::FileFilter],
        _ => return Vec::new(),
    };
    filters
        .iter()
        .map(|filter| (i18n::t(filter.name_key), filter.extensions.to_vec()))
        .collect()
}

fn map_edit_key(vk: u32) -> Option<Key> {
    Some(match vk {
        0x08 => Key::Backspace,
        0x2E => Key::Delete,
        0x25 => Key::Left,
        0x27 => Key::Right,
        0x26 => Key::Up,
        0x28 => Key::Down,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x0D => Key::Enter,
        _ => return None,
    })
}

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

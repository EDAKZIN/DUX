//! Panel de Herramientas: catalogo de tarjetas con categorias y busqueda, y vista de
//! herramienta con formulario, ejecucion y resultado.
//!
//! Identidad visual: cada categoria tiene un color de acento suave y un glifo; la ficha de
//! cada tarjeta y de la cabecera de la herramienta usan ese color con una variante de
//! luminosidad (85/100/115 %) derivada de un hash FNV del id, y el tema claro lo oscurece
//! ~62 % (`ink`). Solo se tiñen fichas, iconos de categoria, estrella favorita y una barra
//! pequena en la tarjeta; el resto del panel sigue monocromo y de vidrio.
//!
//! Regiones propias: `tools.search`, `tools.search_clear`, `tools.chip` (categorias),
//! `tools.item` (tarjetas), `tools.fav`, `tools.filters_clear`, `tools.back`, `tools.clear`,
//! `tools.execute`, `tools.edit`, `tools.cancel`, `tools.copy`, `tools.save`, `tools.file`
//! y `tools.folder`. Las del formulario las registra `FormState` (`form.*`).

use dux_contracts::tool::{Category, FieldKind, ToolDescriptor, ToolField, ToolInput, ToolOutput};
use dux_core::{i18n, logging, storage};
use dux_platform::dialog;
use dux_tools::ToolRegistry;
use dux_ui::form::{FormAction, FormState, PickKind};
use dux_ui::input::{Key, TextField};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Rgba, Theme};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;

pub const SEARCH_ID: &str = "tools.search";
pub const SEARCH_CLEAR_ID: &str = "tools.search_clear";
pub const CHIP_ID: &str = "tools.chip";
pub const ITEM_ID: &str = "tools.item";
pub const FAV_ID: &str = "tools.fav";
pub const FILTERS_CLEAR_ID: &str = "tools.filters_clear";
pub const EXECUTE_ID: &str = "tools.execute";
pub const CLEAR_ID: &str = "tools.clear";
pub const EDIT_ID: &str = "tools.edit";
pub const CANCEL_ID: &str = "tools.cancel";
pub const COPY_ID: &str = "tools.copy";
pub const SAVE_ID: &str = "tools.save";
pub const BACK_ID: &str = "tools.back";
pub const FILE_ID: &str = "tools.file";
pub const FOLDER_ID: &str = "tools.folder";

const PAD: f32 = 12.0;
const HEADER_Y: f32 = 8.0;
const HEADER_H: f32 = 34.0;
const CONTENT_TOP: f32 = 52.0;
const FOOTER_H: f32 = 34.0;
const SEARCH_W: f32 = 252.0;
const SIDEBAR_W: f32 = 136.0;
const SIDEBAR_GAP: f32 = 10.0;
const SIDEBAR_ITEM_H: f32 = 23.0;
const CARD_MIN_W: f32 = 196.0;
const CARD_H: f32 = 56.0;
const CARD_GAP: f32 = 8.0;
const SCROLLBAR_W: f32 = 8.0;
const LINK_H: f32 = 24.0;
const LINK_GAP: f32 = 2.0;
const LINE_H: f32 = 19.0;
const RESULT_FONT: f32 = 12.5;
const MAX_RESULT_LINES: usize = 8;
const MAX_WRAP_LINES: usize = 320;
const RECENT_LIMIT: usize = 12;
const MAX_LINKS: usize = 4;
const TXT_FILTER: &[&str] = &["txt"];

/// Tamano maximo (en bytes) de un archivo de texto que se carga al soltarlo.
const MAX_DROPPED_TEXT_BYTES: u64 = 4 * 1024 * 1024;
/// Bytes iniciales que se inspeccionan en busca de NUL para detectar binarios.
const DROPPED_BINARY_PROBE: usize = 8 * 1024;
/// Claves de campos `Text` auxiliares (patrones, nombres, sustituciones...) que no
/// representan el contenido de entrada al soltar un archivo.
const AUXILIARY_TEXT_KEYS: &[&str] = &[
    "name",
    "pattern",
    "find",
    "replace",
    "search",
    "query",
    "key",
    "prefix",
    "suffix",
    "from",
    "to",
    "from_tz",
    "to_tz",
    "start",
    "end",
    "extension",
    "from_ext",
    "to_ext",
];

const ICON_TOOLS: &str = "\u{E90F}";
const ICON_ALL: &str = "\u{E71D}";
const ICON_SEARCH: &str = "\u{E721}";
const ICON_BACK: &str = "\u{E76B}";
const ICON_CLOSE: &str = "\u{E711}";
const ICON_STAR: &str = "\u{E734}";
const ICON_STAR_FILLED: &str = "\u{E735}";
const ICON_FILE: &str = "\u{E8A5}";
const ICON_FOLDER: &str = "\u{E8B7}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_ERROR: &str = "\u{E783}";
const ICON_TEXT: &str = "\u{E8D2}";
const ICON_CODE: &str = "\u{E943}";
const ICON_CALC: &str = "\u{E8EF}";
const ICON_IMAGE: &str = "\u{EB9F}";
const ICON_AUDIO: &str = "\u{E8D6}";
const ICON_VIDEO: &str = "\u{E714}";
const ICON_GLOBE: &str = "\u{E774}";
const ICON_MISC: &str = "\u{E7C3}";

/// Paleta local de acento por categoría (tema oscuro). Tonos suaves que solo tiñen la
/// ficha y el acento de la herramienta; el resto del panel sigue monocromo y de vidrio.
const CATEGORY_PALETTE: [(Category, Rgba); 10] = [
    (Category::Text, Rgba(0x9D, 0xB8, 0xFF, 255)),
    (Category::Dev, Rgba(0xC4, 0xB5, 0xFD, 255)),
    (Category::Calc, Rgba(0xFC, 0xD3, 0x4D, 255)),
    (Category::Files, Rgba(0x7D, 0xD3, 0xFC, 255)),
    (Category::Image, Rgba(0xF9, 0xA8, 0xD4, 255)),
    (Category::Audio, Rgba(0x86, 0xEF, 0xAC, 255)),
    (Category::Video, Rgba(0xFD, 0xBA, 0x74, 255)),
    (Category::Pdf, Rgba(0xFC, 0xA5, 0xA5, 255)),
    (Category::Network, Rgba(0x5E, 0xEA, 0xD4, 255)),
    (Category::Misc, Rgba(0xCB, 0xD5, 0xE1, 255)),
];

/// Luminosidad (en %) de las tres variantes por herramienta dentro de su categoría.
const VARIANT_PERCENTS: [u16; 3] = [85, 100, 115];
/// Alfa del fondo de la ficha (20 %) y de su borde (35 %).
const BADGE_FILL_ALPHA: u8 = 51;
const BADGE_BORDER_ALPHA: u8 = 89;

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

/// Estado del panel de Herramientas.
pub struct ToolsPanel {
    descriptors: Vec<ToolDescriptor>,
    categories_present: Vec<Category>,
    owner: Option<HWND>,
    favorites: Vec<String>,
    favorites_dirty: bool,
    recent: Vec<String>,
    recent_path: PathBuf,
    /// Herramienta abierta; `None` muestra el catalogo.
    selected_id: Option<&'static str>,
    filtered: Vec<&'static str>,
    search: TextField,
    search_focused: bool,
    category_filter: Option<Category>,
    form: Option<FormState>,
    status: RunStatus,
    phase: f32,
    run_request: Option<ToolRunRequest>,
    cancel_requested: bool,
    cancel_supported: bool,
    regions: Vec<Region>,
    link_targets: Vec<String>,
    result_scroll: f32,
    result_max_scroll: f32,
    grid_scroll: f32,
    grid_max_scroll: f32,
    grid_rect: Rect,
    sidebar_rect: Rect,
    form_area: Rect,
    pointer: (f32, f32),
    pointer_seen: bool,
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
            form: None,
            status: RunStatus::Idle,
            phase: 0.0,
            run_request: None,
            cancel_requested: false,
            cancel_supported: false,
            regions: Vec::new(),
            link_targets: Vec::new(),
            result_scroll: 0.0,
            result_max_scroll: 0.0,
            grid_scroll: 0.0,
            grid_max_scroll: 0.0,
            grid_rect: Rect::default(),
            sidebar_rect: Rect::default(),
            form_area: Rect::default(),
            pointer: (0.0, 0.0),
            pointer_seen: false,
        };
        panel.refresh_filtered();
        panel
    }

    /// Abre una herramienta por id (por ejemplo desde Buscar); limpia filtros si hace falta.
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
            self.refresh_filtered();
        }
        self.open_tool(descriptor.id);
        true
    }

    /// Rellena la herramienta abierta con los archivos soltados sobre la isla (arrastrar y
    /// soltar). Si la herramienta tiene campos de ruta (`File`/`Folder`/`SaveFile` toman
    /// `paths[0]` y `Files` une todas con `\n`), se rellena el primero de ellos. Si no los
    /// tiene, el primer archivo soltado se lee como texto y se carga en el campo de
    /// contenido que elige [`content_field`] (el primer `Multiline` o, si no hay, el primer
    /// `Text` que no sea una clave auxiliar); asi los formateadores, conversores y
    /// utilidades de texto aceptan un archivo igual que si se pegara su contenido. El
    /// archivo debe ser de texto y de hasta 4 MiB ([`read_dropped_text`]); no se ejecuta la
    /// herramienta, solo se rellena el campo y el llamador repinta.
    ///
    /// Devuelve `false` sin tocar nada si no llegan rutas, no hay herramienta abierta, esta
    /// ejecutando o mostrando resultado, no hay campo de archivo ni de contenido, o el
    /// archivo no se puede leer, es binario o supera el limite.
    pub fn accept_dropped_paths(&mut self, paths: &[String]) -> bool {
        if paths.is_empty() || self.is_running_view() || self.is_result_view() {
            return false;
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        if let Some(field) = descriptor
            .fields
            .iter()
            .find(|field| is_path_field(field.kind))
        {
            let value = match field.kind {
                FieldKind::Files(_) => paths
                    .iter()
                    .map(|path| path.trim())
                    .filter(|path| !path.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => paths
                    .first()
                    .map(|path| path.trim().to_string())
                    .unwrap_or_default(),
            };
            if value.is_empty() {
                return false;
            }
            let Some(form) = &mut self.form else {
                return false;
            };
            form.set_value(field.key, value);
            return true;
        }

        // Sin campos de ruta: el primer archivo soltado se carga como texto en el campo
        // de contenido de la herramienta.
        let Some(field) = content_field(&descriptor) else {
            return false;
        };
        let Some(path) = paths
            .iter()
            .map(|path| path.trim())
            .find(|path| !path.is_empty())
        else {
            return false;
        };
        let Some(content) = read_dropped_text(path, MAX_DROPPED_TEXT_BYTES) else {
            return false;
        };
        let Some(form) = &mut self.form else {
            return false;
        };
        form.set_value(field.key, content);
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

    /// Habilita el boton "Cancelar" durante la ejecucion (gancho para la app: debe
    /// consumir [`Self::take_cancel_request`] y cancelar la tarea en su gestor).
    #[allow(dead_code)]
    pub fn set_cancel_supported(&mut self, supported: bool) {
        self.cancel_supported = supported;
    }

    /// Verdadero una sola vez tras pulsar "Cancelar" en una ejecucion activa.
    #[allow(dead_code)]
    pub fn take_cancel_request(&mut self) -> bool {
        std::mem::take(&mut self.cancel_requested)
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
        if self.search_focused && self.selected_id.is_none() {
            return true;
        }
        if self.is_result_view() || self.is_running_view() {
            return false;
        }
        self.form
            .as_ref()
            .is_some_and(|form| form.focused().is_some())
    }

    /// Enciende o apaga el cursor de la busqueda y del formulario (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.search.blink_on = on;
        if let Some(form) = &mut self.form {
            form.set_blink(on);
        }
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
        self.pointer_seen = true;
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

    fn is_running_view(&self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        matches!(&self.status, RunStatus::Running { tool_id, .. } if *tool_id == id)
    }

    fn result_text(&self) -> Option<String> {
        match &self.status {
            RunStatus::Done {
                result: Ok(output), ..
            } => output.text.clone().filter(|text| !text.is_empty()),
            _ => None,
        }
    }

    fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|item| item == id)
    }

    fn is_hovered(&self, rect: Rect) -> bool {
        self.pointer_seen && rect.contains(self.pointer.0, self.pointer.1)
    }

    fn refresh_filtered(&mut self) {
        let query = self.search.edit.text().trim().to_lowercase();
        self.filtered = filter_catalog(
            &self.descriptors,
            &self.favorites,
            &self.recent,
            &query,
            self.category_filter,
            &|key| i18n::t(key),
        );
        if self.grid_rect.w > 0.0 {
            let cols = grid_columns(
                (self.grid_rect.w - SCROLLBAR_W).max(0.0),
                CARD_MIN_W,
                CARD_GAP,
            );
            let (_, max_scroll) = grid_metrics(
                self.filtered.len(),
                cols,
                CARD_H,
                CARD_GAP,
                self.grid_rect.h,
            );
            self.grid_max_scroll = max_scroll;
            self.grid_scroll = self.grid_scroll.clamp(0.0, max_scroll);
        }
    }

    fn open_tool(&mut self, id: &'static str) {
        let Some(descriptor) = self.descriptor(id) else {
            return;
        };
        // Un resultado ya visto de otra herramienta no se conserva al cambiar.
        if let RunStatus::Done { tool_id, .. } = &self.status
            && *tool_id != id
        {
            self.status = RunStatus::Idle;
        }
        self.selected_id = Some(id);
        self.form = Some(FormState::new(&descriptor));
        self.search_focused = false;
        self.result_scroll = 0.0;
        self.result_max_scroll = 0.0;
    }

    /// Cierra la herramienta y vuelve al catalogo conservando busqueda y categoria.
    fn back_to_catalog(&mut self) {
        self.selected_id = None;
        self.form = None;
        self.search_focused = false;
        self.result_scroll = 0.0;
        self.result_max_scroll = 0.0;
        // Si seguia ejecutandose se conserva el estado para recibir el resultado;
        // un resultado ya mostrado se descarta.
        if matches!(self.status, RunStatus::Done { .. }) {
            self.status = RunStatus::Idle;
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

    fn execute_selected(&mut self) {
        if self.is_running_view() || self.is_result_view() {
            return;
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return;
        };
        let Some(form) = &self.form else {
            return;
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
        // Los recientes cambian el orden del catalogo; la herramienta abierta no se toca.
        self.refresh_filtered();
        self.search_focused = false;
    }

    fn register(&mut self, id: &'static str, rect: Rect, extra: u64) {
        self.regions.push(Region { id, rect, extra });
    }

    fn draw_footer_button(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        id: &'static str,
        rect: Rect,
        label: &str,
        primary: bool,
    ) -> Result<()> {
        draw_pill(painter, theme, rect, label, primary, self.is_hovered(rect))?;
        self.register(id, rect, 0);
        Ok(())
    }

    /// Dibuja el panel embebido en la isla: catalogo o herramienta abierta.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        let (width, height) = (size.0.max(0.0), size.1.max(0.0));
        self.regions.clear();
        self.link_targets.clear();
        self.grid_rect = Rect::default();
        self.sidebar_rect = Rect::default();
        self.form_area = Rect::default();
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        if self.selected_id.is_some() {
            self.draw_tool(painter, theme, width, height)
        } else {
            self.draw_catalog(painter, theme, width, height)
        }
    }

    /// Catalogo: cabecera con contador y busqueda, categorias a la izquierda y
    /// cuadricula de tarjetas con favoritos y recientes primero.
    fn draw_catalog(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Result<()> {
        let field_theme = glass_field_theme(theme);
        let bare = bare_field_theme(&field_theme);

        let badge = Rect::new(PAD, HEADER_Y + 3.0, 28.0, 28.0);
        widgets::icon_badge(painter, badge, ICON_TOOLS, theme.accent, 14.0)?;

        let search_w = SEARCH_W.min((width * 0.42).clamp(170.0, SEARCH_W));
        let search = Rect::new(
            (width - PAD - search_w).max(0.0),
            HEADER_Y,
            search_w,
            HEADER_H,
        );
        let title_x = PAD + 38.0;
        let title_right = (search.x - 12.0).max(title_x);

        // Titulo y contador (filtradas/total) en una ficha tenue.
        let count_text = if self.filtered.len() == self.descriptors.len() {
            self.descriptors.len().to_string()
        } else {
            format!("{}/{}", self.filtered.len(), self.descriptors.len())
        };
        let count_w = (painter.measure_text(&count_text, 10.5, 600) + 14.0).max(26.0);
        let title_full = i18n::t("tools.panel.title");
        let title_avail = (title_right - title_x).max(0.0);
        let full_w = painter.measure_text(&title_full, 16.0, 700);
        let (title_text, title_w) = if full_w + 8.0 + count_w <= title_avail {
            (title_full, full_w)
        } else {
            let fitted = fit_text(
                painter,
                &title_full,
                16.0,
                700,
                (title_avail - count_w - 8.0).max(0.0),
            );
            let fitted_w = painter.measure_text(&fitted, 16.0, 700);
            (fitted, fitted_w)
        };
        painter.text(
            &title_text,
            Rect::new(title_x, HEADER_Y, title_avail, HEADER_H),
            TextStyle::new(16.0, 700, theme.text, Align::Left),
        )?;
        let chip_x = title_x + title_w + 8.0;
        if chip_x + count_w <= title_right + 0.5 {
            let chip = Rect::new(chip_x, HEADER_Y + 8.0, count_w, 18.0);
            painter.rounded_rect(chip, 9.0, theme.glass)?;
            painter.round_rect_stroke(chip, 9.0, 1.0, theme.border)?;
            painter.text(
                &count_text,
                chip,
                TextStyle::new(10.5, 600, theme.muted, Align::Center),
            )?;
        }

        // Caja de busqueda prominente con lupa y boton de limpiar.
        if search.w > 80.0 {
            painter.rounded_rect(search, 10.0, field_theme.card)?;
            if self.search_focused {
                painter.round_rect_stroke(search, 10.0, 1.5, theme.accent)?;
            } else {
                painter.round_rect_stroke(search, 10.0, 1.0, theme.border)?;
            }
            painter.icon(
                ICON_SEARCH,
                Rect::new(search.x + 10.0, search.y, 14.0, search.h),
                13.0,
                if self.search_focused {
                    theme.text
                } else {
                    theme.muted
                },
                Align::Left,
            )?;
            let has_clear = !self.search.edit.is_empty();
            let right_inset = if has_clear { 28.0 } else { 10.0 };
            let field_rect = Rect::new(
                search.x + 30.0,
                search.y + 2.0,
                (search.w - 30.0 - right_inset).max(0.0),
                (search.h - 4.0).max(0.0),
            );
            let placeholder = i18n::t("tools.panel.search_placeholder");
            self.search.draw(
                painter,
                &bare,
                SEARCH_ID,
                field_rect,
                self.search_focused,
                Some(&placeholder),
            )?;
            self.register(SEARCH_ID, search, 0);
            if has_clear {
                let clear = Rect::new(
                    search.x + search.w - 27.0,
                    search.y + (search.h - 22.0) / 2.0,
                    22.0,
                    22.0,
                );
                let hover = self.is_hovered(clear);
                if hover {
                    painter.rounded_rect(clear, 11.0, theme.glass_hover)?;
                }
                painter.icon(
                    ICON_CLOSE,
                    clear,
                    9.5,
                    if hover { theme.text } else { theme.muted },
                    Align::Center,
                )?;
                self.register(SEARCH_CLEAR_ID, clear, 0);
            }
        }

        let content_h = (height - CONTENT_TOP - PAD).max(0.0);
        if content_h <= 20.0 {
            return Ok(());
        }

        // Categorias como filtros laterales con icono, nombre y conteo.
        let sidebar_w = SIDEBAR_W.min((width - PAD * 2.0 - 160.0).max(0.0));
        let sidebar = Rect::new(PAD, CONTENT_TOP, sidebar_w, content_h);
        self.sidebar_rect = sidebar;
        if sidebar.w > 60.0 {
            let mut items: Vec<(Option<Category>, String, usize)> =
                Vec::with_capacity(self.categories_present.len() + 1);
            items.push((None, i18n::t("tools.panel.all"), self.descriptors.len()));
            for category in &self.categories_present {
                let count = self
                    .descriptors
                    .iter()
                    .filter(|descriptor| descriptor.categories.contains(category))
                    .count();
                items.push((Some(*category), i18n::t(category.key()), count));
            }
            for (index, (category, label, count)) in items.iter().enumerate() {
                let y = sidebar.y + index as f32 * SIDEBAR_ITEM_H;
                if y + SIDEBAR_ITEM_H > sidebar.y + sidebar.h + 0.5 {
                    break;
                }
                let rect = Rect::new(sidebar.x, y, sidebar.w, SIDEBAR_ITEM_H);
                let active = *category == self.category_filter;
                let hover = self.is_hovered(rect);
                let accent =
                    category.map_or(theme.accent, |item| category_accent(item, theme.is_light));
                if active {
                    let fill = if category.is_some() {
                        accent.with_alpha(40)
                    } else {
                        theme.accent_soft
                    };
                    painter.rounded_rect(rect, 8.0, fill)?;
                } else if hover {
                    painter.rounded_rect(rect, 8.0, theme.glass)?;
                }
                let weight = if active { 600 } else { 500 };
                painter.icon(
                    category.map_or(ICON_ALL, category_icon),
                    Rect::new(rect.x + 8.0, rect.y, 14.0, rect.h),
                    12.5,
                    if active || hover {
                        accent
                    } else {
                        accent.with_alpha(150)
                    },
                    Align::Left,
                )?;
                let label_w = (rect.w - 54.0).max(0.0);
                let fitted = fit_text(painter, label, 11.5, weight, label_w);
                let color = if active || hover {
                    theme.text
                } else {
                    theme.muted
                };
                painter.text(
                    &fitted,
                    Rect::new(rect.x + 28.0, rect.y, label_w, rect.h),
                    TextStyle::new(11.5, weight, color, Align::Left),
                )?;
                painter.text(
                    &count.to_string(),
                    Rect::new(rect.x + rect.w - 26.0, rect.y, 18.0, rect.h),
                    TextStyle::new(10.0, 500, theme.muted_faint, Align::Right),
                )?;
                self.register(CHIP_ID, rect, index as u64);
            }
        }

        // Cuadricula de tarjetas.
        let grid_x = sidebar.x + sidebar.w + SIDEBAR_GAP;
        let grid = Rect::new(
            grid_x,
            CONTENT_TOP,
            (width - grid_x - PAD).max(0.0),
            content_h,
        );
        self.grid_rect = grid;
        if grid.w <= 40.0 {
            return Ok(());
        }
        let cards_w = (grid.w - SCROLLBAR_W).max(0.0);
        let cols = grid_columns(cards_w, CARD_MIN_W, CARD_GAP);
        let card_w = ((cards_w - CARD_GAP * (cols as f32 - 1.0)) / cols as f32).max(0.0);
        let (rows, max_scroll) = grid_metrics(self.filtered.len(), cols, CARD_H, CARD_GAP, grid.h);
        self.grid_max_scroll = max_scroll;
        self.grid_scroll = self.grid_scroll.clamp(0.0, max_scroll);

        if self.filtered.is_empty() {
            return self.draw_empty_catalog(painter, theme, grid);
        }

        painter.push_clip(grid);
        let step = CARD_H + CARD_GAP;
        let first_row = (self.grid_scroll / step).floor() as usize;
        let last_row = (((self.grid_scroll + grid.h) / step).ceil() as usize).min(rows);
        for row in first_row..last_row {
            let y = grid.y + row as f32 * step - self.grid_scroll;
            if y + CARD_H < grid.y - 0.5 || y > grid.y + grid.h + 0.5 {
                continue;
            }
            for col in 0..cols {
                let Some(id) = self.filtered.get(row * cols + col).copied() else {
                    break;
                };
                let x = grid.x + col as f32 * (card_w + CARD_GAP);
                let card = Rect::new(x, y, card_w, CARD_H);
                self.draw_card(painter, theme, card, row * cols + col, id)?;
            }
        }
        painter.pop_clip();

        if max_scroll > 0.0 {
            let content_h = rows as f32 * CARD_H + rows.saturating_sub(1) as f32 * CARD_GAP;
            let track = Rect::new(grid.x + grid.w - 4.0, grid.y, 4.0, grid.h);
            painter.rounded_rect(track, 2.0, theme.glass)?;
            let thumb_h = (grid.h * grid.h / content_h).clamp(24.0_f32.min(grid.h), grid.h);
            let thumb_y = grid.y + (grid.h - thumb_h) * (self.grid_scroll / max_scroll);
            painter.rounded_rect(
                Rect::new(track.x, thumb_y, 4.0, thumb_h),
                2.0,
                theme.muted.with_alpha(110),
            )?;
        }
        Ok(())
    }

    fn draw_empty_catalog(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        grid: Rect,
    ) -> Result<()> {
        let cx = grid.x + grid.w / 2.0;
        let cy = grid.y + grid.h / 2.0;
        let badge = Rect::new(cx - 22.0, (cy - 64.0).max(grid.y + 2.0), 44.0, 44.0);
        widgets::icon_badge(painter, badge, ICON_SEARCH, theme.muted, 18.0)?;
        let title = i18n::t("tools.panel.empty");
        painter.text(
            &title,
            Rect::new(grid.x, cy - 10.0, grid.w, 20.0),
            TextStyle::new(13.0, 600, theme.text, Align::Center),
        )?;
        let hint = fit_text(
            painter,
            &i18n::t("tools.panel.empty_hint"),
            11.0,
            400,
            (grid.w - 24.0).max(0.0),
        );
        painter.text(
            &hint,
            Rect::new(grid.x, cy + 12.0, grid.w, 16.0),
            TextStyle::new(11.0, 400, theme.muted, Align::Center),
        )?;
        let label = i18n::t("tools.panel.clear_filters");
        let w = (painter.measure_text(&label, 12.0, 600) + 32.0).max(104.0);
        let rect = Rect::new(cx - w / 2.0, cy + 38.0, w, 30.0);
        draw_pill(painter, theme, rect, &label, false, self.is_hovered(rect))?;
        self.register(FILTERS_CLEAR_ID, rect, 0);
        Ok(())
    }

    fn draw_card(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        card: Rect,
        index: usize,
        id: &'static str,
    ) -> Result<()> {
        let Some(descriptor) = self.descriptor(id) else {
            return Ok(());
        };
        let accent = descriptor_accent(&descriptor, theme.is_light);
        let hover = self.is_hovered(card);
        painter.rounded_rect(
            card,
            12.0,
            if hover {
                theme.glass_hover
            } else {
                theme.glass
            },
        )?;
        painter.round_rect_stroke(
            card,
            12.0,
            1.0,
            if hover {
                accent.with_alpha(110)
            } else {
                theme.border
            },
        )?;
        let badge = Rect::new(card.x + 10.0, card.y + (CARD_H - 30.0) / 2.0, 30.0, 30.0);
        draw_badge(painter, badge, descriptor_icon(&descriptor), accent, 14.0)?;
        let text_x = card.x + 48.0;
        let name_w = (card.w - 48.0 - 32.0).max(0.0);
        let name = fit_text(painter, &i18n::t(descriptor.name_key), 12.5, 600, name_w);
        painter.text(
            &name,
            Rect::new(text_x, card.y + 8.0, name_w, 18.0),
            TextStyle::new(12.5, 600, theme.text, Align::Left),
        )?;
        let desc_w = (card.w - 48.0 - 10.0).max(0.0);
        let description = fit_text(
            painter,
            &i18n::t(descriptor.description_key),
            10.5,
            400,
            desc_w,
        );
        painter.text(
            &description,
            Rect::new(text_x, card.y + 27.0, desc_w, 14.0),
            TextStyle::new(10.5, 400, theme.muted, Align::Left),
        )?;
        // Estrella de favorito en la esquina; se registra despues de la tarjeta para ganar el clic.
        let star = Rect::new(card.x + card.w - 30.0, card.y + 7.0, 24.0, 24.0);
        let favorite = self.is_favorite(id);
        let star_hover = self.is_hovered(star);
        if star_hover {
            painter.rounded_rect(star, 7.0, theme.glass_hover)?;
        }
        painter.icon(
            if favorite {
                ICON_STAR_FILLED
            } else {
                ICON_STAR
            },
            star,
            12.5,
            if favorite {
                accent
            } else if star_hover {
                theme.text
            } else {
                theme.muted_faint
            },
            Align::Center,
        )?;
        self.register(ITEM_ID, card, index as u64);
        self.register(FAV_ID, star, index as u64);
        Ok(())
    }

    /// Herramienta abierta: cabecera con volver, ficha, nombre, descripcion y estrella;
    /// cuerpo con formulario, ejecucion o resultado; pie con acciones fijas.
    fn draw_tool(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Result<()> {
        let Some(descriptor) = self.selected_descriptor() else {
            self.back_to_catalog();
            return Ok(());
        };
        let field_theme = glass_field_theme(theme);
        if self.form.is_none() {
            self.form = Some(FormState::new(&descriptor));
        }
        let favorite = self.is_favorite(descriptor.id);
        let accent = descriptor_accent(&descriptor, theme.is_light);

        // Boton "Volver" al catalogo.
        let back_label = i18n::t("tools.panel.back");
        let back_w = (painter.measure_text(&back_label, 12.0, 600) + 38.0).max(74.0);
        let back = Rect::new(PAD, HEADER_Y, back_w, 32.0);
        let back_hover = self.is_hovered(back);
        painter.rounded_rect(
            back,
            16.0,
            if back_hover {
                theme.glass_hover
            } else {
                theme.glass_strong
            },
        )?;
        painter.round_rect_stroke(back, 16.0, 1.0, theme.border)?;
        painter.icon(
            ICON_BACK,
            Rect::new(back.x + 9.0, back.y, 12.0, back.h),
            11.0,
            if back_hover { theme.text } else { theme.muted },
            Align::Left,
        )?;
        painter.text(
            &back_label,
            Rect::new(back.x + 24.0, back.y, (back.w - 32.0).max(0.0), back.h),
            TextStyle::new(12.0, 600, theme.text, Align::Left),
        )?;
        self.register(BACK_ID, back, 0);

        // Ficha, nombre, descripcion y estrella de favorito.
        let star = Rect::new((width - PAD - 32.0).max(0.0), HEADER_Y + 1.0, 32.0, 32.0);
        let badge = Rect::new(back.x + back.w + 10.0, HEADER_Y - 2.0, 36.0, 36.0);
        let text_x = badge.x + badge.w + 10.0;
        let text_w = (star.x - 10.0 - text_x).max(0.0);
        draw_badge(painter, badge, descriptor_icon(&descriptor), accent, 16.0)?;
        let name = fit_text(painter, &i18n::t(descriptor.name_key), 17.0, 700, text_w);
        painter.text(
            &name,
            Rect::new(text_x, HEADER_Y - 1.0, text_w, 22.0),
            TextStyle::new(17.0, 700, theme.text, Align::Left),
        )?;
        let description = fit_text(
            painter,
            &i18n::t(descriptor.description_key),
            11.5,
            400,
            text_w,
        );
        painter.text(
            &description,
            Rect::new(text_x, HEADER_Y + 19.0, text_w, 15.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Left),
        )?;
        let star_hover = self.is_hovered(star);
        if favorite {
            painter.rounded_rect(star, 10.0, accent.with_alpha(38))?;
            painter.round_rect_stroke(star, 10.0, 1.0, accent.with_alpha(110))?;
        } else {
            painter.rounded_rect(
                star,
                10.0,
                if star_hover {
                    theme.glass_hover
                } else {
                    theme.glass_strong
                },
            )?;
            painter.round_rect_stroke(star, 10.0, 1.0, theme.border)?;
        }
        painter.icon(
            if favorite {
                ICON_STAR_FILLED
            } else {
                ICON_STAR
            },
            star,
            14.0,
            if favorite {
                accent
            } else if star_hover {
                theme.text
            } else {
                theme.muted
            },
            Align::Center,
        )?;
        self.register(FAV_ID, star, 0);

        painter.hline(
            PAD,
            CONTENT_TOP - 8.0,
            (width - PAD * 2.0).max(0.0),
            1.0,
            theme.line,
        )?;

        let footer_y = (height - PAD - FOOTER_H).max(0.0);
        let card = Rect::new(
            PAD,
            CONTENT_TOP,
            (width - PAD * 2.0).max(0.0),
            (footer_y - 8.0 - CONTENT_TOP).max(0.0),
        );
        if card.w <= 40.0 || card.h <= 24.0 {
            return Ok(());
        }

        let running =
            matches!(&self.status, RunStatus::Running { tool_id, .. } if *tool_id == descriptor.id);
        let result = match &self.status {
            RunStatus::Done { tool_id, result } if *tool_id == descriptor.id => {
                Some(result.clone())
            }
            _ => None,
        };

        if running {
            let (fraction, message) = match &self.status {
                RunStatus::Running {
                    fraction, message, ..
                } => (*fraction, message.clone()),
                _ => (None, None),
            };
            self.draw_running(painter, theme, card, fraction, message.as_deref())?;
            draw_card_accent(painter, card, accent)?;
            if self.cancel_supported {
                let label = i18n::t("common.cancel");
                let w = (painter.measure_text(&label, 12.5, 600) + 36.0).max(96.0);
                let rect = Rect::new((width - PAD - w).max(PAD), footer_y, w, FOOTER_H);
                self.draw_footer_button(painter, theme, CANCEL_ID, rect, &label, false)?;
            }
        } else if let Some(result) = result {
            self.draw_result(painter, theme, card, &result, accent)?;
            let clear_label = i18n::t("tools.panel.clear");
            let edit_label = i18n::t("tools.panel.edit");
            let clear_w = (painter.measure_text(&clear_label, 12.5, 600) + 34.0).max(88.0);
            let edit_w = (painter.measure_text(&edit_label, 12.5, 600) + 34.0).max(88.0);
            let clear_rect = Rect::new(PAD, footer_y, clear_w, FOOTER_H);
            let edit_rect = Rect::new((width - PAD - edit_w).max(PAD), footer_y, edit_w, FOOTER_H);
            self.draw_footer_button(painter, theme, CLEAR_ID, clear_rect, &clear_label, false)?;
            self.draw_footer_button(painter, theme, EDIT_ID, edit_rect, &edit_label, false)?;
        } else {
            widgets::glass_card(painter, theme, card, 16.0, None)?;
            draw_card_accent(painter, card, accent)?;
            let inner = Rect::new(
                card.x + 12.0,
                card.y + 8.0,
                (card.w - 24.0).max(0.0),
                (card.h - 16.0).max(0.0),
            );
            self.form_area = inner;
            if descriptor.fields.is_empty() {
                // Herramientas sin campos (overlays, acciones directas): descripcion completa
                // envuelta para que se entienda como usarlas, no solo un aviso generico.
                let description = i18n::t(descriptor.description_key);
                let hint = i18n::t("tools.panel.no_fields");
                draw_no_fields(
                    painter,
                    theme,
                    inner,
                    descriptor_icon(&descriptor),
                    accent,
                    &description,
                    &hint,
                )?;
            } else if let Some(form) = &mut self.form {
                form.draw(painter, &field_theme, &descriptor, inner, &|key| {
                    i18n::t(key)
                })?;
            }
            let clear_label = i18n::t("tools.panel.clear");
            let execute_label = i18n::t("tools.panel.execute");
            let clear_w = (painter.measure_text(&clear_label, 12.5, 600) + 34.0).max(88.0);
            let execute_w = (painter.measure_text(&execute_label, 12.5, 600) + 38.0).max(104.0);
            let clear_rect = Rect::new(PAD, footer_y, clear_w, FOOTER_H);
            let execute_rect = Rect::new(
                (width - PAD - execute_w).max(PAD),
                footer_y,
                execute_w,
                FOOTER_H,
            );
            self.draw_footer_button(painter, theme, CLEAR_ID, clear_rect, &clear_label, false)?;
            // Pista tenue de arrastrar y soltar entre los botones del pie cuando la
            // herramienta acepta contenido de texto y el campo de contenido esta vacio.
            let drop_hint = i18n::t("ui.form.drop_hint");
            let empty_content = content_field(&descriptor).is_some_and(|field| {
                self.form
                    .as_ref()
                    .and_then(|form| form.value(field.key))
                    .is_none_or(|value| value.is_empty())
            });
            let hint_left = clear_rect.x + clear_rect.w + 8.0;
            let hint_w = (execute_rect.x - 8.0 - hint_left).max(0.0);
            if drop_hint != "ui.form.drop_hint" && empty_content && hint_w > 60.0 {
                let hint = fit_text(painter, &drop_hint, 11.0, 500, hint_w);
                painter.text(
                    &hint,
                    Rect::new(hint_left, footer_y, hint_w, FOOTER_H),
                    TextStyle::new(11.0, 500, theme.muted_faint, Align::Center),
                )?;
            }
            self.draw_footer_button(
                painter,
                theme,
                EXECUTE_ID,
                execute_rect,
                &execute_label,
                true,
            )?;
        }
        Ok(())
    }

    fn draw_running(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        card: Rect,
        fraction: Option<f32>,
        message: Option<&str>,
    ) -> Result<()> {
        widgets::glass_card(painter, theme, card, 16.0, None)?;
        let pad = 22.0;
        let inner_w = (card.w - pad * 2.0).max(0.0);
        if inner_w <= 0.0 {
            return Ok(());
        }
        let top = card.y + (card.h / 2.0 - 56.0).max(12.0);
        let label = i18n::t("tools.panel.running");
        painter.text(
            &label,
            Rect::new(card.x + pad, top, inner_w, 24.0),
            TextStyle::new(15.0, 600, theme.text, Align::Left),
        )?;
        if let Some(message) = message.filter(|text| !text.is_empty()) {
            let message = fit_text(painter, message, 12.0, 400, inner_w);
            painter.text(
                &message,
                Rect::new(card.x + pad, top + 26.0, inner_w, 18.0),
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
        }
        let bar = Rect::new(card.x + pad, top + 56.0, inner_w.min(440.0), 8.0);
        widgets::progress(painter, theme, bar, fraction, self.phase)?;
        if let Some(value) = fraction {
            let pct = format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as i32);
            painter.text(
                &pct,
                Rect::new(card.x + pad, top + 70.0, inner_w, 16.0),
                TextStyle::new(11.5, 600, theme.muted, Align::Right),
            )?;
        }
        Ok(())
    }

    fn draw_result(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        card: Rect,
        result: &std::result::Result<ToolOutput, String>,
        accent: Rgba,
    ) -> Result<()> {
        widgets::glass_card(painter, theme, card, 16.0, None)?;
        let field_theme = glass_field_theme(theme);
        let is_error = result.is_err();
        let accent = if is_error { theme.danger } else { accent };
        draw_card_accent(painter, card, accent)?;
        let heading = i18n::t(if is_error {
            "tools.panel.error"
        } else {
            "tools.panel.result"
        });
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
        let has_text = text.as_deref().is_some_and(|value| !value.is_empty());

        let badge = Rect::new(card.x + 12.0, card.y + 11.0, 24.0, 24.0);
        draw_badge(
            painter,
            badge,
            if is_error { ICON_ERROR } else { ICON_CHECK },
            accent,
            12.0,
        )?;

        // Acciones del resultado: Copiar (primaria) y Guardar como (secundaria). Un error
        // se muestra en la caja de texto, pero no se copia ni se guarda.
        let mut buttons_left = card.x + card.w - 12.0;
        if has_text && !is_error {
            let save_label = i18n::t("tools.panel.save");
            let copy_label = i18n::t("tools.panel.copy");
            let save_w = (painter.measure_text(&save_label, 11.5, 600) + 26.0).max(100.0);
            let copy_w = (painter.measure_text(&copy_label, 11.5, 600) + 26.0).max(72.0);
            let save = Rect::new(buttons_left - save_w, card.y + 10.0, save_w, 26.0);
            let copy = Rect::new(save.x - 6.0 - copy_w, card.y + 10.0, copy_w, 26.0);
            buttons_left = copy.x;
            draw_pill(
                painter,
                theme,
                save,
                &save_label,
                false,
                self.is_hovered(save),
            )?;
            self.register(SAVE_ID, save, 0);
            draw_pill(
                painter,
                theme,
                copy,
                &copy_label,
                true,
                self.is_hovered(copy),
            )?;
            self.register(COPY_ID, copy, 0);
        }
        let heading_x = card.x + 44.0;
        let heading_w = (buttons_left - 8.0 - heading_x).max(0.0);
        let heading_fit = fit_text(painter, &heading, 14.0, 600, heading_w);
        painter.text(
            &heading_fit,
            Rect::new(heading_x, card.y + 10.0, heading_w, 26.0),
            TextStyle::new(
                14.0,
                600,
                if is_error { theme.danger } else { theme.text },
                Align::Left,
            ),
        )?;
        painter.hline(
            card.x + 12.0,
            card.y + 44.0,
            (card.w - 24.0).max(0.0),
            1.0,
            theme.line,
        )?;

        let body_top = card.y + 50.0;
        let body_bottom = card.y + card.h - 12.0;
        if body_top >= body_bottom {
            return Ok(());
        }

        // Enlaces a archivos y carpeta; con texto se limita a uno para dejar sitio legible.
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
        let max_shown = if has_text { 1 } else { MAX_LINKS };
        let shown = links.len().min(max_shown);
        let hidden = links.len().saturating_sub(shown);
        let links_h = if links.is_empty() {
            0.0
        } else {
            16.0 + shown as f32 * LINK_H
                + shown.saturating_sub(1) as f32 * LINK_GAP
                + if hidden > 0 { LINK_GAP + 14.0 } else { 0.0 }
        };
        let links_y = if has_text {
            (body_bottom - links_h).max(body_top)
        } else {
            body_top
        };

        // Caja de texto enmarcada con ajuste de linea, scroll y barra fina.
        self.result_max_scroll = 0.0;
        if has_text || links.is_empty() {
            let box_bottom = if links.is_empty() {
                body_bottom
            } else {
                (links_y - 6.0).max(body_top)
            };
            let box_rect = Rect::new(
                card.x + 12.0,
                body_top,
                (card.w - 24.0).max(0.0),
                (box_bottom - body_top).max(0.0),
            );
            if box_rect.h > 16.0 {
                painter.rounded_rect(box_rect, 10.0, field_theme.card)?;
                painter.round_rect_stroke(
                    box_rect,
                    10.0,
                    1.0,
                    if is_error {
                        theme.danger.with_alpha(110)
                    } else {
                        theme.line
                    },
                )?;
                let inner = Rect::new(
                    box_rect.x + 10.0,
                    box_rect.y + 7.0,
                    (box_rect.w - 20.0).max(0.0),
                    (box_rect.h - 14.0).max(0.0),
                );
                let text_rect = Rect::new(inner.x, inner.y, (inner.w - 10.0).max(0.0), inner.h);
                if let Some(text) = text.as_deref().filter(|value| !value.is_empty())
                    && text_rect.w > 8.0
                    && text_rect.h >= LINE_H
                {
                    let (lines, _truncated) =
                        wrap_lines(text, text_rect.w, MAX_WRAP_LINES, &|candidate| {
                            painter.measure_text(candidate, RESULT_FONT, 400)
                        });
                    let fits = ((text_rect.h / LINE_H).floor() as usize).clamp(1, MAX_RESULT_LINES);
                    let max_scroll = lines.len().saturating_sub(fits) as f32 * LINE_H;
                    self.result_max_scroll = max_scroll;
                    self.result_scroll = self.result_scroll.clamp(0.0, max_scroll);
                    let first = (self.result_scroll / LINE_H).floor() as usize;
                    let color = if is_error { theme.danger } else { theme.text };
                    painter.push_clip(text_rect);
                    for (offset, line) in lines.iter().skip(first).take(fits).enumerate() {
                        painter.text(
                            line,
                            Rect::new(
                                text_rect.x,
                                text_rect.y + offset as f32 * LINE_H,
                                text_rect.w,
                                LINE_H,
                            ),
                            TextStyle::new(RESULT_FONT, 400, color, Align::Left),
                        )?;
                    }
                    painter.pop_clip();
                    if max_scroll > 0.0 {
                        let track_h = fits as f32 * LINE_H;
                        let content_h = lines.len() as f32 * LINE_H;
                        let thumb =
                            (track_h * track_h / content_h).clamp(24.0_f32.min(track_h), track_h);
                        let y = text_rect.y + (track_h - thumb) * (self.result_scroll / max_scroll);
                        let scroll_x = (text_rect.x + text_rect.w + 4.0).min(card.x + card.w - 8.0);
                        painter.rounded_rect(
                            Rect::new(scroll_x, y, 3.5, thumb),
                            1.75,
                            theme.muted.with_alpha(110),
                        )?;
                    }
                } else if !has_text && links.is_empty() {
                    let hint = i18n::t("tools.panel.no_result");
                    let hint = fit_text(painter, &hint, 12.0, 500, (inner.w - 12.0).max(0.0));
                    painter.text(
                        &hint,
                        Rect::new(inner.x, inner.y, (inner.w - 12.0).max(0.0), 20.0),
                        TextStyle::new(12.0, 500, theme.muted, Align::Left),
                    )?;
                }
            }
        }

        if !links.is_empty() && links_h > 0.0 {
            let label = if files.is_empty() && folder.is_some() {
                i18n::t("tools.panel.folder")
            } else {
                i18n::t("tools.panel.files")
            };
            painter.text(
                &label,
                Rect::new(card.x + 14.0, links_y, (card.w - 28.0).max(0.0), 14.0),
                TextStyle::new(10.5, 600, theme.muted, Align::Left),
            )?;
            let mut y = links_y + 16.0;
            for (id, glyph, target) in links.into_iter().take(shown) {
                let row = Rect::new(card.x + 12.0, y, (card.w - 24.0).max(0.0), LINK_H);
                let hover = self.is_hovered(row);
                painter.rounded_rect(
                    row,
                    7.0,
                    if hover {
                        theme.glass_hover
                    } else {
                        theme.glass
                    },
                )?;
                painter.round_rect_stroke(
                    row,
                    7.0,
                    1.0,
                    if hover {
                        theme.text.with_alpha(52)
                    } else {
                        theme.border
                    },
                )?;
                painter.icon(
                    glyph,
                    Rect::new(row.x + 8.0, row.y, 14.0, row.h),
                    12.0,
                    accent,
                    Align::Left,
                )?;
                let path_w = (row.w - 32.0).max(0.0);
                let fitted = fit_text(painter, &target, 11.5, 500, path_w);
                painter.text(
                    &fitted,
                    Rect::new(row.x + 26.0, row.y, path_w, row.h),
                    TextStyle::new(11.5, 500, theme.text, Align::Left),
                )?;
                let extra = self.link_targets.len() as u64;
                self.link_targets.push(target);
                self.register(id, row, extra);
                y += LINK_H + LINK_GAP;
            }
            if hidden > 0 {
                painter.text(
                    &format!("+{hidden}"),
                    Rect::new(card.x + 14.0, y, (card.w - 28.0).max(0.0), 14.0),
                    TextStyle::new(10.5, 500, theme.muted_faint, Align::Left),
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
        self.pointer_seen = true;
        let hit = self
            .regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied();
        if let Some(region) = hit {
            match region.id {
                SEARCH_ID => {
                    self.search_focused = true;
                    if let Some(form) = &mut self.form {
                        form.click(-1000.0, -1000.0);
                    }
                }
                SEARCH_CLEAR_ID => {
                    self.search.edit.set_text("");
                    self.search_focused = true;
                    self.grid_scroll = 0.0;
                    self.refresh_filtered();
                }
                CHIP_ID => {
                    let index = region.extra as usize;
                    self.category_filter = if index == 0 {
                        None
                    } else {
                        self.categories_present.get(index - 1).copied()
                    };
                    self.grid_scroll = 0.0;
                    self.refresh_filtered();
                }
                ITEM_ID => {
                    if let Some(id) = self.filtered.get(region.extra as usize).copied() {
                        self.open_tool(id);
                    }
                }
                FAV_ID => {
                    let id = match self.selected_id {
                        Some(id) => Some(id),
                        None => self.filtered.get(region.extra as usize).copied(),
                    };
                    if let Some(id) = id {
                        self.toggle_favorite(id);
                    }
                }
                FILTERS_CLEAR_ID => {
                    self.search.edit.set_text("");
                    self.category_filter = None;
                    self.grid_scroll = 0.0;
                    self.refresh_filtered();
                }
                BACK_ID => self.back_to_catalog(),
                EXECUTE_ID => self.execute_selected(),
                CANCEL_ID => {
                    if self.cancel_supported && self.is_running_view() {
                        self.cancel_requested = true;
                    }
                }
                CLEAR_ID => {
                    if let Some(descriptor) = self.selected_descriptor()
                        && let Some(form) = &mut self.form
                    {
                        form.reset(&descriptor);
                    }
                    self.status = RunStatus::Idle;
                    self.result_scroll = 0.0;
                    self.result_max_scroll = 0.0;
                }
                EDIT_ID => {
                    if self.is_result_view() {
                        self.status = RunStatus::Idle;
                        self.result_scroll = 0.0;
                        self.result_max_scroll = 0.0;
                    }
                }
                COPY_ID => {
                    if self.is_result_view()
                        && let Some(text) = self.result_text()
                    {
                        return Some(ToolsAction::Copy(text));
                    }
                }
                SAVE_ID => {
                    if self.is_result_view() {
                        self.save_result();
                    }
                }
                FILE_ID | FOLDER_ID => {
                    if let Some(target) = self.link_targets.get(region.extra as usize) {
                        return Some(ToolsAction::Open(target.clone()));
                    }
                }
                _ => {}
            }
            return None;
        }

        // Formulario.
        if self.selected_id.is_some()
            && !self.is_result_view()
            && !self.is_running_view()
            && self.form_area.contains(x, y)
        {
            self.search_focused = false;
            let action = self.form.as_mut().and_then(|form| form.click(x, y));
            match action {
                Some(FormAction::PickPath { field, kind }) => self.pick_path(field, kind),
                Some(FormAction::ClearField { field }) => {
                    // El × del campo de ruta: se limpia el valor y la proxima vista lo repinta.
                    if let Some(form) = &mut self.form {
                        form.set_value(field, "");
                    }
                }
                _ => {}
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

    fn catalog_key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if !self.search_focused {
            return false;
        }
        if vk == 0x1B {
            // Escape limpia la busqueda o suelta el foco sin cerrar la isla.
            if self.search.edit.is_empty() {
                self.search_focused = false;
            } else {
                self.search.edit.set_text("");
                self.grid_scroll = 0.0;
                self.refresh_filtered();
            }
            return true;
        }
        if vk == 0x0D && !ctrl {
            // Enter abre la primera coincidencia.
            if let Some(id) = self.filtered.first().copied() {
                self.open_tool(id);
            }
            return true;
        }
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
            self.grid_scroll = 0.0;
            self.refresh_filtered();
        }
        changed
    }

    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if self.selected_id.is_none() {
            return self.catalog_key(vk, ctrl, shift);
        }
        if self.is_result_view() {
            let step = match vk {
                0x26 => -LINE_H,
                0x28 => LINE_H,
                0x21 => -LINE_H * 4.0,
                0x22 => LINE_H * 4.0,
                0x1B => {
                    self.status = RunStatus::Idle;
                    self.result_scroll = 0.0;
                    self.result_max_scroll = 0.0;
                    return true;
                }
                _ => return false,
            };
            let next = (self.result_scroll + step).clamp(0.0, self.result_max_scroll);
            let changed = (next - self.result_scroll).abs() > f32::EPSILON;
            self.result_scroll = next;
            return changed;
        }
        if self.is_running_view() {
            return false;
        }
        let Some(descriptor) = self.selected_descriptor() else {
            return false;
        };
        let Some(form) = &mut self.form else {
            return false;
        };
        if form.key(vk, ctrl, shift) {
            return true;
        }
        let focused = form.focused();
        if vk == 0x1B && focused.is_none() {
            self.back_to_catalog();
            return true;
        }
        if vk == 0x0D && !ctrl && form_focused_can_submit(&descriptor, focused) {
            self.execute_selected();
            return true;
        }
        false
    }

    pub fn char_input(&mut self, ch: char) -> bool {
        if self.search_focused && self.selected_id.is_none() {
            let changed = self.search.edit.insert_char(ch);
            if changed {
                self.grid_scroll = 0.0;
                self.refresh_filtered();
            }
            return changed;
        }
        if self.is_result_view() || self.is_running_view() {
            return false;
        }
        self.form.as_mut().is_some_and(|form| form.char_input(ch))
    }

    pub fn wheel(&mut self, delta: i32) -> bool {
        let (px, py) = self.pointer;
        if self.selected_id.is_none() {
            if self.sidebar_rect.contains(px, py) {
                return false;
            }
            return self.scroll_catalog(delta);
        }
        if self.is_result_view() {
            let step = delta as f32 / 120.0 * LINE_H * 3.0;
            let next = (self.result_scroll - step).clamp(0.0, self.result_max_scroll);
            let changed = (next - self.result_scroll).abs() > f32::EPSILON;
            self.result_scroll = next;
            return changed;
        }
        if self.is_running_view() {
            return false;
        }
        if self.form_area.h > 0.0
            && let Some(form) = &mut self.form
        {
            return form.wheel(delta, self.form_area.h);
        }
        false
    }

    fn scroll_catalog(&mut self, delta: i32) -> bool {
        let step = delta as f32 / 120.0 * (CARD_H + CARD_GAP);
        let next = (self.grid_scroll - step).clamp(0.0, self.grid_max_scroll);
        let changed = (next - self.grid_scroll).abs() > f32::EPSILON;
        self.grid_scroll = next;
        changed
    }

    pub fn paste(&mut self, text: &str) -> bool {
        if self.search_focused && self.selected_id.is_none() {
            let changed = self.search.edit.paste(text);
            if changed {
                self.grid_scroll = 0.0;
                self.refresh_filtered();
            }
            return changed;
        }
        if self.is_result_view() || self.is_running_view() {
            return false;
        }
        self.form.as_mut().is_some_and(|form| form.paste(text))
    }

    pub fn copy(&self) -> Option<String> {
        if self.is_result_view() {
            return self.result_text();
        }
        if self.search_focused && self.selected_id.is_none() {
            return self.search.edit.copy();
        }
        self.form.as_ref().and_then(|form| form.copy())
    }
}

/// Orden y filtro del catalogo: favoritos, recientes y el resto; filtra por categoria y
/// por texto en nombre traducido, descripcion o id.
fn filter_catalog(
    descriptors: &[ToolDescriptor],
    favorites: &[String],
    recent: &[String],
    query: &str,
    category: Option<Category>,
    translate: &dyn Fn(&str) -> String,
) -> Vec<&'static str> {
    let mut order: Vec<&'static str> = Vec::new();
    for id in favorites.iter().chain(recent.iter()) {
        if let Some(descriptor) = descriptors.iter().find(|item| item.id == id.as_str())
            && !order.contains(&descriptor.id)
        {
            order.push(descriptor.id);
        }
    }
    for descriptor in descriptors {
        if !order.contains(&descriptor.id) {
            order.push(descriptor.id);
        }
    }
    let query = query.trim().to_lowercase();
    order
        .into_iter()
        .filter(|id| {
            let Some(descriptor) = descriptors.iter().find(|item| item.id == *id) else {
                return false;
            };
            if let Some(wanted) = category
                && !descriptor.categories.contains(&wanted)
            {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            translate(descriptor.name_key)
                .to_lowercase()
                .contains(&query)
                || translate(descriptor.description_key)
                    .to_lowercase()
                    .contains(&query)
                || descriptor.id.to_lowercase().contains(&query)
        })
        .collect()
}

/// Columnas de la cuadricula segun el ancho disponible (1 a 4).
fn grid_columns(width: f32, min_card: f32, gap: f32) -> usize {
    if width <= 0.0 || min_card <= 0.0 || gap < 0.0 {
        return 1;
    }
    (((width + gap) / (min_card + gap)).floor() as usize).clamp(1, 4)
}

/// Filas y desplazamiento maximo de la cuadricula.
fn grid_metrics(count: usize, cols: usize, card_h: f32, gap: f32, view_h: f32) -> (usize, f32) {
    let cols = cols.max(1);
    let rows = count.div_ceil(cols);
    if rows == 0 {
        return (0, 0.0);
    }
    let content = rows as f32 * card_h + rows.saturating_sub(1) as f32 * gap;
    let max_scroll = (content - view_h.max(0.0)).max(0.0);
    (rows, max_scroll)
}

/// Prefijo mas largo de `word` que cabe en `width` (al menos un caracter).
fn split_to_width<'a>(
    word: &'a str,
    width: f32,
    measure: &dyn Fn(&str) -> f32,
) -> (&'a str, &'a str) {
    let mut cut = 0usize;
    for (index, ch) in word.char_indices() {
        let end = index + ch.len_utf8();
        if measure(&word[..end]) <= width {
            cut = end;
        } else {
            break;
        }
    }
    if cut == 0 {
        cut = word.chars().next().map_or(0, char::len_utf8);
    }
    word.split_at(cut)
}

/// Ajusta `text` a `width` en lineas visuales; corta palabras largas y respeta lineas
/// vacias. Devuelve las lineas y si se omitio el resto por superar `max_lines`.
fn wrap_lines(
    text: &str,
    width: f32,
    max_lines: usize,
    measure: &dyn Fn(&str) -> f32,
) -> (Vec<String>, bool) {
    let mut out: Vec<String> = Vec::new();
    if width <= 0.0 || max_lines == 0 {
        return (out, !text.is_empty());
    }
    for raw in text.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut current = String::new();
        for word in line.split(' ') {
            let mut rest = word;
            loop {
                let candidate = if current.is_empty() {
                    rest.to_string()
                } else {
                    format!("{current} {rest}")
                };
                if measure(&candidate) <= width {
                    current = candidate;
                    break;
                }
                if !current.is_empty() {
                    if out.len() >= max_lines {
                        return (out, true);
                    }
                    out.push(std::mem::take(&mut current));
                    continue;
                }
                let (head, tail) = split_to_width(rest, width, measure);
                if out.len() >= max_lines {
                    return (out, true);
                }
                out.push(head.to_string());
                if tail.is_empty() {
                    break;
                }
                rest = tail;
            }
        }
        if !current.is_empty() {
            if out.len() >= max_lines {
                return (out, true);
            }
            out.push(current);
        } else if line.is_empty() {
            if out.len() >= max_lines {
                return (out, true);
            }
            out.push(String::new());
        }
    }
    (out, false)
}

fn category_icon(category: Category) -> &'static str {
    match category {
        Category::Text => ICON_TEXT,
        Category::Dev => ICON_CODE,
        Category::Calc => ICON_CALC,
        Category::Files => ICON_FOLDER,
        Category::Image => ICON_IMAGE,
        Category::Audio => ICON_AUDIO,
        Category::Video => ICON_VIDEO,
        Category::Pdf => ICON_FILE,
        Category::Network => ICON_GLOBE,
        Category::Misc => ICON_MISC,
    }
}

/// Icono de la primera categoria de la herramienta (o la ficha generica).
fn descriptor_icon(descriptor: &ToolDescriptor) -> &'static str {
    descriptor
        .categories
        .first()
        .map_or(ICON_TOOLS, |category| category_icon(*category))
}

/// Color base de una categoria en tema oscuro.
fn category_color(category: Category) -> Rgba {
    CATEGORY_PALETTE
        .iter()
        .find(|(item, _)| *item == category)
        .map_or(Rgba(0xCB, 0xD5, 0xE1, 255), |(_, color)| *color)
}

/// Tinta legible del color: en tema claro lo oscurece ~62 % (conserva el 38 %) y lo deja
/// opaco; en tema oscuro devuelve el color tal cual.
fn ink(color: Rgba, is_light: bool) -> Rgba {
    if is_light {
        Rgba(
            (u16::from(color.0) * 38 / 100) as u8,
            (u16::from(color.1) * 38 / 100) as u8,
            (u16::from(color.2) * 38 / 100) as u8,
            255,
        )
    } else {
        color.with_alpha(255)
    }
}

/// Escala la luminosidad de un color en `percent` % (85, 100 o 115).
fn shade(color: Rgba, percent: u16) -> Rgba {
    let channel = |value: u8| ((u16::from(value) * percent / 100).min(255)) as u8;
    Rgba(
        channel(color.0),
        channel(color.1),
        channel(color.2),
        color.3,
    )
}

/// Hash FNV-1a de 32 bits del id de la herramienta.
fn id_hash(id: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in id.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

/// Variante de luminosidad (0..3) derivada del id: da matiz propio dentro de la categoria.
fn tool_variant(id: &str) -> usize {
    (id_hash(id) % VARIANT_PERCENTS.len() as u32) as usize
}

/// Acento de una categoria ya adaptado al tema.
fn category_accent(category: Category, is_light: bool) -> Rgba {
    ink(category_color(category), is_light)
}

/// Acento de una herramienta: color de su primera categoria con la variante de luminosidad
/// que le toca por id (85/100/115 %) y oscurecido en tema claro.
fn descriptor_accent(descriptor: &ToolDescriptor, is_light: bool) -> Rgba {
    let category = descriptor
        .categories
        .first()
        .copied()
        .unwrap_or(Category::Misc);
    let base = shade(
        category_color(category),
        VARIANT_PERCENTS[tool_variant(descriptor.id)],
    );
    ink(base, is_light)
}

/// Ficha de icono con identidad: fondo del color al 20 %, borde al 35 %, radio 10-11 e
/// icono centrado en el color.
fn draw_badge(
    painter: &mut Painter<'_>,
    rect: Rect,
    glyph: &str,
    color: Rgba,
    glyph_size: f32,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let side = rect.w.min(rect.h);
    let radius = (side * 0.35).clamp(10.0, 11.0).min(side / 2.0);
    painter.rounded_rect(rect, radius, color.with_alpha(BADGE_FILL_ALPHA))?;
    painter.round_rect_stroke(rect, radius, 1.0, color.with_alpha(BADGE_BORDER_ALPHA))?;
    painter.icon(glyph, rect, glyph_size, color, Align::Center)
}

/// Acento pequeno de tarjeta: barra vertical de 3 DIP pegada al borde izquierdo.
fn draw_card_accent(painter: &mut Painter<'_>, card: Rect, accent: Rgba) -> Result<()> {
    let bar = Rect::new(card.x, card.y + 16.0, 3.0, (card.h - 32.0).max(0.0));
    if bar.h >= 8.0 {
        painter.rounded_rect(bar, 1.5, accent.with_alpha(200))?;
    }
    Ok(())
}

/// Herramienta sin campos (overlays, acciones directas): ficha de su categoria y su
/// descripcion completa envuelta en lineas para que se entienda como usarla.
fn draw_no_fields(
    painter: &mut Painter<'_>,
    theme: &Theme,
    inner: Rect,
    glyph: &str,
    accent: Rgba,
    description: &str,
    hint: &str,
) -> Result<()> {
    let line_h = 18.0;
    let badge_side = 40.0_f32.min((inner.h - 30.0).max(0.0));
    let text_w = (inner.w - 40.0).max(0.0);
    let max_lines = ((inner.h - badge_side - 26.0 - 28.0) / line_h)
        .floor()
        .max(0.0) as usize;
    let (mut lines, truncated) = if text_w > 8.0 && max_lines > 0 {
        wrap_lines(description, text_w, max_lines, &|candidate| {
            painter.measure_text(candidate, 12.5, 500)
        })
    } else {
        (Vec::new(), false)
    };
    if truncated && let Some(last) = lines.last_mut() {
        last.push('…');
    }
    let lines_h = lines.len() as f32 * line_h;
    let gap = if lines.is_empty() { 0.0 } else { 8.0 };
    let block_h = badge_side + 10.0 + lines_h + gap + 18.0;
    let top = inner.y + ((inner.h - block_h) / 2.0).max(4.0);
    if badge_side >= 8.0 {
        let badge = Rect::new(
            inner.x + (inner.w - badge_side) / 2.0,
            top,
            badge_side,
            badge_side,
        );
        draw_badge(
            painter,
            badge,
            glyph,
            accent,
            (badge_side * 0.45).clamp(10.0, 18.0),
        )?;
    }
    let mut y = top + badge_side + 10.0;
    for line in &lines {
        painter.text(
            line,
            Rect::new(inner.x + 20.0, y, text_w, line_h),
            TextStyle::new(12.5, 500, theme.muted, Align::Center),
        )?;
        y += line_h;
    }
    if !lines.is_empty() {
        y += gap;
    }
    let hint = fit_text(painter, hint, 11.5, 500, (inner.w - 24.0).max(0.0));
    painter.text(
        &hint,
        Rect::new(inner.x + 12.0, y, (inner.w - 24.0).max(0.0), 18.0),
        TextStyle::new(11.5, 500, theme.muted_faint, Align::Center),
    )?;
    Ok(())
}

/// Enter ejecuta salvo en campos multilinea (donde inserta salto de linea).
fn form_focused_can_submit(descriptor: &ToolDescriptor, focused: Option<&str>) -> bool {
    let Some(key) = focused else {
        return false;
    };
    descriptor
        .fields
        .iter()
        .any(|field| field.key == key && !matches!(field.kind, FieldKind::Multiline))
}

/// Boton en forma de pill: primario con el acento y secundario con vidrio y borde.
fn draw_pill(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    primary: bool,
    hovered: bool,
) -> Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let (fill, color) = if primary {
        (theme.accent, theme.on_accent)
    } else if hovered {
        (theme.glass_hover, theme.text)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !primary {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
    let font = if rect.h < 30.0 { 11.5 } else { 12.5 };
    painter.text(label, rect, TextStyle::new(font, 600, color, Align::Center))
}

/// Tema para campos de texto dentro de tarjetas de vidrio: relleno opaco derivado del
/// vidrio fuerte sobre la ventana para tapar el borde de foco pintado debajo.
fn glass_field_theme(theme: &Theme) -> Theme {
    let base = theme.window;
    let top = theme.glass_strong;
    let a = u32::from(top.3);
    let inv = 255 - a;
    let opaque = Rgba(
        ((u32::from(top.0) * a + u32::from(base.0) * inv) / 255) as u8,
        ((u32::from(top.1) * a + u32::from(base.1) * inv) / 255) as u8,
        ((u32::from(top.2) * a + u32::from(base.2) * inv) / 255) as u8,
        255,
    );
    let mut derived = *theme;
    derived.card = opaque;
    derived.track = theme.glass;
    derived
}

/// Tema sin caja para el campo de busqueda: la pinta el panel dentro de su propia pill,
/// asi que solo se conservan texto, placeholder y cursor.
fn bare_field_theme(theme: &Theme) -> Theme {
    let mut derived = *theme;
    derived.card = Rgba::TRANSPARENT;
    derived.line = Rgba::TRANSPARENT;
    derived.accent = Rgba::TRANSPARENT;
    derived
}

fn load_recent(path: &Path) -> Vec<String> {
    storage::load_or_recover::<Vec<String>>(path).data
}

/// Verdadero para los campos de ruta que se rellenan con la ruta soltada.
fn is_path_field(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::File(_) | FieldKind::Files(_) | FieldKind::Folder | FieldKind::SaveFile(_)
    )
}

/// Elige el campo donde cargar el contenido de un archivo soltado cuando la herramienta no
/// tiene campos de ruta: el primer `Multiline` (formateadores, conversores y herramientas
/// de texto lo usan para el contenido) o, si no hay, el primer `Text` que no sea una clave
/// auxiliar de [`AUXILIARY_TEXT_KEYS`] (por ejemplo el color de `dev.color.convert`).
/// Devuelve `None` si la herramienta tiene campos de ruta o no tiene campo de contenido.
fn content_field(descriptor: &ToolDescriptor) -> Option<ToolField> {
    if descriptor
        .fields
        .iter()
        .any(|field| is_path_field(field.kind))
    {
        return None;
    }
    if let Some(field) = descriptor
        .fields
        .iter()
        .find(|field| matches!(field.kind, FieldKind::Multiline))
    {
        return Some(*field);
    }
    descriptor.fields.iter().copied().find(|field| {
        matches!(field.kind, FieldKind::Text) && !AUXILIARY_TEXT_KEYS.contains(&field.key)
    })
}

/// Lee `path` como texto para cargarlo en un campo al soltar el archivo.
///
/// - Rechaza carpetas, archivos mayores que `max_bytes` (comprobado antes y durante la
///   lectura), archivos ilegibles y binarios (un byte NUL en los primeros
///   [`DROPPED_BINARY_PROBE`] bytes).
/// - Un BOM UTF-16 LE/BE indica texto UTF-16 y se decodifica con `from_utf16_lossy`
///   (admite archivos con NUL propios de UTF-16).
/// - El BOM UTF-8 se descarta; el resto se decodifica como UTF-8 estricto y, si falla, con
///   `from_utf8_lossy`. No se normalizan saltos de linea ni se recorta el contenido.
fn read_dropped_text(path: &str, max_bytes: u64) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return None;
    }
    let mut data = Vec::new();
    file.by_ref()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut data)
        .ok()?;
    if data.len() as u64 > max_bytes {
        return None;
    }
    if data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) {
        let little_endian = data[0] == 0xFF;
        let units: Vec<u16> = data[2..]
            .chunks_exact(2)
            .map(|pair| {
                if little_endian {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            })
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if data[..data.len().min(DROPPED_BINARY_PROBE)].contains(&0) {
        return None;
    }
    let bytes = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&data);
    Some(match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use dux_core::i18n::translate;

    fn translate_es(key: &str) -> String {
        translate("es", key)
    }

    fn temp_recent(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dux-tools-panel-{name}-{}.json",
            std::process::id()
        ))
    }

    fn panel(name: &str) -> ToolsPanel {
        let registry = ToolRegistry::with_builtin();
        ToolsPanel::new(&registry, Vec::new(), temp_recent(name), None)
    }

    #[test]
    fn catalogo_filtra_por_nombre_descripcion_id_y_categoria() {
        let registry = ToolRegistry::with_builtin();
        let descriptors = registry.descriptors();
        let total = descriptors.len();
        let all = filter_catalog(&descriptors, &[], &[], "", None, &translate_es);
        assert_eq!(all.len(), total);

        // Nombre traducido ("Contador de palabras"); otras categorias pueden mencionarla.
        let by_name = filter_catalog(&descriptors, &[], &[], "palabras", None, &translate_es);
        assert!(by_name.contains(&"text.word_count"));
        assert!(by_name.iter().all(|id| {
            let Some(descriptor) = descriptors.iter().find(|d| d.id == *id) else {
                return false;
            };
            translate_es(descriptor.name_key)
                .to_lowercase()
                .contains("palabras")
                || translate_es(descriptor.description_key)
                    .to_lowercase()
                    .contains("palabras")
                || descriptor.id.to_lowercase().contains("palabras")
        }));

        // Id ("dev.json.format" contiene "json.format").
        let by_id = filter_catalog(&descriptors, &[], &[], "json.format", None, &translate_es);
        assert_eq!(by_id, vec!["dev.json.format"]);

        // Categoria: solo herramientas de Texto, y sin resultados de Desarrollo.
        let text = filter_catalog(
            &descriptors,
            &[],
            &[],
            "",
            Some(Category::Text),
            &translate_es,
        );
        assert!(!text.is_empty());
        assert!(text.contains(&"text.uppercase"));
        assert!(!text.contains(&"dev.json.format"));

        // Sin coincidencias.
        let none = filter_catalog(&descriptors, &[], &[], "zzz-no-existe", None, &translate_es);
        assert!(none.is_empty());
    }

    #[test]
    fn favoritos_y_recientes_van_primero_sin_duplicados() {
        let registry = ToolRegistry::with_builtin();
        let descriptors = registry.descriptors();
        let favorites = vec!["text.diff".to_string(), "text.word_count".to_string()];
        let recent = vec!["text.word_count".to_string(), "text.uppercase".to_string()];
        let ordered = filter_catalog(&descriptors, &favorites, &recent, "", None, &translate_es);
        assert_eq!(ordered.len(), descriptors.len());
        assert_eq!(
            &ordered[..3],
            &["text.diff", "text.word_count", "text.uppercase"]
        );
        let mut unique = ordered.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ordered.len());
        // Filtrado por categoria: los favoritos de otra categoria no aparecen.
        let text = filter_catalog(
            &descriptors,
            &favorites,
            &recent,
            "",
            Some(Category::Calc),
            &translate_es,
        );
        assert!(!text.is_empty());
        assert!(!text.contains(&"text.diff"));
    }

    #[test]
    fn columnas_y_scroll_de_la_cuadricula() {
        assert_eq!(grid_columns(0.0, 196.0, 8.0), 1);
        assert_eq!(grid_columns(190.0, 196.0, 8.0), 1);
        assert_eq!(grid_columns(196.0, 196.0, 8.0), 1);
        assert_eq!(grid_columns(400.0, 196.0, 8.0), 2);
        // Ancho de la isla (648): cuadricula de ~470 -> dos columnas.
        assert_eq!(
            grid_columns(
                648.0 - PAD - SIDEBAR_W - SIDEBAR_GAP - PAD - SCROLLBAR_W,
                196.0,
                8.0
            ),
            2
        );
        assert_eq!(grid_columns(610.0, 196.0, 8.0), 3);

        let (rows, scroll) = grid_metrics(0, 2, 56.0, 8.0, 260.0);
        assert_eq!((rows, scroll), (0, 0.0));
        let (rows, scroll) = grid_metrics(8, 2, 56.0, 8.0, 260.0);
        assert_eq!(rows, 4);
        assert_eq!(scroll, 0.0);
        let (rows, scroll) = grid_metrics(112, 2, 56.0, 8.0, 260.0);
        assert_eq!(rows, 56);
        let content = 56.0 * 56.0 + 55.0 * 8.0;
        assert!((scroll - (content - 260.0)).abs() < 0.01);
    }

    #[test]
    fn ajuste_de_lineas_del_resultado() {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let (lines, truncated) = wrap_lines("hola mundo pruebita", 50.0, 10, &measure);
        assert_eq!(lines, vec!["hola", "mundo", "prueb", "ita"]);
        assert!(!truncated);

        let (lines, truncated) = wrap_lines("una\ndos\ntres", 100.0, 2, &measure);
        assert_eq!(lines, vec!["una", "dos"]);
        assert!(truncated);

        let (lines, truncated) = wrap_lines("", 100.0, 5, &measure);
        assert!(lines.is_empty());
        assert!(!truncated);

        let (lines, truncated) = wrap_lines("a\n\nb", 100.0, 5, &measure);
        assert_eq!(lines, vec!["a", "", "b"]);
        assert!(!truncated);

        // Cabe justo en una linea.
        let (lines, _) = wrap_lines("abcde", 50.0, 5, &measure);
        assert_eq!(lines, vec!["abcde"]);
    }

    #[test]
    fn abrir_volver_conserva_el_filtro() {
        let mut panel = panel("nav");
        assert!(panel.selected_id.is_none(), "arranca en el catalogo");
        assert_eq!(panel.filtered.len(), panel.descriptors.len());

        panel.category_filter = Some(Category::Text);
        panel.search.edit.set_text("json");
        panel.refresh_filtered();
        let _ = panel.filtered.len();
        panel.search.edit.set_text("");
        panel.refresh_filtered();
        assert!(!panel.filtered.is_empty());
        let id = panel.filtered[0];
        panel.open_tool(id);
        assert_eq!(panel.selected_id, Some(id));
        assert!(panel.form.is_some());
        assert!(!panel.is_typing());
        panel.back_to_catalog();
        assert!(panel.selected_id.is_none());
        assert!(panel.form.is_none());
        assert_eq!(panel.category_filter, Some(Category::Text));
        assert!(panel.filtered.contains(&id));
        // El catalogo sigue filtrado por la categoria elegida.
        let text_count = panel
            .descriptors
            .iter()
            .filter(|descriptor| descriptor.categories.contains(&Category::Text))
            .count();
        assert_eq!(panel.filtered.len(), text_count);
    }

    #[test]
    fn select_tool_abre_y_limpia_filtros_si_hace_falta() {
        let mut panel = panel("select");
        panel.search.edit.set_text("zzz-no-existe");
        panel.refresh_filtered();
        assert!(panel.filtered.is_empty());
        assert!(panel.select_tool("text.word_count"));
        assert_eq!(panel.selected_id, Some("text.word_count"));
        assert_eq!(panel.search.edit.text(), "");
        assert!(panel.category_filter.is_none());
        assert!(panel.filtered.contains(&"text.word_count"));
        assert!(!panel.select_tool("no.existe"));
        assert_eq!(panel.selected_id, Some("text.word_count"));
    }

    #[test]
    fn favoritos_se_reordenan_y_se_avisan() {
        let registry = ToolRegistry::with_builtin();
        let mut panel = ToolsPanel::new(
            &registry,
            vec!["text.diff".to_string()],
            temp_recent("fav"),
            None,
        );
        assert_eq!(panel.filtered[0], "text.diff");
        panel.toggle_favorite("text.uppercase");
        assert_eq!(panel.filtered[0], "text.uppercase");
        assert_eq!(panel.filtered[1], "text.diff");
        panel.toggle_favorite("text.uppercase");
        assert_eq!(panel.filtered[0], "text.diff");
        assert_eq!(
            panel.take_favorites_change(),
            Some(vec!["text.diff".to_string()])
        );
        assert!(panel.take_favorites_change().is_none());
    }

    #[test]
    fn ejecutar_y_volver_al_catalogo() {
        let mut panel = panel("run");
        panel.open_tool("text.word_count");
        panel
            .form
            .as_mut()
            .expect("formulario")
            .set_value("text", "hola mundo");
        panel.execute_selected();
        let request = panel.take_run_request().expect("peticion de ejecucion");
        assert_eq!(request.id, "text.word_count");
        assert_eq!(request.input.text("text"), "hola mundo");
        assert!(panel.is_running_view());
        assert!(panel.wants_ticks());
        panel.set_progress(Some(0.5), Some("mitad".into()));
        panel.set_result(Ok(ToolOutput::text("Palabras: 2")));
        assert!(panel.is_result_view());
        assert!(!panel.wants_ticks());
        assert_eq!(panel.result_text().as_deref(), Some("Palabras: 2"));
        assert_eq!(panel.copy(), Some("Palabras: 2".to_string()));
        // Enter en resultado no ejecuta de nuevo.
        panel.execute_selected();
        assert!(panel.is_result_view());

        panel.back_to_catalog();
        assert!(panel.selected_id.is_none());
        assert!(!panel.is_result_view());
        assert!(panel.copy().is_none());

        // Reabrir tras volver empieza limpio.
        panel.open_tool("text.word_count");
        assert!(!panel.is_result_view());
        assert_eq!(panel.result_text(), None);
    }

    #[test]
    fn cancelar_solo_se_pide_si_esta_soportado() {
        let mut panel = panel("cancel");
        panel.open_tool("text.word_count");
        panel.execute_selected();
        assert!(!panel.take_cancel_request());
        panel.set_cancel_supported(true);
        panel.cancel_requested = true;
        assert!(panel.take_cancel_request());
        assert!(!panel.take_cancel_request());
    }

    #[test]
    fn paleta_por_categoria_y_variantes_por_herramienta() {
        let esperados = [
            (Category::Text, Rgba(0x9D, 0xB8, 0xFF, 255)),
            (Category::Dev, Rgba(0xC4, 0xB5, 0xFD, 255)),
            (Category::Calc, Rgba(0xFC, 0xD3, 0x4D, 255)),
            (Category::Files, Rgba(0x7D, 0xD3, 0xFC, 255)),
            (Category::Image, Rgba(0xF9, 0xA8, 0xD4, 255)),
            (Category::Audio, Rgba(0x86, 0xEF, 0xAC, 255)),
            (Category::Video, Rgba(0xFD, 0xBA, 0x74, 255)),
            (Category::Pdf, Rgba(0xFC, 0xA5, 0xA5, 255)),
            (Category::Network, Rgba(0x5E, 0xEA, 0xD4, 255)),
            (Category::Misc, Rgba(0xCB, 0xD5, 0xE1, 255)),
        ];
        for (category, color) in esperados {
            assert_eq!(category_color(category), color);
            assert_eq!(category_accent(category, false), color);
            // En tema claro se oscurece ~62 %: cada canal queda al 38 %.
            let light = category_accent(category, true);
            assert_eq!(light, ink(color, true));
            assert_eq!(light.0, (u16::from(color.0) * 38 / 100) as u8);
            assert!(light.0 < color.0 && light.1 < color.1 && light.2 < color.2);
            assert_eq!(light.3, 255);
        }
        assert_ne!(
            ink(Rgba(200, 200, 200, 255), true),
            Rgba(200, 200, 200, 255)
        );
        assert_eq!(
            ink(Rgba(200, 200, 200, 100), false),
            Rgba(200, 200, 200, 255)
        );

        // Variantes de luminosidad: 85/100/115 %, deterministas por id.
        let base = Rgba(100, 200, 100, 255);
        assert_eq!(shade(base, 85), Rgba(85, 170, 85, 255));
        assert_eq!(shade(base, 100), base);
        assert_eq!(shade(base, 115), Rgba(115, 230, 115, 255));
        assert_eq!(
            shade(Rgba(250, 250, 250, 255), 115),
            Rgba(255, 255, 255, 255)
        );
        for id in ["text.word_count", "dev.json.format", "video.scale"] {
            assert_eq!(tool_variant(id), tool_variant(id));
            assert!(tool_variant(id) < 3);
        }
        // El catalogo usa las tres variantes dentro de una misma categoria.
        let registry = ToolRegistry::with_builtin();
        let mut variantes = std::collections::BTreeSet::new();
        for descriptor in registry.descriptors() {
            if descriptor.categories == [Category::Video] {
                variantes.insert(tool_variant(descriptor.id));
            }
        }
        assert_eq!(variantes.len(), 3, "Video deberia usar las tres variantes");
        // El acento de una herramienta es el color de su categoria con su variante.
        let descriptor = registry
            .descriptors()
            .into_iter()
            .find(|descriptor| descriptor.id == "image.convert")
            .unwrap();
        let expected = ink(
            shade(
                category_color(Category::Image),
                VARIANT_PERCENTS[tool_variant("image.convert")],
            ),
            false,
        );
        assert_eq!(descriptor_accent(&descriptor, false), expected);
        let light = descriptor_accent(&descriptor, true);
        assert!(light.0 < expected.0 && light.1 < expected.1 && light.2 < expected.2);
    }

    #[test]
    fn glifos_por_categoria() {
        assert_eq!(category_icon(Category::Text), "\u{E8D2}");
        assert_eq!(category_icon(Category::Dev), "\u{E943}");
        assert_eq!(category_icon(Category::Calc), "\u{E8EF}");
        assert_eq!(category_icon(Category::Files), "\u{E8B7}");
        assert_eq!(category_icon(Category::Image), "\u{EB9F}");
        assert_eq!(category_icon(Category::Audio), "\u{E8D6}");
        assert_eq!(category_icon(Category::Video), "\u{E714}");
        assert_eq!(category_icon(Category::Pdf), "\u{E8A5}");
        assert_eq!(category_icon(Category::Network), "\u{E774}");
        assert_eq!(category_icon(Category::Misc), "\u{E7C3}");
    }

    #[test]
    fn soltar_rutas_rellena_el_primer_campo_de_archivo() {
        let mut panel = panel("drop");
        let paths = vec![
            r"C:\fotos\uno.png".to_string(),
            r"C:\fotos\dos.png".to_string(),
        ];
        // Sin herramienta abierta no hace nada.
        assert!(!panel.accept_dropped_paths(&paths));
        // Herramienta sin campos de archivo: intenta cargar el texto, pero las rutas de
        // ejemplo no existen en disco y no se toca el campo.
        assert!(panel.select_tool("dev.color.convert"));
        assert!(!panel.accept_dropped_paths(&paths));
        assert_eq!(panel.form.as_ref().unwrap().value("color"), Some(""));
        // File: toma solo la primera ruta.
        assert!(panel.select_tool("image.convert"));
        assert!(!panel.accept_dropped_paths(&[]));
        assert!(panel.accept_dropped_paths(&paths));
        assert_eq!(
            panel.form.as_ref().unwrap().value("file"),
            Some(r"C:\fotos\uno.png")
        );
        // Files: une todas con salto de linea e ignora las vacias.
        assert!(panel.select_tool("image.batch_convert"));
        assert!(panel.accept_dropped_paths(&[
            r"C:\fotos\uno.png".to_string(),
            "  ".to_string(),
            r"C:\fotos\dos.png".to_string(),
        ]));
        assert_eq!(
            panel.form.as_ref().unwrap().value("files"),
            Some("C:\\fotos\\uno.png\nC:\\fotos\\dos.png")
        );
        // Folder: el primer campo de ruta de files.change_extension es la carpeta.
        assert!(panel.select_tool("files.change_extension"));
        assert!(panel.accept_dropped_paths(&[r"C:\fotos".to_string()]));
        assert_eq!(
            panel.form.as_ref().unwrap().value("folder"),
            Some(r"C:\fotos")
        );
        // Con resultado visible no se toca el formulario oculto.
        panel.execute_selected();
        panel.set_result(Ok(ToolOutput::text("hecho")));
        assert!(!panel.accept_dropped_paths(&paths));
        assert_eq!(
            panel.form.as_ref().unwrap().value("folder"),
            Some(r"C:\fotos")
        );
    }

    fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("dux-tools-panel-{name}-{}.tmp", std::process::id()));
        fs::write(&path, bytes).expect("archivo temporal");
        path
    }

    fn path_string(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn soltar_texto_carga_el_contenido_en_formateadores_y_texto() {
        let json = temp_file("json", b"{\n  \"a\": 1\n}\n");
        let mut panel = panel("drop-text");
        assert!(panel.select_tool("dev.json.format"));
        assert!(panel.accept_dropped_paths(&[path_string(&json)]));
        assert_eq!(
            panel.form.as_ref().unwrap().value("json"),
            Some("{\n  \"a\": 1\n}\n")
        );
        // No se ejecuta la herramienta y los demas campos no se tocan.
        assert!(panel.take_run_request().is_none());
        assert!(!panel.wants_ticks());
        assert_eq!(panel.form.as_ref().unwrap().value("indent"), Some("2"));

        let xml = temp_file("xml", b"<a><b>1</b></a>");
        assert!(panel.select_tool("dev.xml.format"));
        assert!(panel.accept_dropped_paths(&[path_string(&xml)]));
        assert_eq!(
            panel.form.as_ref().unwrap().value("xml"),
            Some("<a><b>1</b></a>")
        );

        let yaml = temp_file("yaml", b"a: 1\n");
        assert!(panel.select_tool("dev.yaml.to_json"));
        assert!(panel.accept_dropped_paths(&[path_string(&yaml)]));
        assert_eq!(panel.form.as_ref().unwrap().value("yaml"), Some("a: 1\n"));

        // Varios Multiline (text.diff): se llena el primero.
        let left = temp_file("diff", b"uno\ndos");
        assert!(panel.select_tool("text.diff"));
        assert!(panel.accept_dropped_paths(&[path_string(&left)]));
        assert_eq!(panel.form.as_ref().unwrap().value("left"), Some("uno\ndos"));
        assert_eq!(panel.form.as_ref().unwrap().value("right"), Some(""));

        assert!(panel.select_tool("text.uppercase"));
        assert!(panel.accept_dropped_paths(&[path_string(&left)]));
        assert_eq!(panel.form.as_ref().unwrap().value("text"), Some("uno\ndos"));

        // Varios archivos soltados: en un campo de texto manda el primero.
        let first = temp_file("first", b"primero");
        let second = temp_file("second", b"segundo");
        assert!(panel.select_tool("dev.base64.encode"));
        assert!(panel.accept_dropped_paths(&[path_string(&first), path_string(&second)]));
        assert_eq!(panel.form.as_ref().unwrap().value("text"), Some("primero"));

        for file in [json, xml, yaml, left, first, second] {
            let _ = fs::remove_file(file);
        }
    }

    #[test]
    fn soltar_texto_en_convertidor_con_solo_campo_text() {
        let color = temp_file("color", b"#FF0000");
        let mut panel = panel("drop-color");
        assert!(panel.select_tool("dev.color.convert"));
        assert!(panel.accept_dropped_paths(&[path_string(&color)]));
        assert_eq!(panel.form.as_ref().unwrap().value("color"), Some("#FF0000"));
        let _ = fs::remove_file(color);
    }

    #[test]
    fn leer_texto_soltado_aplica_limite_codificacion_y_rechaza_binarios() {
        let text = temp_file("read-text", b"hola\r\nmundo");
        assert_eq!(
            read_dropped_text(&path_string(&text), 1024).as_deref(),
            Some("hola\r\nmundo")
        );
        // Limite superado: se rechaza tanto antes como justo en el borde.
        assert_eq!(read_dropped_text(&path_string(&text), 5), None);
        assert_eq!(
            read_dropped_text(&path_string(&text), 11).as_deref(),
            Some("hola\r\nmundo")
        );

        // Binario: NUL en los primeros bytes.
        let binary = temp_file("binary", b"PK\x03\x04\x00\x01\x02texto");
        assert_eq!(read_dropped_text(&path_string(&binary), 1024), None);

        // BOM UTF-8: se descarta y se conserva el resto tal cual.
        let utf8_bom = temp_file("utf8-bom", b"\xEF\xBB\xBFhola");
        assert_eq!(
            read_dropped_text(&path_string(&utf8_bom), 1024).as_deref(),
            Some("hola")
        );

        // UTF-16 LE/BE con BOM (llevan NUL y aun asi se aceptan y decodifican).
        let mut utf16_le = vec![0xFF, 0xFE];
        for unit in "hola".encode_utf16() {
            utf16_le.extend_from_slice(&unit.to_le_bytes());
        }
        let le = temp_file("utf16-le", &utf16_le);
        assert_eq!(
            read_dropped_text(&path_string(&le), 1024).as_deref(),
            Some("hola")
        );
        let mut utf16_be = vec![0xFE, 0xFF];
        for unit in "hola".encode_utf16() {
            utf16_be.extend_from_slice(&unit.to_be_bytes());
        }
        let be = temp_file("utf16-be", &utf16_be);
        assert_eq!(
            read_dropped_text(&path_string(&be), 1024).as_deref(),
            Some("hola")
        );

        // UTF-8 invalido sin NUL: sustitucion lossy en lugar de descartar.
        let latin = temp_file("latin", b"caf\xE9");
        assert_eq!(
            read_dropped_text(&path_string(&latin), 1024).as_deref(),
            Some("caf\u{FFFD}")
        );

        // Inexistente, carpeta y archivo vacio.
        assert_eq!(read_dropped_text(r"C:\no-existe-dux-xyz.txt", 1024), None);
        assert_eq!(
            read_dropped_text(&path_string(&std::env::temp_dir()), 1024),
            None
        );
        let empty = temp_file("empty", b"");
        assert_eq!(
            read_dropped_text(&path_string(&empty), 1024).as_deref(),
            Some("")
        );

        for file in [text, binary, utf8_bom, le, be, latin, empty] {
            let _ = fs::remove_file(file);
        }
    }

    #[test]
    fn soltar_en_herramienta_sin_texto_binario_grande_o_en_resultado_no_cambia_nada() {
        let mut panel = panel("drop-reject");
        let text = temp_file("reject-text", b"contenido");
        let binary = temp_file("reject-binary", b"abc\x00def");

        // Herramientas sin campos de texto (solo entero o solo eleccion).
        assert!(panel.select_tool("misc.random_names"));
        assert!(!panel.accept_dropped_paths(&[path_string(&text)]));
        assert_eq!(panel.form.as_ref().unwrap().value("count"), Some("10"));
        assert!(panel.select_tool("network.speed_test"));
        assert!(!panel.accept_dropped_paths(&[path_string(&text)]));

        // Binario, inexistente o sin rutas: no toca el campo.
        assert!(panel.select_tool("dev.json.format"));
        assert!(!panel.accept_dropped_paths(&[path_string(&binary)]));
        assert_eq!(panel.form.as_ref().unwrap().value("json"), Some(""));
        assert!(!panel.accept_dropped_paths(&[r"C:\no-existe-dux-xyz.json".to_string()]));
        assert_eq!(panel.form.as_ref().unwrap().value("json"), Some(""));
        assert!(!panel.accept_dropped_paths(&[]));

        // Archivo mayor que el limite maximo real (4 MiB).
        let dir = std::env::temp_dir().join(format!("dux-tools-panel-big-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("carpeta temporal");
        let big = dir.join("grande.txt");
        let big_bytes = vec![b'a'; (MAX_DROPPED_TEXT_BYTES + 1) as usize];
        fs::write(&big, &big_bytes).expect("archivo grande");
        assert!(!panel.accept_dropped_paths(&[path_string(&big)]));
        assert_eq!(panel.form.as_ref().unwrap().value("json"), Some(""));
        let _ = fs::remove_dir_all(&dir);

        // Ejecutando y con resultado visible no se toca el formulario.
        assert!(panel.accept_dropped_paths(&[path_string(&text)]));
        panel.execute_selected();
        assert!(panel.is_running_view());
        assert!(!panel.accept_dropped_paths(&[path_string(&binary)]));
        assert_eq!(
            panel.form.as_ref().unwrap().value("json"),
            Some("contenido")
        );
        panel.set_result(Ok(ToolOutput::text("ok")));
        assert!(panel.is_result_view());
        assert!(!panel.accept_dropped_paths(&[path_string(&text)]));
        assert_eq!(
            panel.form.as_ref().unwrap().value("json"),
            Some("contenido")
        );

        for file in [text, binary] {
            let _ = fs::remove_file(file);
        }
    }

    #[test]
    fn campo_de_contenido_prioriza_multilinea_y_excluye_rutas_y_claves_auxiliares() {
        let registry = ToolRegistry::with_builtin();
        let descriptors = registry.descriptors();
        let field_key = |id: &str| {
            descriptors
                .iter()
                .find(|descriptor| descriptor.id == id)
                .and_then(|descriptor| content_field(descriptor).map(|field| field.key))
        };
        assert_eq!(field_key("dev.json.format"), Some("json"));
        assert_eq!(field_key("dev.xml.format"), Some("xml"));
        assert_eq!(field_key("dev.yaml.to_json"), Some("yaml"));
        assert_eq!(field_key("dev.base64.encode"), Some("text"));
        assert_eq!(field_key("dev.sha256"), Some("text"));
        assert_eq!(field_key("text.diff"), Some("left"));
        assert_eq!(field_key("text.find_replace"), Some("text"));
        assert_eq!(field_key("dev.color.convert"), Some("color"));
        assert_eq!(field_key("misc.random_names"), None);
        assert_eq!(field_key("network.speed_test"), None);
        // Con campos de ruta manda la ruta aunque haya un multilinea (lista de archivos).
        assert_eq!(field_key("image.convert"), None);
        assert_eq!(field_key("files.bulk_rename"), None);
        assert_eq!(field_key("audio.concat"), None);

        // Un Text auxiliar (patron/nombre) no cuenta; el primer Text de contenido si.
        let auxiliar = ToolDescriptor {
            id: "test.aux",
            name_key: "test.aux.title",
            description_key: "test.aux.description",
            categories: &[Category::Misc],
            fields: Box::leak(Box::new([
                ToolField::new("pattern", FieldKind::Text, "test.aux.pattern"),
                ToolField::new("name", FieldKind::Text, "test.aux.name"),
            ])),
            custom_view: false,
        };
        assert!(content_field(&auxiliar).is_none());
        let solo_texto = ToolDescriptor {
            fields: Box::leak(Box::new([
                ToolField::new("pattern", FieldKind::Text, "test.aux.pattern"),
                ToolField::new("value", FieldKind::Text, "test.aux.value"),
            ])),
            ..auxiliar
        };
        assert_eq!(
            content_field(&solo_texto).map(|field| field.key),
            Some("value")
        );
    }
}

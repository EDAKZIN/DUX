//! Formulario declarativo de Tools a partir de `ToolDescriptor`.
//!
//! El formulario posee sus valores, foco, desplegable abierto y scroll. No conoce el
//! idioma: todas las etiquetas visibles se piden a la closure `labels` que recibe `draw`,
//! que devuelve el texto ya traducido para una clave i18n. Además de las claves de
//! `ToolField` (`label_key`, `hint_key`, `placeholder_key`, `Choice::label_key`), el
//! formulario usa las claves `ui.form.*` de este módulo (ver [`KEY_CHOOSE`] y siguientes).
//!
//! Los campos de ruta (`File`/`Files`/`Folder`/`SaveFile`) son una tarjeta con icono,
//! nombre y carpeta, un botón pill «Elegir…» y un botón × para vaciarlos. Los campos
//! multilínea llevan un botón «Pegar» en la esquina superior derecha que lee el
//! portapapeles del sistema.
//!
//! Integración con el bucle de mensajes de la ventana:
//! - `WM_KEYDOWN` -> [`FormState::key`] (código virtual Win32; las constantes `VK_*` de
//!   este módulo coinciden con las de Windows). No enviar `VK_SPACE` aquí para alternar
//!   un `Bool`: el espacio llega como carácter por `WM_CHAR`.
//! - `WM_CHAR` -> [`FormState::char_input`] (solo caracteres imprimibles; `\r` y los
//!   controles se ignoran).
//! - `WM_LBUTTONDOWN` -> [`FormState::click`] tras el último `draw`.
//! - `WM_MOUSEWHEEL` -> [`FormState::wheel`].
//! - Portapapeles: [`FormState::copy`], [`FormState::cut`] y [`FormState::paste`] sobre el
//!   campo de texto enfocado.
//! - Parpadeo del cursor: alternar [`FormState::set_blink`] con un temporizador y redibujar.
//!
//! Las regiones de hit-test se registran con [`FORM_FIELD`] (`extra = índice del campo`),
//! [`FORM_OPTION`] (`extra = índice * FORM_OPTION_STRIDE + índice de opción`),
//! [`FORM_CLEAR_FIELD`] (`extra = índice del campo`) y [`FORM_PASTE`] (`extra = índice del
//! campo`).

use dux_contracts::tool::{Choice, FieldKind, ToolDescriptor, ToolField, ToolInput};
use windows::core::Result;

use crate::input::{Key, TextArea, TextField, draw_field_box};
use crate::painter::{Align, HitMap, Painter, Rect, Region, TextStyle};
use crate::theme::{Rgba, Theme};

/// Id de región de un campo; `extra` es el índice del campo en `ToolDescriptor::fields`.
pub const FORM_FIELD: &str = "form.field";
/// Id de región de una opción de `Choice` (segmentada o desplegable).
pub const FORM_OPTION: &str = "form.option";
/// Id de región del botón × de un campo de ruta; `extra` es el índice del campo.
pub const FORM_CLEAR_FIELD: &str = "form.clear";
/// Id de región del botón «Pegar» de un campo multilínea; `extra` es el índice del campo.
pub const FORM_PASTE: &str = "form.paste";
/// Separación entre campo y opción en `extra`: `campo * FORM_OPTION_STRIDE + opción`.
pub const FORM_OPTION_STRIDE: u64 = 1000;

/// Clave i18n del antiguo botón de explorar; se conserva por compatibilidad pero ya no se
/// dibuja (el botón pill usa [`KEY_CHOOSE`]).
pub const KEY_BROWSE: &str = "ui.form.browse";
/// Clave i18n del texto del botón pill «Elegir…» de los campos de ruta.
pub const KEY_CHOOSE: &str = "ui.form.choose";
/// Placeholder de un campo `File` vacío: «Elegir archivo…».
pub const KEY_CHOOSE_FILE: &str = "ui.form.choose_file";
/// Placeholder de un campo `Files` vacío: «Elegir archivos…».
pub const KEY_CHOOSE_FILES: &str = "ui.form.choose_files";
/// Placeholder de un campo `Folder` vacío: «Elegir carpeta…».
pub const KEY_CHOOSE_FOLDER: &str = "ui.form.choose_folder";
/// Placeholder de un campo `SaveFile` vacío: «Guardar como…».
pub const KEY_SAVE_AS: &str = "ui.form.save_as";
/// Texto del botón «Pegar» de los campos multilínea.
pub const KEY_PASTE: &str = "ui.form.paste";
/// Texto «1 archivo» del resumen de un campo `Files` con una ruta.
pub const KEY_FILE_ONE: &str = "ui.form.file_one";
/// Texto «archivos» del resumen de un campo `Files` con varias rutas.
pub const KEY_FILES: &str = "ui.form.files";

pub const VK_BACK: u32 = 0x08;
pub const VK_TAB: u32 = 0x09;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_END: u32 = 0x23;
pub const VK_HOME: u32 = 0x24;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_DELETE: u32 = 0x2E;

const VK_A: u32 = 0x41;
const VK_Y: u32 = 0x59;
const VK_Z: u32 = 0x5A;

const PAD_X: f32 = 4.0;
const PAD_TOP: f32 = 4.0;
const PAD_BOTTOM: f32 = 12.0;
const LABEL_H: f32 = 18.0;
const HINT_H: f32 = 16.0;
const CONTROL_H: f32 = 38.0;
const MULTILINE_H: f32 = 132.0;
const FIELD_GAP: f32 = 12.0;
const OPTION_H: f32 = 32.0;
const DROPDOWN_GAP: f32 = 4.0;
/// Máximo de opciones que se dibujan como control segmentado; a partir de ahí, desplegable.
const SEGMENTED_MAX: usize = 4;
const WHEEL_STEP: f32 = 56.0;
const TEXT_PAD: f32 = 10.0;
const LABEL_SIZE: f32 = 13.0;
const HINT_SIZE: f32 = 11.5;
const VALUE_SIZE: f32 = 13.5;
const BUTTON_SIZE: f32 = 12.5;
const OPTION_ACTIVE_ALPHA: u8 = 56;

// Geometría de los campos de ruta y del botón de pegar.
const PATH_RADIUS: f32 = 10.0;
const PATH_ICON_X: f32 = 11.0;
const PATH_ICON_SIZE: f32 = 16.0;
const PATH_TEXT_X: f32 = 36.0;
const PATH_TEXT_GAP: f32 = 8.0;
const PATH_RIGHT_MARGIN: f32 = 6.0;
const PATH_PICK_W: f32 = 82.0;
const PATH_PICK_H: f32 = 26.0;
const PATH_CLEAR_W: f32 = 24.0;
const PATH_CLEAR_GAP: f32 = 4.0;
const PATH_MIN_PICK_W: f32 = 150.0;
const PATH_MIN_CLEAR_W: f32 = 196.0;
const PATH_TITLE_SIZE: f32 = 13.0;
const PATH_SUB_SIZE: f32 = 10.5;
const PATH_EMPTY_SIZE: f32 = 12.5;
const PATH_CLEAR_GLYPH: &str = "\u{E711}";
const PATH_FILE_GLYPH: &str = "\u{E8A5}";
const PATH_FOLDER_GLYPH: &str = "\u{E8B7}";
const PATH_SAVE_GLYPH: &str = "\u{E74E}";
const PATH_PICK_GLYPH: &str = "\u{E8E5}";
const PASTE_GLYPH: &str = "\u{E77F}";
const PASTE_W: f32 = 78.0;
const PASTE_H: f32 = 24.0;
const PASTE_INSET: f32 = 8.0;
const PASTE_MIN_W: f32 = 150.0;
const PASTE_GAP: f32 = 14.0;

/// Diálogo que debe abrir la app al elegir una ruta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    OpenFile,
    OpenFiles,
    Folder,
    SaveFile,
}

/// Acción que la app debe ejecutar tras un clic en el formulario.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormAction {
    /// Un campo de ruta pidió su diálogo: `field` es la clave del campo en el descriptor.
    PickPath { field: &'static str, kind: PickKind },
    /// El botón × de un campo de ruta pidió vaciarlo: la app debe fijar `""` en `field`.
    ClearField { field: &'static str },
    /// Reservado para un futuro envío con Enter; hoy el formulario no lo emite.
    Submit,
}

/// Extra de región de una opción: índice de campo y de opción.
pub fn option_extra(field: usize, option: usize) -> u64 {
    field as u64 * FORM_OPTION_STRIDE + option as u64
}

#[derive(Clone, Debug)]
enum Control {
    Text(TextField),
    Area(TextArea),
    Bool(bool),
    Choice {
        selected: Option<usize>,
    },
    /// Ruta única o, en `Files`, varias rutas separadas por `\n`.
    Path(String),
}

#[derive(Clone, Debug)]
struct FieldState {
    key: &'static str,
    kind: FieldKind,
    control: Control,
}

impl FieldState {
    fn from_field(field: &ToolField) -> Self {
        let default = field.default.unwrap_or("");
        let control = match field.kind {
            FieldKind::Text | FieldKind::Number | FieldKind::Integer => {
                Control::Text(TextField::with_text(true, default))
            }
            FieldKind::Multiline => Control::Area(TextArea::with_text(default)),
            FieldKind::Bool => Control::Bool(parse_bool(default)),
            FieldKind::Choice(choices) => {
                let selected = choices
                    .iter()
                    .position(|choice| choice.value == default)
                    .or_else(|| (!choices.is_empty()).then_some(0));
                Control::Choice { selected }
            }
            FieldKind::File(_)
            | FieldKind::Files(_)
            | FieldKind::Folder
            | FieldKind::SaveFile(_) => Control::Path(default.to_string()),
        };
        Self {
            key: field.key,
            kind: field.kind,
            control,
        }
    }
}

/// Estado completo de un formulario de herramienta.
///
/// `desc` debe ser el mismo descriptor con el que se creó o se hizo `reset`.
#[derive(Clone, Debug)]
pub struct FormState {
    fields: Vec<FieldState>,
    focus: Option<usize>,
    open_choice: Option<usize>,
    /// Scroll vertical en DIPs; `wheel` lo modifica y `draw` lo limita al contenido.
    pub scroll: f32,
    hits: HitMap,
    content_h: f32,
    viewport_h: f32,
}

impl FormState {
    /// Crea el formulario cargando los valores por defecto del descriptor.
    pub fn new(desc: &ToolDescriptor) -> Self {
        let mut form = Self {
            fields: Vec::new(),
            focus: None,
            open_choice: None,
            scroll: 0.0,
            hits: HitMap::default(),
            content_h: 0.0,
            viewport_h: 0.0,
        };
        form.reset(desc);
        form
    }

    /// Vuelve a los valores por defecto y limpia foco, desplegable, scroll y regiones.
    pub fn reset(&mut self, desc: &ToolDescriptor) {
        self.fields = desc.fields.iter().map(FieldState::from_field).collect();
        self.focus = None;
        self.open_choice = None;
        self.scroll = 0.0;
        self.hits = HitMap::default();
        self.content_h = 0.0;
        self.viewport_h = 0.0;
    }

    /// Valor actual del campo como texto (`Bool`: `"true"`/`"false"`; `Files`: rutas con `\n`).
    pub fn value(&self, key: &str) -> Option<&str> {
        let field = self.fields.iter().find(|field| field.key == key)?;
        Some(match &field.control {
            Control::Text(text) => text.edit.text(),
            Control::Area(area) => area.edit.text(),
            Control::Bool(on) => {
                if *on {
                    "true"
                } else {
                    "false"
                }
            }
            Control::Choice { selected } => selected
                .and_then(|index| match field.kind {
                    FieldKind::Choice(choices) => choices.get(index).map(|choice| choice.value),
                    _ => None,
                })
                .unwrap_or(""),
            Control::Path(path) => path.as_str(),
        })
    }

    /// Fija el valor de un campo (en `Bool` acepta `true`/`1`/`on`/`si`/`sí`/`yes`;
    /// en `Choice`, el `value` de la opción o `""` para dejarlo sin selección).
    pub fn set_value(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        let Some(field) = self.fields.iter_mut().find(|field| field.key == key) else {
            return;
        };
        match (&mut field.control, field.kind) {
            (Control::Text(text), _) => text.edit.set_text(&value),
            (Control::Area(area), _) => area.edit.set_text(&value),
            (Control::Bool(on), _) => *on = parse_bool(&value),
            (Control::Choice { selected }, FieldKind::Choice(choices)) => {
                let trimmed = value.trim();
                *selected = choices.iter().position(|choice| choice.value == trimmed);
            }
            (Control::Path(path), _) => *path = value,
            _ => {}
        }
    }

    /// Entrada de la herramienta con todos los campos del descriptor (incluidos defaults).
    /// En `Files` las rutas van separadas por `\n`, una por línea.
    pub fn to_input(&self, desc: &ToolDescriptor) -> ToolInput {
        let mut input = ToolInput::new();
        for field in desc.fields {
            if let Some(value) = self.value(field.key) {
                input.set(field.key, value);
            }
        }
        input
    }

    /// Enfoca el campo `key` si existe (y cierra el desplegable abierto). Devuelve si el
    /// foco cambió.
    pub fn focus_field(&mut self, key: &str) -> bool {
        let Some(index) = self.fields.iter().position(|field| field.key == key) else {
            return false;
        };
        self.move_focus(Some(index))
    }

    /// Enfoca el campo de texto `key` e inserta `text` en la posición del cursor
    /// (sustituyendo la selección si la hay) como un solo paso de deshacer. Devuelve si
    /// el texto cambió; los campos que no son de texto no se tocan ni reciben foco.
    pub fn insert_text(&mut self, key: &str, text: &str) -> bool {
        let Some(index) = self.fields.iter().position(|field| field.key == key) else {
            return false;
        };
        if !matches!(
            self.fields.get(index).map(|field| &field.control),
            Some(Control::Text(_) | Control::Area(_))
        ) {
            return false;
        }
        self.move_focus(Some(index));
        let Some(state) = self.fields.get_mut(index) else {
            return false;
        };
        match &mut state.control {
            Control::Text(field) => field.edit.insert_str(text),
            Control::Area(area) => area.edit.insert_str(text),
            _ => false,
        }
    }

    /// Clave del campo enfocado.
    pub fn focused(&self) -> Option<&'static str> {
        self.focus
            .and_then(|index| self.fields.get(index))
            .map(|field| field.key)
    }

    /// Regiones de hit-test de la última vista o de `layout_hits`.
    pub fn hits(&self) -> &HitMap {
        &self.hits
    }

    /// Activa o apaga el cursor de todos los controles de texto (parpadeo).
    pub fn set_blink(&mut self, on: bool) {
        for field in &mut self.fields {
            match &mut field.control {
                Control::Text(text) => text.blink_on = on,
                Control::Area(area) => area.blink_on = on,
                _ => {}
            }
        }
    }

    /// Recalcula regiones, alto de contenido y límites de scroll sin dibujar.
    pub fn layout_hits(&mut self, desc: &ToolDescriptor, area: Rect) {
        let (boxes, _, _) = self.refresh_layout(desc, area);
        self.hits = HitMap::new(compute_hits(
            desc,
            &boxes,
            area,
            self.open_choice,
            &self.fields,
        ));
    }

    fn refresh_layout(&mut self, desc: &ToolDescriptor, area: Rect) -> (Vec<FieldBox>, f32, f32) {
        let (_, total) = layout_fields(desc, area, 0.0);
        let max_scroll = (total - area.h.max(0.0)).max(0.0);
        self.scroll = if self.scroll.is_finite() {
            self.scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let (boxes, _) = layout_fields(desc, area, self.scroll);
        self.content_h = total;
        self.viewport_h = area.h.max(0.0);
        (boxes, total, max_scroll)
    }

    /// Dibuja etiquetas, pistas, controles, desplegable abierto y barra de scroll dentro
    /// de `area`, recortando el contenido a ese rectángulo.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        desc: &ToolDescriptor,
        area: Rect,
        labels: &dyn Fn(&str) -> String,
    ) -> Result<()> {
        if area.w <= 0.0 || area.h <= 0.0 || desc.fields.is_empty() {
            self.hits = HitMap::default();
            return Ok(());
        }
        let (boxes, content_h, max_scroll) = self.refresh_layout(desc, area);
        let hits = compute_hits(desc, &boxes, area, self.open_choice, &self.fields);
        let mut open_dropdown: Option<(usize, Rect)> = None;

        painter.push_clip(area);
        let count = self.fields.len();
        for (index, (field, field_box)) in desc.fields.iter().zip(&boxes).take(count).enumerate() {
            let field_box = *field_box;
            let mut label = labels(field.label_key);
            if field.required {
                label.push_str(" *");
            }
            if !label.is_empty() {
                painter.text(
                    &label,
                    field_box.label,
                    TextStyle::new(LABEL_SIZE, 600, theme.text, Align::Left),
                )?;
            }
            if let Some(hint_rect) = field_box.hint
                && let Some(hint_key) = field.hint_key
            {
                let hint = labels(hint_key);
                if !hint.is_empty() {
                    painter.text(
                        &hint,
                        hint_rect,
                        TextStyle::new(HINT_SIZE, 400, theme.muted, Align::Left),
                    )?;
                }
            }
            let focused = self.focus == Some(index);
            let control_rect = field_box.control;
            let placeholder = match field.placeholder_key {
                Some(key) => Some(labels(key)),
                None => placeholder_key_for(field.kind).map(labels),
            };
            let placeholder = placeholder.as_deref();
            let state = &mut self.fields[index];
            match (field.kind, &mut state.control) {
                (FieldKind::Text | FieldKind::Number | FieldKind::Integer, Control::Text(text)) => {
                    text.draw(
                        painter,
                        theme,
                        FORM_FIELD,
                        control_rect,
                        focused,
                        placeholder,
                    )?;
                }
                (FieldKind::Multiline, Control::Area(area_edit)) => {
                    // El botón Pegar ocupa la esquina superior derecha; la primera línea le
                    // reserva su ancho para no quedar tapada.
                    let paste = paste_button_rect(control_rect);
                    area_edit.top_right_inset = paste.map_or(0.0, |rect| rect.w + PASTE_GAP);
                    area_edit.draw(
                        painter,
                        theme,
                        FORM_FIELD,
                        control_rect,
                        focused,
                        placeholder,
                    )?;
                    area_edit.top_right_inset = 0.0;
                    if let Some(rect) = paste {
                        let paste_label = labels(KEY_PASTE);
                        draw_paste_button(painter, theme, rect, &paste_label, focused)?;
                    }
                }
                (FieldKind::Bool, Control::Bool(on)) => {
                    draw_switch(painter, theme, control_rect, *on)?;
                }
                (FieldKind::Choice(choices), Control::Choice { selected }) => {
                    if choices.len() <= SEGMENTED_MAX {
                        draw_segmented(painter, theme, control_rect, choices, *selected, labels)?;
                    } else {
                        let text = selected
                            .and_then(|option| choices.get(option))
                            .map(|choice| labels(choice.label_key))
                            .unwrap_or_default();
                        draw_combo(painter, theme, control_rect, &text, focused)?;
                        if self.open_choice == Some(index) {
                            open_dropdown = Some((index, control_rect));
                        }
                    }
                }
                (
                    kind @ (FieldKind::File(_)
                    | FieldKind::Files(_)
                    | FieldKind::Folder
                    | FieldKind::SaveFile(_)),
                    Control::Path(path),
                ) => {
                    let pick = labels(KEY_CHOOSE);
                    let one = labels(KEY_FILE_ONE);
                    let many = labels(KEY_FILES);
                    draw_path(
                        painter,
                        theme,
                        control_rect,
                        path,
                        kind,
                        placeholder,
                        &pick,
                        &one,
                        &many,
                        focused,
                    )?;
                }
                _ => {}
            }
        }
        if let Some((index, control_rect)) = open_dropdown
            && let FieldKind::Choice(choices) = desc.fields[index].kind
        {
            let selected = match &self.fields[index].control {
                Control::Choice { selected } => *selected,
                _ => None,
            };
            draw_dropdown(
                painter,
                theme,
                control_rect,
                choices,
                selected,
                area,
                labels,
            )?;
        }
        // Las regiones se registran al final para que ganen a las internas de los controles
        // (TextField/TextArea registran FORM_FIELD con extra 0) y a los campos tapados por el desplegable.
        for region in &hits {
            painter.region_with(region.id, region.rect, region.extra);
        }
        painter.pop_clip();
        self.hits = HitMap::new(hits);

        if max_scroll > 0.0 {
            let thumb = (area.h * area.h / content_h).clamp(24.0_f32.min(area.h), area.h);
            let y = area.y + (area.h - thumb) * (self.scroll / max_scroll);
            painter.rounded_rect(
                Rect::new(area.x + area.w - 4.0, y, 4.0, thumb),
                2.0,
                theme.muted.with_alpha(110),
            )?;
        }
        Ok(())
    }

    /// Atiende un clic usando las regiones de la última vista.
    ///
    /// - `Bool`: alterna y enfoca.
    /// - `Choice` segmentado: la opción pulsada se selecciona; el resto del control enfoca.
    /// - `Choice` desplegable: el control abre/cierra la lista; una opción la selecciona.
    /// - `File`/`Files`/`Folder`/`SaveFile`: enfoca y devuelve `PickPath`.
    /// - Botón × de una ruta: enfoca y devuelve `ClearField` (la app limpia el valor).
    /// - Botón «Pegar» de un multilínea: enfoca, pega el portapapeles del sistema y devuelve
    ///   `None`.
    /// - Texto/número: enfoca. Un clic fuera cierra el desplegable y quita el foco.
    pub fn click(&mut self, x: f32, y: f32) -> Option<FormAction> {
        let Some(region) = self.hits.hit_region(x, y) else {
            self.open_choice = None;
            self.focus = None;
            return None;
        };
        if region.id == FORM_CLEAR_FIELD {
            let index = region.extra as usize;
            let state = self.fields.get(index)?;
            if !is_path_kind(state.kind) {
                return None;
            }
            self.focus = Some(index);
            self.open_choice = None;
            return Some(FormAction::ClearField { field: state.key });
        }
        if region.id == FORM_PASTE {
            let index = region.extra as usize;
            let state = self.fields.get(index)?;
            if !matches!(state.kind, FieldKind::Multiline) {
                return None;
            }
            self.focus = Some(index);
            self.open_choice = None;
            if let Some(text) = dux_platform::clipboard::get_text() {
                self.paste(&text);
            }
            return None;
        }
        if region.id == FORM_OPTION {
            let field_index = (region.extra / FORM_OPTION_STRIDE) as usize;
            let option_index = (region.extra % FORM_OPTION_STRIDE) as usize;
            let state = self.fields.get_mut(field_index)?;
            if let (FieldKind::Choice(choices), Control::Choice { selected }) =
                (state.kind, &mut state.control)
                && option_index < choices.len()
            {
                *selected = Some(option_index);
                self.focus = Some(field_index);
                self.open_choice = None;
            }
            return None;
        }
        if region.id != FORM_FIELD {
            return None;
        }
        let index = region.extra as usize;
        let state = self.fields.get_mut(index)?;
        let kind = state.kind;
        let key = state.key;
        match (kind, &mut state.control) {
            (FieldKind::Bool, Control::Bool(on)) => {
                *on = !*on;
                self.focus = Some(index);
                self.open_choice = None;
                None
            }
            (FieldKind::Choice(choices), Control::Choice { .. }) => {
                self.focus = Some(index);
                self.open_choice =
                    if choices.len() > SEGMENTED_MAX && self.open_choice != Some(index) {
                        Some(index)
                    } else {
                        None
                    };
                None
            }
            (FieldKind::File(_), _) => {
                self.focus = Some(index);
                self.open_choice = None;
                Some(FormAction::PickPath {
                    field: key,
                    kind: PickKind::OpenFile,
                })
            }
            (FieldKind::Files(_), _) => {
                self.focus = Some(index);
                self.open_choice = None;
                Some(FormAction::PickPath {
                    field: key,
                    kind: PickKind::OpenFiles,
                })
            }
            (FieldKind::Folder, _) => {
                self.focus = Some(index);
                self.open_choice = None;
                Some(FormAction::PickPath {
                    field: key,
                    kind: PickKind::Folder,
                })
            }
            (FieldKind::SaveFile(_), _) => {
                self.focus = Some(index);
                self.open_choice = None;
                Some(FormAction::PickPath {
                    field: key,
                    kind: PickKind::SaveFile,
                })
            }
            (
                FieldKind::Text | FieldKind::Multiline | FieldKind::Number | FieldKind::Integer,
                _,
            ) => {
                self.focus = Some(index);
                self.open_choice = None;
                None
            }
            _ => None,
        }
    }

    /// Aplica una tecla virtual Win32 al campo enfocado. Devuelve si algo cambió
    /// (texto, cursor, selección, foco, desplegable o valor) y conviene redibujar.
    ///
    /// - `Tab` / `Mayús+Tab`: siguiente / anterior campo.
    /// - `Esc`: cierra el desplegable abierto.
    /// - Texto: edición con [`TextEdit::key`], `Ctrl+A` seleccionar todo, `Ctrl+Z` deshacer,
    ///   `Ctrl+Y` o `Ctrl+Mayús+Z` rehacer.
    /// - `Choice`: `Izq`/`Arriba` opción anterior, `Der`/`Abajo` siguiente, `Inicio`/`Fin`.
    /// - `Bool`: no hace nada (el espacio se alterna en [`FormState::char_input`]).
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if vk == VK_TAB {
            return if shift {
                self.focus_prev()
            } else {
                self.focus_next()
            };
        }
        if vk == VK_ESCAPE {
            return self.open_choice.take().is_some();
        }
        let Some(index) = self.focus else {
            return false;
        };
        let Some(state) = self.fields.get_mut(index) else {
            return false;
        };
        match state.kind {
            FieldKind::Text | FieldKind::Number | FieldKind::Integer | FieldKind::Multiline => {
                let edit = match &mut state.control {
                    Control::Text(text) => &mut text.edit,
                    Control::Area(area) => &mut area.edit,
                    _ => return false,
                };
                if ctrl {
                    match vk {
                        VK_A => {
                            let had = edit.has_selection();
                            edit.select_all();
                            return !had && edit.has_selection();
                        }
                        VK_Z => return if shift { edit.redo() } else { edit.undo() },
                        VK_Y => return edit.redo(),
                        _ => {}
                    }
                }
                let Some(key) = map_key(vk) else {
                    return false;
                };
                edit.key(key, ctrl, shift)
            }
            FieldKind::Choice(choices) => {
                let Control::Choice { selected } = &mut state.control else {
                    return false;
                };
                if choices.is_empty() {
                    return false;
                }
                let current = *selected;
                let next = match (vk, current) {
                    (VK_LEFT | VK_UP, Some(option)) => option.saturating_sub(1),
                    (VK_RIGHT | VK_DOWN, Some(option)) => (option + 1).min(choices.len() - 1),
                    (VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN, None) => 0,
                    (VK_HOME, _) => 0,
                    (VK_END, _) => choices.len() - 1,
                    _ => return false,
                };
                if current == Some(next) {
                    return false;
                }
                *selected = Some(next);
                self.open_choice = None;
                true
            }
            _ => false,
        }
    }

    /// Inserta un carácter imprimible en el campo enfocado. En un `Bool`, el espacio alterna
    /// el interruptor. Devuelve si cambió algo.
    pub fn char_input(&mut self, ch: char) -> bool {
        let Some(index) = self.focus else {
            return false;
        };
        let Some(state) = self.fields.get_mut(index) else {
            return false;
        };
        match state.kind {
            FieldKind::Text | FieldKind::Number | FieldKind::Integer => match &mut state.control {
                Control::Text(text) => text.edit.insert_char(ch),
                _ => false,
            },
            FieldKind::Multiline => match &mut state.control {
                Control::Area(area) => area.edit.insert_char(ch),
                _ => false,
            },
            FieldKind::Bool => {
                if ch == ' '
                    && let Control::Bool(on) = &mut state.control
                {
                    *on = !*on;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// Desplaza el formulario con la rueda (convención Win32: `delta` positivo, rueda hacia
    /// arriba, reduce el scroll; negativo baja; una muesca de 120 avanza 56 DIPs).
    /// `viewport_h` es el alto visible del área del formulario. Devuelve si cambió el scroll.
    pub fn wheel(&mut self, delta: i32, viewport_h: f32) -> bool {
        let viewport = if viewport_h.is_finite() {
            viewport_h.max(0.0)
        } else {
            self.viewport_h
        };
        let max = (self.content_h - viewport).max(0.0);
        if max <= 0.0 || delta == 0 {
            return false;
        }
        let step = delta as f32 / 120.0 * WHEEL_STEP;
        if !step.is_finite() {
            return false;
        }
        let next = (self.scroll - step).clamp(0.0, max);
        let changed = (next - self.scroll).abs() > f32::EPSILON;
        self.scroll = next;
        changed
    }

    /// Enfoca el siguiente campo (con vuelta al primero).
    pub fn focus_next(&mut self) -> bool {
        let count = self.fields.len();
        if count == 0 {
            return false;
        }
        let next = match self.focus {
            Some(index) if index + 1 < count => index + 1,
            _ => 0,
        };
        self.move_focus(Some(next))
    }

    /// Enfoca el campo anterior (con vuelta al último).
    pub fn focus_prev(&mut self) -> bool {
        let count = self.fields.len();
        if count == 0 {
            return false;
        }
        let next = match self.focus {
            Some(0) | None => count - 1,
            Some(index) => index - 1,
        };
        self.move_focus(Some(next))
    }

    fn move_focus(&mut self, focus: Option<usize>) -> bool {
        if self.focus == focus {
            return false;
        }
        self.focus = focus;
        self.open_choice = None;
        true
    }

    /// Texto seleccionado del campo de texto enfocado (para copiar al portapapeles).
    pub fn copy(&self) -> Option<String> {
        let index = self.focus?;
        match &self.fields.get(index)?.control {
            Control::Text(text) => text.edit.copy(),
            Control::Area(area) => area.edit.copy(),
            _ => None,
        }
    }

    /// Corta la selección del campo de texto enfocado y la devuelve.
    pub fn cut(&mut self) -> Option<String> {
        let index = self.focus?;
        match &mut self.fields.get_mut(index)?.control {
            Control::Text(text) => text.edit.cut(),
            Control::Area(area) => area.edit.cut(),
            _ => None,
        }
    }

    /// Pega texto en el campo de texto enfocado; devuelve si cambió el contenido.
    pub fn paste(&mut self, text: &str) -> bool {
        let Some(index) = self.focus else {
            return false;
        };
        let Some(state) = self.fields.get_mut(index) else {
            return false;
        };
        match &mut state.control {
            Control::Text(field) => field.edit.paste(text),
            Control::Area(area) => area.edit.paste(text),
            _ => false,
        }
    }
}

/// Caja de un campo calculada por `layout_fields` (coordenadas de pantalla).
#[derive(Clone, Copy, Debug)]
struct FieldBox {
    label: Rect,
    hint: Option<Rect>,
    control: Rect,
}

/// Layout vertical puro: etiqueta, pista opcional, control y separación.
fn layout_fields(desc: &ToolDescriptor, area: Rect, scroll: f32) -> (Vec<FieldBox>, f32) {
    let x = area.x + PAD_X;
    let width = (area.w - PAD_X * 2.0).max(0.0);
    let start = area.y + PAD_TOP - scroll;
    let mut y = start;
    let mut boxes = Vec::with_capacity(desc.fields.len());
    for field in desc.fields {
        let label = Rect::new(x, y, width, LABEL_H);
        y += LABEL_H;
        let hint = field.hint_key.filter(|key| !key.is_empty()).map(|_| {
            let rect = Rect::new(x, y, width, HINT_H);
            y += HINT_H;
            rect
        });
        let control_h = match field.kind {
            FieldKind::Multiline => MULTILINE_H,
            _ => CONTROL_H,
        };
        let control = Rect::new(x, y, width, control_h);
        y += control_h + FIELD_GAP;
        boxes.push(FieldBox {
            label,
            hint,
            control,
        });
    }
    let content_h = PAD_TOP + (y - start) + PAD_BOTTOM;
    (boxes, content_h)
}

fn segmented_cell(control: Rect, option: usize, count: usize) -> Rect {
    if count == 0 {
        return Rect::new(control.x, control.y, 0.0, control.h);
    }
    let inset = 2.0;
    let inner_w = (control.w - inset * 2.0).max(0.0);
    let cell_w = inner_w / count as f32;
    Rect::new(
        control.x + inset + cell_w * option as f32,
        control.y + inset,
        cell_w,
        (control.h - inset * 2.0).max(0.0),
    )
}

fn dropdown_panel_rect(control: Rect, count: usize) -> Rect {
    Rect::new(
        control.x,
        control.y + control.h + DROPDOWN_GAP,
        control.w,
        count as f32 * OPTION_H,
    )
}

fn dropdown_option_rect(control: Rect, option: usize) -> Rect {
    Rect::new(
        control.x,
        control.y + control.h + DROPDOWN_GAP + option as f32 * OPTION_H,
        control.w,
        OPTION_H,
    )
}

/// Recorta verticalmente `rect` al área visible; `None` si no queda nada.
fn clip_to_area(rect: Rect, area: Rect) -> Option<Rect> {
    let top = rect.y.max(area.y);
    let bottom = (rect.y + rect.h).min(area.y + area.h);
    (bottom > top && rect.w > 0.0).then(|| Rect::new(rect.x, top, rect.w, bottom - top))
}

/// Regiones de la vista: campos, celdas segmentadas, botón × de rutas con valor, botón
/// «Pegar» de multilínea y, si está abierto, opciones del desplegable. Todas se recortan al
/// área del formulario para que un clic fuera no alcance controles ocultos.
fn compute_hits(
    desc: &ToolDescriptor,
    boxes: &[FieldBox],
    area: Rect,
    open_choice: Option<usize>,
    fields: &[FieldState],
) -> Vec<Region> {
    let mut hits = Vec::new();
    for (index, field) in desc.fields.iter().enumerate() {
        let Some(field_box) = boxes.get(index) else {
            continue;
        };
        let control = field_box.control;
        if let Some(rect) = clip_to_area(control, area) {
            hits.push(Region {
                id: FORM_FIELD,
                rect,
                extra: index as u64,
            });
        }
        // El × de una ruta se registra después del campo para ganarle en el hit-test.
        if let Some(state) = fields.get(index)
            && let Control::Path(path) = &state.control
            && is_path_kind(field.kind)
            && !path_lines(path).is_empty()
            && let Some(clear) = path_clear_rect(control)
            && let Some(rect) = clip_to_area(clear, area)
        {
            hits.push(Region {
                id: FORM_CLEAR_FIELD,
                rect,
                extra: index as u64,
            });
        }
        if matches!(field.kind, FieldKind::Multiline)
            && let Some(paste) = paste_button_rect(control)
            && let Some(rect) = clip_to_area(paste, area)
        {
            hits.push(Region {
                id: FORM_PASTE,
                rect,
                extra: index as u64,
            });
        }
        if let FieldKind::Choice(choices) = field.kind
            && choices.len() <= SEGMENTED_MAX
        {
            for option in 0..choices.len() {
                let cell = segmented_cell(control, option, choices.len());
                if let Some(rect) = clip_to_area(cell, area) {
                    hits.push(Region {
                        id: FORM_OPTION,
                        rect,
                        extra: option_extra(index, option),
                    });
                }
            }
        }
    }
    // El desplegable se pinta sobre el resto: sus opciones van al final para ganar en el hit-test.
    if let Some(open) = open_choice
        && let Some(field) = desc.fields.get(open)
        && let FieldKind::Choice(choices) = field.kind
        && choices.len() > SEGMENTED_MAX
        && let Some(field_box) = boxes.get(open)
    {
        for option in 0..choices.len() {
            let row = dropdown_option_rect(field_box.control, option);
            if let Some(rect) = clip_to_area(row, area) {
                hits.push(Region {
                    id: FORM_OPTION,
                    rect,
                    extra: option_extra(open, option),
                });
            }
        }
    }
    hits
}

fn parse_bool(raw: &str) -> bool {
    matches!(
        raw.trim().to_lowercase().as_str(),
        "true" | "1" | "on" | "si" | "sí" | "yes"
    )
}

fn map_key(vk: u32) -> Option<Key> {
    Some(match vk {
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_RETURN => Key::Enter,
        _ => return None,
    })
}

fn draw_switch(painter: &mut Painter<'_>, theme: &Theme, row: Rect, on: bool) -> Result<()> {
    let width = 44.0_f32.min(row.w);
    let height = 24.0_f32.min(row.h);
    let switch = Rect::new(
        row.x + (row.w - width).max(0.0),
        row.y + (row.h - height) / 2.0,
        width,
        height,
    );
    let radius = switch.h / 2.0;
    let track = if on { theme.accent } else { theme.track };
    painter.rounded_rect(switch, radius, track)?;
    let knob = (switch.h - 6.0).max(2.0).min(switch.w);
    let x = if on {
        switch.x + switch.w - 3.0 - knob
    } else {
        switch.x + 3.0
    };
    painter.rounded_rect(
        Rect::new(x, switch.y + (switch.h - knob) / 2.0, knob, knob),
        knob / 2.0,
        Rgba::WHITE,
    )
}

fn draw_segmented(
    painter: &mut Painter<'_>,
    theme: &Theme,
    control: Rect,
    choices: &[Choice],
    selected: Option<usize>,
    labels: &dyn Fn(&str) -> String,
) -> Result<()> {
    painter.rounded_rect(control, 8.0, theme.track)?;
    let count = choices.len();
    for (option, choice) in choices.iter().enumerate() {
        let cell = segmented_cell(control, option, count);
        let active = selected == Some(option);
        if active {
            painter.rounded_rect(cell, 6.0, theme.accent)?;
        }
        let (color, weight) = if active {
            (theme.on_accent, 600)
        } else {
            (theme.muted, 500)
        };
        painter.text(
            &labels(choice.label_key),
            cell,
            TextStyle::new(BUTTON_SIZE, weight, color, Align::Center),
        )?;
    }
    Ok(())
}

fn draw_combo(
    painter: &mut Painter<'_>,
    theme: &Theme,
    control: Rect,
    text: &str,
    focused: bool,
) -> Result<()> {
    draw_field_box(painter, theme, control, focused)?;
    if control.w <= 2.0 {
        return Ok(());
    }
    let arrow_w = 24.0_f32.min(control.w);
    let arrow = Rect::new(
        control.x + control.w - arrow_w,
        control.y,
        arrow_w,
        control.h,
    );
    painter.text(
        "▾",
        arrow,
        TextStyle::new(11.0, 400, theme.muted, Align::Center),
    )?;
    let text_w = (control.w - TEXT_PAD * 2.0 - arrow_w).max(0.0);
    if text_w > 0.0 && !text.is_empty() {
        painter.text(
            text,
            Rect::new(
                control.x + TEXT_PAD,
                control.y + 1.0,
                text_w,
                (control.h - 2.0).max(0.0),
            ),
            TextStyle::new(VALUE_SIZE, 400, theme.text, Align::Left),
        )?;
    }
    Ok(())
}

/// Verdadero para los tipos de campo que representan una ruta del sistema de archivos.
fn is_path_kind(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::File(_) | FieldKind::Files(_) | FieldKind::Folder | FieldKind::SaveFile(_)
    )
}

/// Clave del placeholder por defecto de un campo de ruta vacío.
fn placeholder_key_for(kind: FieldKind) -> Option<&'static str> {
    match kind {
        FieldKind::File(_) => Some(KEY_CHOOSE_FILE),
        FieldKind::Files(_) => Some(KEY_CHOOSE_FILES),
        FieldKind::Folder => Some(KEY_CHOOSE_FOLDER),
        FieldKind::SaveFile(_) => Some(KEY_SAVE_AS),
        _ => None,
    }
}

/// Líneas no vacías de un valor de ruta (`Files` usa una ruta por línea).
fn path_lines(value: &str) -> Vec<&str> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// Separa una ruta en `(nombre, carpeta padre)`; admite `\` y `/`. Para la raíz o una
/// ruta sin nombre devuelve la ruta recortada como nombre y padre vacío.
fn split_path(path: &str) -> (&str, &str) {
    let trimmed = path.trim();
    let cut = trimmed.trim_end_matches(['\\', '/']);
    if cut.is_empty() {
        return (trimmed, "");
    }
    match cut.rfind(['\\', '/']) {
        Some(index) => {
            let name = cut[index + 1..].trim();
            if name.is_empty() {
                (cut, "")
            } else {
                (name, cut[..index].trim_end_matches(['\\', '/']))
            }
        }
        None => (cut, ""),
    }
}

/// Texto «1 archivo» o «N archivos» según la cuenta.
fn files_count_label(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        one.to_string()
    } else {
        format!("{count} {many}")
    }
}

/// Resumen visible de un campo de ruta: línea principal y línea secundaria (vacía si no
/// hay carpeta). En `Files` con varias rutas: «N archivos» y el primer nombre con «…».
fn path_summary(value: &str, kind: FieldKind, one: &str, many: &str) -> Option<(String, String)> {
    let lines = path_lines(value);
    let first = *lines.first()?;
    let (name, parent) = split_path(first);
    if matches!(kind, FieldKind::Files(_)) && lines.len() > 1 {
        Some((
            files_count_label(lines.len(), one, many),
            format!("{name}…"),
        ))
    } else {
        Some((name.to_string(), parent.to_string()))
    }
}

/// Rect del pill «Elegir…» dentro del control; en campos muy estrechos no se dibuja.
fn path_pick_rect(control: Rect) -> Option<Rect> {
    if control.w < PATH_MIN_PICK_W {
        return None;
    }
    Some(Rect::new(
        control.x + control.w - PATH_RIGHT_MARGIN - PATH_PICK_W,
        control.y + (control.h - PATH_PICK_H) / 2.0,
        PATH_PICK_W,
        PATH_PICK_H,
    ))
}

/// Rect del botón × (24×24) a la izquierda del pill cuando cabe.
fn path_clear_rect(control: Rect) -> Option<Rect> {
    if control.w < PATH_MIN_CLEAR_W {
        return None;
    }
    let pick = path_pick_rect(control)?;
    Some(Rect::new(
        pick.x - PATH_CLEAR_GAP - PATH_CLEAR_W,
        control.y + (control.h - PATH_CLEAR_W) / 2.0,
        PATH_CLEAR_W,
        PATH_CLEAR_W,
    ))
}

/// Rect del botón «Pegar» en la esquina superior derecha del campo multilínea.
fn paste_button_rect(control: Rect) -> Option<Rect> {
    if control.w < PASTE_MIN_W || control.h < PASTE_H + PASTE_INSET * 2.0 {
        return None;
    }
    Some(Rect::new(
        control.x + control.w - PASTE_INSET - PASTE_W,
        control.y + PASTE_INSET,
        PASTE_W,
        PASTE_H,
    ))
}

/// Recorta `text` para que quepa en `max_width` conservando el inicio y añadiendo «…».
fn fit_start(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_width: f32) -> String {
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

/// Recorta `text` conservando el final (útil para rutas) y anteponiendo «…».
fn fit_end(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_width: f32) -> String {
    if max_width <= 0.0 || painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate = String::from("…");
        candidate.extend(&chars[chars.len() - mid..]);
        if painter.measure_text(&candidate, size, weight) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted = String::from("…");
    if low > 0 {
        fitted.extend(&chars[chars.len() - low..]);
    }
    fitted
}

/// Dibuja el botón pill «Pegar» superpuesto en la esquina superior derecha.
fn draw_paste_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    focused: bool,
) -> Result<()> {
    let radius = rect.h / 2.0;
    painter.rounded_rect(rect, radius, theme.glass_strong)?;
    painter.round_rect_stroke(
        rect,
        radius,
        1.0,
        if focused {
            theme.accent.with_alpha(120)
        } else {
            theme.border
        },
    )?;
    painter.icon(
        PASTE_GLYPH,
        Rect::new(rect.x + 8.0, rect.y, 12.0, rect.h),
        11.0,
        theme.muted,
        Align::Left,
    )?;
    let text_x = rect.x + 23.0;
    let text_w = (rect.w - 23.0 - 7.0).max(0.0);
    if text_w > 0.0 {
        let fitted = fit_start(painter, label, 11.5, 600, text_w);
        painter.text(
            &fitted,
            Rect::new(text_x, rect.y, text_w, rect.h),
            TextStyle::new(11.5, 600, theme.text, Align::Left),
        )?;
    }
    Ok(())
}

/// Campo de ruta: tarjeta con icono, nombre y carpeta (o placeholder), pill «Elegir…» y ×.
#[allow(clippy::too_many_arguments)]
fn draw_path(
    painter: &mut Painter<'_>,
    theme: &Theme,
    control: Rect,
    value: &str,
    kind: FieldKind,
    placeholder: Option<&str>,
    pick_label: &str,
    one_label: &str,
    many_label: &str,
    focused: bool,
) -> Result<()> {
    if control.w <= 0.0 || control.h <= 0.0 {
        return Ok(());
    }
    painter.rounded_rect(control, PATH_RADIUS, theme.card)?;
    let (stroke, border_color) = if focused {
        (1.5, theme.accent)
    } else {
        (1.0, theme.line)
    };
    painter.round_rect_stroke(control, PATH_RADIUS, stroke, border_color)?;

    let summary = path_summary(value, kind, one_label, many_label);
    let has_value = summary.is_some();
    let pick = path_pick_rect(control);
    let clear = if has_value {
        path_clear_rect(control)
    } else {
        None
    };

    // Icono del tipo de campo a la izquierda.
    let glyph = match kind {
        FieldKind::Folder | FieldKind::Files(_) => PATH_FOLDER_GLYPH,
        FieldKind::SaveFile(_) => PATH_SAVE_GLYPH,
        _ => PATH_FILE_GLYPH,
    };
    painter.icon(
        glyph,
        Rect::new(control.x + PATH_ICON_X, control.y, 16.0, control.h),
        PATH_ICON_SIZE,
        if has_value { theme.text } else { theme.muted },
        Align::Left,
    )?;

    let text_x = control.x + PATH_TEXT_X;
    let text_right = clear
        .or(pick)
        .map_or(control.x + control.w - 12.0, |button| {
            button.x - PATH_TEXT_GAP
        });
    let text_w = (text_right - text_x).max(0.0);
    if text_w > 0.0 {
        match summary {
            Some((title, subtitle)) => {
                let title = fit_start(painter, &title, PATH_TITLE_SIZE, 600, text_w);
                if subtitle.is_empty() {
                    painter.text(
                        &title,
                        Rect::new(text_x, control.y, text_w, control.h),
                        TextStyle::new(PATH_TITLE_SIZE, 600, theme.text, Align::Left),
                    )?;
                } else {
                    painter.text(
                        &title,
                        Rect::new(text_x, control.y + 4.5, text_w, 17.0),
                        TextStyle::new(PATH_TITLE_SIZE, 600, theme.text, Align::Left),
                    )?;
                    let subtitle = fit_end(painter, &subtitle, PATH_SUB_SIZE, 400, text_w);
                    painter.text(
                        &subtitle,
                        Rect::new(text_x, control.y + 21.5, text_w, 13.0),
                        TextStyle::new(PATH_SUB_SIZE, 400, theme.muted, Align::Left),
                    )?;
                }
            }
            None => {
                let empty = placeholder.unwrap_or("").trim();
                if !empty.is_empty() {
                    let empty = fit_start(painter, empty, PATH_EMPTY_SIZE, 400, text_w);
                    painter.text(
                        &empty,
                        Rect::new(text_x, control.y, text_w, control.h),
                        TextStyle::new(PATH_EMPTY_SIZE, 400, theme.muted, Align::Left),
                    )?;
                }
            }
        }
    }

    if let Some(clear) = clear {
        painter.rounded_rect(clear, 12.0, theme.glass)?;
        painter.icon(PATH_CLEAR_GLYPH, clear, 10.0, theme.muted, Align::Center)?;
    }
    if let Some(pick) = pick {
        let radius = pick.h / 2.0;
        painter.rounded_rect(pick, radius, theme.glass_strong)?;
        painter.round_rect_stroke(pick, radius, 1.0, theme.border)?;
        painter.icon(
            PATH_PICK_GLYPH,
            Rect::new(pick.x + 9.0, pick.y, 13.0, pick.h),
            12.0,
            theme.text,
            Align::Left,
        )?;
        let label_x = pick.x + 26.0;
        let label_w = (pick.w - 26.0 - 8.0).max(0.0);
        if label_w > 0.0 {
            let label = fit_start(painter, pick_label, 12.0, 600, label_w);
            painter.text(
                &label,
                Rect::new(label_x, pick.y, label_w, pick.h),
                TextStyle::new(12.0, 600, theme.text, Align::Left),
            )?;
        }
    }
    Ok(())
}

fn draw_dropdown(
    painter: &mut Painter<'_>,
    theme: &Theme,
    control: Rect,
    choices: &[Choice],
    selected: Option<usize>,
    area: Rect,
    labels: &dyn Fn(&str) -> String,
) -> Result<()> {
    let panel = dropdown_panel_rect(control, choices.len());
    painter.rounded_rect(panel, 8.0, theme.line)?;
    let inner = Rect::new(
        panel.x + 1.0,
        panel.y + 1.0,
        (panel.w - 2.0).max(0.0),
        (panel.h - 2.0).max(0.0),
    );
    painter.rounded_rect(inner, 7.0, theme.card)?;
    let limit = area.y + area.h;
    for (option, choice) in choices.iter().enumerate() {
        let row = dropdown_option_rect(control, option);
        if row.y + row.h <= area.y || row.y >= limit {
            continue;
        }
        let active = selected == Some(option);
        if active {
            let fill = Rect::new(
                row.x + 4.0,
                row.y + 2.0,
                (row.w - 8.0).max(0.0),
                (row.h - 4.0).max(0.0),
            );
            painter.rounded_rect(fill, 6.0, theme.accent.with_alpha(OPTION_ACTIVE_ALPHA))?;
        }
        let (color, weight) = if active {
            (theme.accent, 600)
        } else {
            (theme.text, 400)
        };
        let text_w = (row.w - TEXT_PAD * 2.0).max(0.0);
        if text_w > 0.0 {
            painter.text(
                &labels(choice.label_key),
                Rect::new(row.x + TEXT_PAD, row.y, text_w, row.h),
                TextStyle::new(VALUE_SIZE, weight, color, Align::Left),
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/form_tests.rs"]
mod tests;

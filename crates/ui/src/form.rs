//! Formulario declarativo de Tools a partir de `ToolDescriptor`.
//!
//! El formulario posee sus valores, foco, desplegable abierto y scroll. No conoce el
//! idioma: todas las etiquetas visibles se piden a la closure `labels` que recibe `draw`,
//! que devuelve el texto ya traducido para una clave i18n. Además de las claves de
//! `ToolField` (`label_key`, `hint_key`, `placeholder_key`, `Choice::label_key`), el
//! formulario usa [`KEY_BROWSE`] y [`KEY_CHOOSE`].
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
//! Las regiones de hit-test se registran con [`FORM_FIELD`] (`extra = índice del campo`)
//! y [`FORM_OPTION`] (`extra = índice * FORM_OPTION_STRIDE + índice de opción`).

use dux_contracts::tool::{Choice, FieldKind, ToolDescriptor, ToolField, ToolInput};
use windows::core::Result;

use crate::input::{Key, TextArea, TextField, draw_field_box};
use crate::painter::{Align, HitMap, Painter, Rect, Region, TextStyle};
use crate::theme::{Rgba, Theme};

/// Id de región de un campo; `extra` es el índice del campo en `ToolDescriptor::fields`.
pub const FORM_FIELD: &str = "form.field";
/// Id de región de una opción de `Choice` (segmentada o desplegable).
pub const FORM_OPTION: &str = "form.option";
/// Separación entre campo y opción en `extra`: `campo * FORM_OPTION_STRIDE + opción`.
pub const FORM_OPTION_STRIDE: u64 = 1000;

/// Clave i18n del botón de explorar de los campos de ruta.
pub const KEY_BROWSE: &str = "ui.form.browse";
/// Clave i18n del texto de reemplazo cuando un campo de ruta no tiene placeholder propio.
pub const KEY_CHOOSE: &str = "ui.form.choose";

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
const BROWSE_W: f32 = 88.0;
const BROWSE_GAP: f32 = 8.0;
const WHEEL_STEP: f32 = 56.0;
const TEXT_PAD: f32 = 10.0;
const LABEL_SIZE: f32 = 13.0;
const HINT_SIZE: f32 = 11.5;
const VALUE_SIZE: f32 = 13.5;
const BUTTON_SIZE: f32 = 12.5;
const OPTION_ACTIVE_ALPHA: u8 = 56;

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
        self.hits = HitMap::new(compute_hits(desc, &boxes, area, self.open_choice));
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
        let hits = compute_hits(desc, &boxes, area, self.open_choice);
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
            let placeholder = field.placeholder_key.map(labels);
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
                    area_edit.draw(
                        painter,
                        theme,
                        FORM_FIELD,
                        control_rect,
                        focused,
                        placeholder,
                    )?;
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
                    FieldKind::File(_)
                    | FieldKind::Files(_)
                    | FieldKind::Folder
                    | FieldKind::SaveFile(_),
                    Control::Path(path),
                ) => {
                    let browse = labels(KEY_BROWSE);
                    draw_path(
                        painter,
                        theme,
                        control_rect,
                        path,
                        placeholder,
                        &browse,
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
    /// - Texto/número: enfoca. Un clic fuera cierra el desplegable y quita el foco.
    pub fn click(&mut self, x: f32, y: f32) -> Option<FormAction> {
        let Some(region) = self.hits.hit_region(x, y) else {
            self.open_choice = None;
            self.focus = None;
            return None;
        };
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

/// Regiones de la vista: campos, celdas segmentadas y, si está abierto, opciones del desplegable.
/// Todas se recortan al área del formulario para que un clic fuera no alcance controles ocultos.
fn compute_hits(
    desc: &ToolDescriptor,
    boxes: &[FieldBox],
    area: Rect,
    open_choice: Option<usize>,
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

fn draw_path(
    painter: &mut Painter<'_>,
    theme: &Theme,
    control: Rect,
    value: &str,
    placeholder: Option<&str>,
    browse: &str,
    focused: bool,
) -> Result<()> {
    if control.w <= 0.0 || control.h <= 0.0 {
        return Ok(());
    }
    let show_button = control.w >= BROWSE_W + 72.0;
    let box_w = if show_button {
        (control.w - BROWSE_W - BROWSE_GAP).max(0.0)
    } else {
        control.w
    };
    let value_box = Rect::new(control.x, control.y, box_w, control.h);
    draw_field_box(painter, theme, value_box, focused)?;
    let (text, color) = if value.trim().is_empty() {
        let shown = placeholder
            .filter(|text| !text.is_empty())
            .unwrap_or(browse);
        (shown.to_string(), theme.muted)
    } else {
        (display_path_value(value), theme.text)
    };
    let inner_w = (box_w - 2.0 - TEXT_PAD * 2.0).max(0.0);
    if inner_w > 0.0 && !text.is_empty() {
        painter.text(
            &text,
            Rect::new(
                value_box.x + 1.0 + TEXT_PAD,
                value_box.y + 1.0,
                inner_w,
                (value_box.h - 2.0).max(0.0),
            ),
            TextStyle::new(VALUE_SIZE, 400, color, Align::Left),
        )?;
    }
    if show_button {
        let button = Rect::new(
            control.x + control.w - BROWSE_W,
            control.y,
            BROWSE_W,
            control.h,
        );
        let fill = if focused { theme.accent } else { theme.track };
        painter.rounded_rect(button, 8.0, fill)?;
        let color = if focused { theme.on_accent } else { theme.text };
        painter.text(
            browse,
            button,
            TextStyle::new(BUTTON_SIZE, 600, color, Align::Center),
        )?;
    }
    Ok(())
}

/// Valor visible de una ruta o lista de rutas: cada línea se separa con `, `.
fn display_path_value(value: &str) -> String {
    let lines: Vec<&str> = value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join(", ")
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
mod tests {
    use super::*;
    use dux_contracts::tool::FileFilter;

    const THREE: &[Choice] = &[
        Choice {
            value: "a",
            label_key: "test.opt.a",
        },
        Choice {
            value: "b",
            label_key: "test.opt.b",
        },
        Choice {
            value: "c",
            label_key: "test.opt.c",
        },
    ];
    const SIX: &[Choice] = &[
        Choice {
            value: "v0",
            label_key: "test.opt.v0",
        },
        Choice {
            value: "v1",
            label_key: "test.opt.v1",
        },
        Choice {
            value: "v2",
            label_key: "test.opt.v2",
        },
        Choice {
            value: "v3",
            label_key: "test.opt.v3",
        },
        Choice {
            value: "v4",
            label_key: "test.opt.v4",
        },
        Choice {
            value: "v5",
            label_key: "test.opt.v5",
        },
    ];
    const FILTERS: &[FileFilter] = &[FileFilter {
        name_key: "test.filter",
        extensions: &["txt"],
    }];
    const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 900.0);

    fn build(fields: Vec<ToolField>) -> ToolDescriptor {
        let fields: &'static [ToolField] = Box::leak(fields.into_boxed_slice());
        ToolDescriptor {
            id: "test.tool",
            name_key: "test.name",
            description_key: "test.desc",
            categories: &[],
            fields,
            custom_view: false,
        }
    }

    fn sample() -> ToolDescriptor {
        build(vec![
            ToolField::new("nombre", FieldKind::Text, "test.nombre")
                .required()
                .placeholder("test.nombre.ph"),
            ToolField::new("notas", FieldKind::Multiline, "test.notas").hint("test.notas.hint"),
            ToolField::new("activo", FieldKind::Bool, "test.activo").default_value("true"),
            ToolField::new("modo", FieldKind::Choice(THREE), "test.modo").default_value("b"),
            ToolField::new("pais", FieldKind::Choice(SIX), "test.pais").default_value("v2"),
            ToolField::new("archivo", FieldKind::File(FILTERS), "test.archivo"),
            ToolField::new("varios", FieldKind::Files(FILTERS), "test.varios"),
            ToolField::new("carpeta", FieldKind::Folder, "test.carpeta"),
            ToolField::new("salida", FieldKind::SaveFile(FILTERS), "test.salida"),
        ])
    }

    fn find_rect(form: &FormState, id: &str, extra: u64) -> Option<Rect> {
        form.hits()
            .regions()
            .iter()
            .find(|region| region.id == id && region.extra == extra)
            .map(|region| region.rect)
    }

    fn center(rect: Rect) -> (f32, f32) {
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    fn field_center(form: &FormState, field: usize) -> (f32, f32) {
        let rect = find_rect(form, FORM_FIELD, field as u64).expect("campo sin región");
        center(rect)
    }

    #[test]
    fn defaults_y_to_input() {
        let desc = sample();
        let form = FormState::new(&desc);
        assert_eq!(form.value("nombre"), Some(""));
        assert_eq!(form.value("notas"), Some(""));
        assert_eq!(form.value("activo"), Some("true"));
        assert_eq!(form.value("modo"), Some("b"));
        assert_eq!(form.value("pais"), Some("v2"));
        assert_eq!(form.value("archivo"), Some(""));
        assert_eq!(form.value("varios"), Some(""));
        assert_eq!(form.value("carpeta"), Some(""));
        assert_eq!(form.value("salida"), Some(""));
        assert_eq!(form.value("inexistente"), None);
        assert_eq!(form.focused(), None);

        let input = form.to_input(&desc);
        for field in desc.fields {
            assert!(input.get(field.key).is_some(), "falta {}", field.key);
        }
        assert_eq!(input.text("nombre"), "");
        assert_eq!(input.text("activo"), "true");
        assert!(input.bool("activo"));
        assert_eq!(input.choice("modo"), Some("b"));
        assert_eq!(input.choice("pais"), Some("v2"));
        assert_eq!(input.choice("archivo"), None);
    }

    #[test]
    fn set_value_actualiza_cada_tipo() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.set_value("nombre", "DUX");
        form.set_value("activo", "0");
        form.set_value("modo", "c");
        form.set_value("pais", " v5 ");
        form.set_value("archivo", r"C:\datos\a.txt");
        form.set_value("varios", "C:\\a.txt\nC:\\b.txt");
        form.set_value("carpeta", r"C:\salida");
        assert_eq!(form.value("nombre"), Some("DUX"));
        assert_eq!(form.value("activo"), Some("false"));
        assert_eq!(form.value("modo"), Some("c"));
        assert_eq!(form.value("pais"), Some("v5"));
        let input = form.to_input(&desc);
        assert_eq!(input.text("archivo"), r"C:\datos\a.txt");
        assert_eq!(input.text("varios"), "C:\\a.txt\nC:\\b.txt");
        assert_eq!(input.text("carpeta"), r"C:\salida");

        form.set_value("activo", "sí");
        assert_eq!(form.value("activo"), Some("true"));
        form.set_value("activo", "YES");
        assert_eq!(form.value("activo"), Some("true"));
        form.set_value("activo", "no");
        assert_eq!(form.value("activo"), Some("false"));

        form.set_value("modo", "zzz");
        assert_eq!(form.value("modo"), Some(""));
        assert_eq!(form.to_input(&desc).choice("modo"), None);
        form.set_value("modo", "a");
        assert_eq!(form.value("modo"), Some("a"));

        form.set_value("desconocido", "x");
        assert_eq!(form.value("desconocido"), None);
        form.set_value("archivo", "");
        assert_eq!(form.value("archivo"), Some(""));
    }

    #[test]
    fn clic_en_bool_alterna_y_enfoca() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        let (x, y) = field_center(&form, 2);
        assert_eq!(form.click(x, y), None);
        assert_eq!(form.value("activo"), Some("false"));
        assert_eq!(form.focused(), Some("activo"));
        assert_eq!(form.click(x, y), None);
        assert_eq!(form.value("activo"), Some("true"));
        assert_eq!(form.focused(), Some("activo"));
    }

    #[test]
    fn clic_en_rutas_devuelve_pick_path() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        let expected = [
            (5, "archivo", PickKind::OpenFile),
            (6, "varios", PickKind::OpenFiles),
            (7, "carpeta", PickKind::Folder),
            (8, "salida", PickKind::SaveFile),
        ];
        for (index, field, kind) in expected {
            form.layout_hits(&desc, AREA);
            let (x, y) = field_center(&form, index);
            assert_eq!(form.click(x, y), Some(FormAction::PickPath { field, kind }));
            assert_eq!(form.focused(), Some(field));
            // El botón de la derecha pertenece a la misma región del campo.
            let rect = find_rect(&form, FORM_FIELD, index as u64).unwrap();
            let (bx, by) = (rect.x + rect.w - 20.0, rect.y + rect.h / 2.0);
            assert_eq!(
                form.click(bx, by),
                Some(FormAction::PickPath { field, kind })
            );
        }
    }

    #[test]
    fn clic_en_choice_segmentada_selecciona() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        for option in 0..THREE.len() {
            assert!(find_rect(&form, FORM_OPTION, option_extra(3, option)).is_some());
        }
        let cell = find_rect(&form, FORM_OPTION, option_extra(3, 2)).unwrap();
        let (x, y) = center(cell);
        assert_eq!(form.click(x, y), None);
        assert_eq!(form.value("modo"), Some("c"));
        assert_eq!(form.focused(), Some("modo"));
        let cell = find_rect(&form, FORM_OPTION, option_extra(3, 0)).unwrap();
        let (x, y) = center(cell);
        assert_eq!(form.click(x, y), None);
        assert_eq!(form.value("modo"), Some("a"));
    }

    #[test]
    fn clic_en_choice_desplegable_abre_y_selecciona() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        assert_eq!(find_rect(&form, FORM_OPTION, option_extra(4, 0)), None);
        let (fx, fy) = field_center(&form, 4);
        assert_eq!(form.click(fx, fy), None);
        assert_eq!(form.focused(), Some("pais"));
        form.layout_hits(&desc, AREA);
        let first = find_rect(&form, FORM_OPTION, option_extra(4, 0)).expect("opción 0");
        let last = find_rect(&form, FORM_OPTION, option_extra(4, 5)).expect("opción 5");
        assert!(first.y > fy);
        assert!(last.y > first.y);
        // La opción 1 del desplegable cae encima del campo "archivo": la opción gana.
        let target = find_rect(&form, FORM_OPTION, option_extra(4, 1)).unwrap();
        let (tx, ty) = center(target);
        assert!(find_rect(&form, FORM_FIELD, 5).unwrap().contains(tx, ty));
        assert_eq!(form.click(tx, ty), None);
        assert_eq!(form.value("pais"), Some("v1"));
        assert_eq!(form.focused(), Some("pais"));
        form.layout_hits(&desc, AREA);
        assert_eq!(
            find_rect(&form, FORM_OPTION, option_extra(4, 0)),
            None,
            "elegir cierra el desplegable"
        );
        // Volver a pulsar el control abre y pulsarlo otra vez cierra.
        let (fx, fy) = field_center(&form, 4);
        form.click(fx, fy);
        form.layout_hits(&desc, AREA);
        assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
        form.click(fx, fy);
        form.layout_hits(&desc, AREA);
        assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_none());
    }

    #[test]
    fn clic_fuera_cierra_desplegable_y_quita_foco() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        let (fx, fy) = field_center(&form, 4);
        form.click(fx, fy);
        form.layout_hits(&desc, AREA);
        assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
        // (0, 0) queda fuera del contenido (empieza en PAD_X).
        assert_eq!(form.click(0.0, 0.0), None);
        assert_eq!(form.focused(), None);
        form.layout_hits(&desc, AREA);
        assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_none());
    }

    #[test]
    fn key_y_char_input_editan_el_campo_enfocado() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        assert!(!form.key(VK_BACK, false, false));
        assert!(!form.char_input('x'));
        form.layout_hits(&desc, AREA);
        let (x, y) = field_center(&form, 0);
        assert_eq!(form.click(x, y), None);
        assert_eq!(form.focused(), Some("nombre"));
        assert!(form.char_input('H'));
        assert!(form.char_input('í'));
        assert!(form.char_input('!'));
        assert_eq!(form.value("nombre"), Some("Hí!"));
        assert!(!form.char_input('\n'));
        assert_eq!(form.value("nombre"), Some("Hí!"));
        assert!(form.key(VK_BACK, false, false));
        assert_eq!(form.value("nombre"), Some("Hí"));
        assert!(form.key(VK_HOME, false, false));
        assert!(form.char_input('X'));
        assert_eq!(form.value("nombre"), Some("XHí"));
        // Ctrl+A selecciona todo (la segunda vez no cambia nada).
        assert!(form.key(0x41, true, false));
        assert!(!form.key(0x41, true, false));
        assert!(form.char_input('Z'));
        assert_eq!(form.value("nombre"), Some("Z"));
        // Deshacer / rehacer con Ctrl+Z y Ctrl+Y.
        assert!(form.key(0x5A, true, false));
        assert_eq!(form.value("nombre"), Some("XHí"));
        assert!(form.key(0x5A, true, false));
        assert_eq!(form.value("nombre"), Some("Hí"));
        assert!(form.key(0x59, true, false));
        assert_eq!(form.value("nombre"), Some("XHí"));
        assert!(form.key(0x59, true, false));
        assert_eq!(form.value("nombre"), Some("Z"));
        assert!(!form.key(0x59, true, false));
        assert_eq!(form.value("nombre"), Some("Z"));
        // Ctrl+Mayús+Z también rehace.
        assert!(form.key(0x5A, true, false));
        assert_eq!(form.value("nombre"), Some("XHí"));
        assert!(form.key(0x5A, true, true));
        assert_eq!(form.value("nombre"), Some("Z"));
        // Las teclas no mapeadas no hacen nada.
        assert!(!form.key(0x20, false, false));
        assert!(!form.key(VK_DELETE, false, false));
        assert_eq!(form.value("nombre"), Some("Z"));
    }

    #[test]
    fn multilinea_inserta_saltos_y_unicode() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        let (x, y) = field_center(&form, 1);
        form.click(x, y);
        assert_eq!(form.focused(), Some("notas"));
        assert!(form.char_input('a'));
        assert!(form.key(VK_RETURN, false, false));
        assert_eq!(form.value("notas"), Some("a\n"));
        assert!(form.char_input('b'));
        assert_eq!(form.value("notas"), Some("a\nb"));
        // Inicio de la segunda línea e insertar delante.
        assert!(form.key(VK_HOME, false, false));
        assert!(form.char_input('X'));
        assert_eq!(form.value("notas"), Some("a\nXb"));
        assert!(form.key(VK_BACK, false, false));
        assert!(form.key(VK_BACK, false, false));
        assert_eq!(form.value("notas"), Some("ab"));
        // El emoji ocupa 4 bytes y se borra entero.
        assert!(form.char_input('😀'));
        assert_eq!(form.value("notas"), Some("a😀b"));
        assert!(form.key(VK_BACK, false, false));
        assert_eq!(form.value("notas"), Some("ab"));
        // En un campo de una línea, Enter no inserta nada.
        let (tx, ty) = field_center(&form, 0);
        form.click(tx, ty);
        assert!(!form.key(VK_RETURN, false, false));
        assert_eq!(form.value("nombre"), Some(""));
    }

    #[test]
    fn teclado_en_bool_y_choice() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        let (ax, ay) = field_center(&form, 2);
        form.click(ax, ay); // true -> false
        assert_eq!(form.value("activo"), Some("false"));
        assert!(form.char_input(' '));
        assert_eq!(form.value("activo"), Some("true"));
        assert!(!form.char_input('x'));
        assert!(!form.key(0x20, false, false));

        // Desplegable enfocado: las flechas cambian el valor y lo cierran.
        let (px, py) = field_center(&form, 4);
        form.click(px, py);
        form.layout_hits(&desc, AREA);
        assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
        assert!(form.key(VK_DOWN, false, false));
        assert_eq!(form.value("pais"), Some("v3"));
        form.layout_hits(&desc, AREA);
        assert!(
            find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_none(),
            "cambiar con teclado cierra el desplegable"
        );
        assert!(form.key(VK_LEFT, false, false));
        assert_eq!(form.value("pais"), Some("v2"));
        assert!(form.key(VK_HOME, false, false));
        assert_eq!(form.value("pais"), Some("v0"));
        assert!(!form.key(VK_HOME, false, false));
        assert!(form.key(VK_END, false, false));
        assert_eq!(form.value("pais"), Some("v5"));
        assert!(!form.key(VK_END, false, false));

        // Segmentada enfocada: el centro del control cae en la opción central ("b").
        let (mx, my) = field_center(&form, 3);
        form.click(mx, my);
        assert_eq!(form.focused(), Some("modo"));
        assert_eq!(form.value("modo"), Some("b"));
        assert!(form.key(VK_RIGHT, false, false));
        assert_eq!(form.value("modo"), Some("c"));
        assert!(!form.key(VK_END, false, false));
        assert!(form.key(VK_HOME, false, false));
        assert_eq!(form.value("modo"), Some("a"));
    }

    #[test]
    fn portapapeles_en_formulario() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        assert_eq!(form.copy(), None);
        assert_eq!(form.cut(), None);
        assert!(!form.paste("x"));
        form.layout_hits(&desc, AREA);
        let (x, y) = field_center(&form, 0);
        form.click(x, y);
        assert!(form.paste("hola mundo"));
        assert_eq!(form.value("nombre"), Some("hola mundo"));
        assert!(form.key(0x41, true, false));
        assert_eq!(form.copy().as_deref(), Some("hola mundo"));
        assert_eq!(form.cut().as_deref(), Some("hola mundo"));
        assert_eq!(form.value("nombre"), Some(""));
        assert!(form.paste("adiós"));
        assert_eq!(form.value("nombre"), Some("adiós"));
        // Un campo que no es de texto no expone portapapeles.
        let (ax, ay) = field_center(&form, 2);
        form.click(ax, ay);
        assert_eq!(form.copy(), None);
        assert_eq!(form.cut(), None);
        assert!(!form.paste("x"));
        assert_eq!(form.value("activo"), Some("false"));
    }

    #[test]
    fn tab_recorre_campos_y_blink() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        assert_eq!(form.focused(), None);
        assert!(form.key(VK_TAB, false, false));
        assert_eq!(form.focused(), Some("nombre"));
        assert!(form.focus_next());
        assert_eq!(form.focused(), Some("notas"));
        assert!(form.focus_prev());
        assert_eq!(form.focused(), Some("nombre"));
        assert!(form.focus_prev());
        assert_eq!(form.focused(), Some("salida"));
        assert!(form.key(VK_TAB, false, false));
        assert_eq!(form.focused(), Some("nombre"));
        assert!(form.key(VK_TAB, false, true));
        assert_eq!(form.focused(), Some("salida"));

        // Un desplegable abierto se cierra con Escape.
        form.layout_hits(&desc, AREA);
        let (px, py) = field_center(&form, 4);
        form.click(px, py);
        form.layout_hits(&desc, AREA);
        assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
        assert!(form.key(VK_ESCAPE, false, false));
        assert!(!form.key(VK_ESCAPE, false, false));

        let empty = build(Vec::new());
        let mut blank = FormState::new(&empty);
        assert!(!blank.focus_next());
        assert!(!blank.focus_prev());
        assert!(!blank.key(VK_TAB, false, false));
        assert_eq!(blank.to_input(&empty), ToolInput::new());
        blank.layout_hits(&empty, AREA);
        assert_eq!(blank.click(10.0, 10.0), None);

        form.set_blink(false);
        if let Control::Text(text) = &form.fields[0].control {
            assert!(!text.blink_on);
        }
        if let Control::Area(area) = &form.fields[1].control {
            assert!(!area.blink_on);
        }
        form.set_blink(true);
        if let Control::Text(text) = &form.fields[0].control {
            assert!(text.blink_on);
        }
    }

    #[test]
    fn rueda_desplaza_y_recorta_regiones() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        let area = Rect::new(10.0, 20.0, 420.0, 400.0);
        form.layout_hits(&desc, area);
        assert!(form.content_h > area.h);
        assert!(!form.wheel(0, 400.0));
        assert!(form.wheel(-120, 400.0));
        assert_eq!(form.scroll, 56.0);
        form.layout_hits(&desc, area);
        // A medio scroll el primer campo aún asoma; su región queda recortada al área.
        let parcial = find_rect(&form, FORM_FIELD, 0).expect("asoma la parte inferior");
        assert_eq!(parcial.y, area.y);
        assert!(parcial.h < 38.0);
        // Con dos muescas el primer campo sale del área.
        assert!(form.wheel(-120, 400.0));
        assert_eq!(form.scroll, 112.0);
        form.layout_hits(&desc, area);
        assert_eq!(
            find_rect(&form, FORM_FIELD, 0),
            None,
            "el primer campo queda fuera del área"
        );
        let first = form
            .hits()
            .regions()
            .iter()
            .find(|region| region.id == FORM_FIELD)
            .map(|region| region.extra);
        assert!(first.is_some_and(|extra| extra > 0));
        // Límites: abajo no pasa del máximo y arriba vuelve a cero.
        assert!(form.wheel(-120 * 100, 400.0));
        assert_eq!(form.scroll, form.content_h - 400.0);
        assert!(!form.wheel(-120, 400.0));
        assert!(form.wheel(120 * 100, 400.0));
        assert_eq!(form.scroll, 0.0);
        assert!(!form.wheel(120, 400.0));

        // Un scroll fuera de rango se corrige al calcular el layout.
        form.scroll = 5000.0;
        form.layout_hits(&desc, AREA);
        assert_eq!(form.scroll, 0.0);
        let rect = find_rect(&form, FORM_FIELD, 0).unwrap();
        assert_eq!(rect.x, AREA.x + PAD_X);
        // En un área baja solo quedan las regiones de los campos que caben.
        form.layout_hits(&desc, Rect::new(0.0, 0.0, 420.0, 100.0));
        assert!(find_rect(&form, FORM_FIELD, 0).is_some());
        assert_eq!(find_rect(&form, FORM_FIELD, 8), None);
    }

    #[test]
    fn reset_vuelve_a_los_defaults() {
        let desc = sample();
        let mut form = FormState::new(&desc);
        form.layout_hits(&desc, AREA);
        let (x, y) = field_center(&form, 0);
        form.click(x, y);
        form.char_input('x');
        form.set_value("activo", "false");
        form.set_value("modo", "c");
        let (px, py) = field_center(&form, 4);
        form.click(px, py);
        form.wheel(-120, 300.0);
        assert_eq!(form.focused(), Some("pais"));
        assert_eq!(form.scroll, 56.0);
        form.reset(&desc);
        assert_eq!(form.focused(), None);
        assert_eq!(form.scroll, 0.0);
        assert!(form.hits().regions().is_empty());
        assert_eq!(form.value("nombre"), Some(""));
        assert_eq!(form.value("activo"), Some("true"));
        assert_eq!(form.value("modo"), Some("b"));
        assert_eq!(form.value("pais"), Some("v2"));
        // Sin layout previo no hay regiones que pulsar.
        assert_eq!(form.click(x, y), None);
    }

    #[test]
    fn choice_sin_default_elige_la_primera_y_bool_sin_default_es_false() {
        let desc = build(vec![
            ToolField::new("opcion", FieldKind::Choice(THREE), "test.opcion"),
            ToolField::new("vacia", FieldKind::Choice(&[]), "test.vacia"),
            ToolField::new("entero", FieldKind::Integer, "test.entero").default_value("3"),
            ToolField::new("numero", FieldKind::Number, "test.numero"),
            ToolField::new("interruptor", FieldKind::Bool, "test.interruptor"),
        ]);
        let form = FormState::new(&desc);
        assert_eq!(form.value("opcion"), Some("a"));
        assert_eq!(form.value("vacia"), Some(""));
        assert_eq!(form.value("entero"), Some("3"));
        assert_eq!(form.value("numero"), Some(""));
        assert_eq!(form.value("interruptor"), Some("false"));
    }
}

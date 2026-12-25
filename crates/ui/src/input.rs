//! Edición de texto y controles de una línea (`TextField`) y multilínea (`TextArea`).
//!
//! `TextEdit` es lógica pura sin estado global; todos los índices son de byte y siempre
//! fronteras de carácter UTF-8. Los controles solo dibujan ese estado: el foco y el
//! parpadeo del cursor (`blink_on`) los decide quien los usa.

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle};
use crate::theme::Theme;

const TEXT_SIZE: f32 = 13.5;
const TEXT_WEIGHT: u16 = 400;
const PAD_X: f32 = 10.0;
/// Alto de línea del área de texto y márgenes interiores del área (más aire que en una línea).
const LINE_HEIGHT: f32 = 20.0;
const AREA_PAD_X: f32 = 11.0;
const AREA_PAD_Y: f32 = 10.0;
/// Radio de las cajas de campo y grosor del borde de foco.
const FIELD_RADIUS: f32 = 10.0;
const FOCUS_STROKE: f32 = 1.5;
const SELECTION_ALPHA: u8 = 80;
const UNDO_LIMIT: usize = 128;
/// Grosor de la barra del cursor.
const CARET_W: f32 = 1.5;

/// Tecla lógica de edición, independiente de la plataforma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Enter,
}

/// Estado de edición de un texto con cursor, selección e historial de deshacer.
#[derive(Clone, Debug, Default)]
pub struct TextEdit {
    text: String,
    /// Posición del cursor en bytes (frontera de carácter).
    cursor: usize,
    /// Origen de la selección en bytes; `None` si no hay selección activa.
    anchor: Option<usize>,
    undo: Vec<String>,
    redo: Vec<String>,
    multiline: bool,
}

impl TextEdit {
    /// Crea un editor vacío; `single_line = true` rechaza saltos de línea.
    pub fn new(single_line: bool) -> Self {
        Self {
            multiline: !single_line,
            ..Self::default()
        }
    }

    /// Crea un editor y carga `text` (en una línea, los saltos se vuelven espacios).
    pub fn with_text(mut self, text: &str) -> Self {
        self.set_text(text);
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Cursor en bytes, siempre en frontera de carácter.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    pub fn multiline(&self) -> bool {
        self.multiline
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Selección activa como `(inicio, fin)` ordenados en bytes; vacía si `anchor == cursor`.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let a = floor_boundary(&self.text, anchor);
        let b = floor_boundary(&self.text, self.cursor);
        if a == b {
            return None;
        }
        Some(if a < b { (a, b) } else { (b, a) })
    }

    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    /// Sustituye todo el texto, deja el cursor al final y limpia el historial.
    pub fn set_text(&mut self, text: &str) {
        self.text = sanitize_paste(text, self.multiline);
        self.cursor = self.text.len();
        self.anchor = None;
        self.undo.clear();
        self.redo.clear();
    }

    /// Vacía el texto; se puede deshacer.
    pub fn clear(&mut self) -> bool {
        if self.text.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return false;
        }
        self.checkpoint();
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
        true
    }

    /// Selecciona todo el texto; devuelve si queda una selección no vacía.
    pub fn select_all(&mut self) -> bool {
        if self.text.is_empty() {
            return false;
        }
        self.anchor = Some(0);
        self.cursor = self.text.len();
        true
    }

    /// Inserta un carácter en el cursor (o sustituye la selección).
    /// En una línea ignora `\n`; siempre ignora `\r`, `\0` y otros controles.
    pub fn insert_char(&mut self, ch: char) -> bool {
        if !char_allowed(ch, self.multiline) {
            return false;
        }
        let mut buffer = [0u8; 4];
        self.replace_selection(ch.encode_utf8(&mut buffer))
    }

    /// Inserta un texto filtrado según el modo (un solo paso de deshacer).
    pub fn insert_str(&mut self, text: &str) -> bool {
        let filtered = filter_insert(text, self.multiline);
        if filtered.is_empty() {
            return false;
        }
        self.replace_selection(&filtered)
    }

    /// Pega texto: en una línea los saltos se convierten en espacios; en varias se conservan.
    pub fn paste(&mut self, text: &str) -> bool {
        let clean = sanitize_paste(text, self.multiline);
        if clean.is_empty() {
            return false;
        }
        self.replace_selection(&clean)
    }

    /// Texto seleccionado, si lo hay.
    pub fn copy(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        Some(self.text[start..end].to_string())
    }

    /// Corta la selección: devuelve el texto y lo elimina (deshacible).
    pub fn cut(&mut self) -> Option<String> {
        let (start, end) = self.selection()?;
        let cut = self.text[start..end].to_string();
        self.delete_range(start, end);
        Some(cut)
    }

    /// Deshace el último cambio. El cursor se limita al nuevo largo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let current = core::mem::replace(&mut self.text, previous);
        self.redo.push(current);
        self.clamp_cursor();
        true
    }

    /// Rehace el último cambio deshecho.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let current = core::mem::replace(&mut self.text, next);
        self.undo.push(current);
        self.clamp_cursor();
        true
    }

    /// Aplica una tecla de edición o navegación. Devuelve si cambió texto, cursor o selección.
    ///
    /// En multilínea `Up`/`Down` mueven por líneas manteniendo una columna aproximada
    /// medida en caracteres (no en píxeles). En una línea no hacen nada.
    pub fn key(&mut self, key: Key, ctrl: bool, shift: bool) -> bool {
        let before = self.signature();
        match key {
            Key::Backspace => self.backspace(ctrl),
            Key::Delete => self.delete(ctrl),
            Key::Left => self.horizontal(-1, ctrl, shift),
            Key::Right => self.horizontal(1, ctrl, shift),
            Key::Up => {
                self.vertical_move(-1, shift);
            }
            Key::Down => {
                self.vertical_move(1, shift);
            }
            Key::Home => {
                let cursor = self.cursor.min(self.text.len());
                let target = if ctrl {
                    0
                } else {
                    self.text[..cursor].rfind('\n').map_or(0, |index| index + 1)
                };
                self.move_cursor(target, shift);
            }
            Key::End => {
                let cursor = self.cursor.min(self.text.len());
                let target = if ctrl {
                    self.text.len()
                } else {
                    self.text[cursor..]
                        .find('\n')
                        .map_or(self.text.len(), |index| cursor + index)
                };
                self.move_cursor(target, shift);
            }
            Key::Enter => {
                if self.multiline {
                    self.insert_char('\n');
                }
            }
        }
        self.signature() != before
    }

    fn signature(&self) -> (usize, usize, Option<usize>) {
        (self.text.len(), self.cursor, self.anchor)
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.text.clone());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn replace_selection(&mut self, insert: &str) -> bool {
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.checkpoint();
        self.text.replace_range(start..end, insert);
        self.cursor = start + insert.len();
        self.anchor = None;
        true
    }

    fn delete_range(&mut self, start: usize, end: usize) -> bool {
        if start >= end {
            return false;
        }
        self.checkpoint();
        self.text.replace_range(start..end, "");
        self.cursor = start;
        self.anchor = None;
        true
    }

    fn clamp_cursor(&mut self) {
        let len = self.text.len();
        self.cursor = floor_boundary(&self.text, self.cursor.min(len));
        self.anchor = None;
    }

    fn move_cursor(&mut self, position: usize, shift: bool) {
        let position = floor_boundary(&self.text, position);
        if shift {
            // Sin ancla previa, la selección nace en la posición actual del cursor.
            let anchor = self.anchor.unwrap_or(self.cursor);
            self.cursor = position;
            self.anchor = (anchor != position).then_some(anchor);
        } else {
            self.cursor = position;
            self.anchor = None;
        }
    }

    fn horizontal(&mut self, direction: isize, ctrl: bool, shift: bool) {
        if !shift && let Some((start, end)) = self.selection() {
            // Sin Mayús, la primera pulsación colapsa la selección a su borde.
            self.move_cursor(if direction < 0 { start } else { end }, false);
            return;
        }
        let target = if direction < 0 {
            if ctrl {
                prev_word(&self.text, self.cursor)
            } else {
                prev_boundary(&self.text, self.cursor)
            }
        } else if ctrl {
            next_word(&self.text, self.cursor)
        } else {
            next_boundary(&self.text, self.cursor)
        };
        self.move_cursor(target, shift);
    }

    fn vertical_move(&mut self, delta: isize, shift: bool) {
        if !self.multiline {
            return;
        }
        let len = self.text.len();
        let cursor = self.cursor.min(len);
        let line_start = self.text[..cursor].rfind('\n').map_or(0, |index| index + 1);
        let line_end = self.text[cursor..]
            .find('\n')
            .map_or(len, |index| cursor + index);
        let column = self.text[line_start..cursor].chars().count();
        let (target_start, target_end) = if delta < 0 {
            if line_start == 0 {
                return;
            }
            let previous_end = line_start - 1;
            let previous_start = self.text[..previous_end]
                .rfind('\n')
                .map_or(0, |index| index + 1);
            (previous_start, previous_end)
        } else {
            if line_end >= len {
                return;
            }
            let next_start = line_end + 1;
            let next_end = self.text[next_start..]
                .find('\n')
                .map_or(len, |index| next_start + index);
            (next_start, next_end)
        };
        let line = &self.text[target_start..target_end];
        let offset = line
            .char_indices()
            .nth(column)
            .map_or(line.len(), |(index, _)| index);
        self.move_cursor(target_start + offset, shift);
    }

    fn backspace(&mut self, ctrl: bool) {
        if let Some((start, end)) = self.selection() {
            self.delete_range(start, end);
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let start = if ctrl {
            prev_word(&self.text, self.cursor)
        } else {
            prev_boundary(&self.text, self.cursor)
        };
        self.delete_range(start, self.cursor);
    }

    fn delete(&mut self, ctrl: bool) {
        if let Some((start, end)) = self.selection() {
            self.delete_range(start, end);
            return;
        }
        if self.cursor >= self.text.len() {
            return;
        }
        let end = if ctrl {
            next_word(&self.text, self.cursor)
        } else {
            next_boundary(&self.text, self.cursor)
        };
        self.delete_range(self.cursor, end);
    }
}

/// Campo de texto de una línea con desplazamiento horizontal.
#[derive(Clone, Debug)]
pub struct TextField {
    pub edit: TextEdit,
    /// Desplazamiento horizontal en DIPs; se ajusta solo para que el cursor se vea.
    pub scroll: f32,
    /// El cursor solo se dibuja si está enfocado y `blink_on` es verdadero.
    pub blink_on: bool,
}

impl TextField {
    pub fn new(single_line: bool) -> Self {
        Self {
            edit: TextEdit::new(single_line),
            scroll: 0.0,
            blink_on: true,
        }
    }

    pub fn with_text(single_line: bool, text: &str) -> Self {
        Self {
            edit: TextEdit::new(single_line).with_text(text),
            scroll: 0.0,
            blink_on: true,
        }
    }

    /// Dibuja la caja, el texto (o placeholder), la selección y el cursor, y registra `id`.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        id: &'static str,
        rect: Rect,
        focused: bool,
        placeholder: Option<&str>,
    ) -> Result<()> {
        if rect.w <= 2.0 || rect.h <= 2.0 {
            painter.region(id, rect);
            return Ok(());
        }
        draw_field_box(painter, theme, rect, focused)?;
        let content = Rect::new(
            rect.x + PAD_X,
            rect.y + 1.0,
            (rect.w - PAD_X * 2.0).max(0.0),
            (rect.h - 2.0).max(0.0),
        );
        if content.w <= 0.0 {
            painter.region(id, rect);
            return Ok(());
        }
        let cursor = self.edit.cursor().min(self.edit.text().len());
        let full_width = painter.measure_text(self.edit.text(), TEXT_SIZE, TEXT_WEIGHT);
        let max_scroll = (full_width + 4.0 - content.w).max(0.0);
        if focused {
            let cursor_x =
                painter.measure_text(&self.edit.text()[..cursor], TEXT_SIZE, TEXT_WEIGHT);
            let mut scroll = self.scroll;
            if cursor_x + 2.0 > scroll + content.w {
                scroll = cursor_x + 2.0 - content.w;
            }
            if cursor_x < scroll {
                scroll = cursor_x;
            }
            self.scroll = scroll.clamp(0.0, max_scroll);
        } else {
            self.scroll = 0.0;
        }
        let scroll = self.scroll;
        let selection = if focused { self.edit.selection() } else { None };
        let text = self.edit.text();
        painter.push_clip(content);
        if text.is_empty() {
            if let Some(placeholder) = placeholder
                && !placeholder.is_empty()
            {
                let first = placeholder.lines().next().unwrap_or(placeholder);
                painter.text(
                    first,
                    content,
                    TextStyle::new(TEXT_SIZE, TEXT_WEIGHT, theme.muted, Align::Left),
                )?;
            }
        } else {
            if let Some((start, end)) = selection {
                let x0 = painter.measure_text(&text[..start], TEXT_SIZE, TEXT_WEIGHT) - scroll;
                let x1 = painter.measure_text(&text[..end], TEXT_SIZE, TEXT_WEIGHT) - scroll;
                if x1 > x0 {
                    painter.rounded_rect(
                        Rect::new(
                            content.x + x0,
                            content.y + 5.0,
                            x1 - x0,
                            (content.h - 10.0).max(0.0),
                        ),
                        3.0,
                        theme.accent.with_alpha(SELECTION_ALPHA),
                    )?;
                }
            }
            let text_rect = Rect::new(
                content.x - scroll,
                content.y,
                full_width.max(content.w) + 8.0,
                content.h,
            );
            painter.text(
                text,
                text_rect,
                TextStyle::new(TEXT_SIZE, TEXT_WEIGHT, theme.text, Align::Left),
            )?;
        }
        // El cursor se dibuja también con el texto vacío, al inicio del contenido.
        if caret_visible(focused, self.blink_on) {
            let prefix = if text.is_empty() {
                0.0
            } else {
                let cut = floor_boundary(text, cursor);
                painter.measure_text(&text[..cut], TEXT_SIZE, TEXT_WEIGHT)
            };
            let caret = field_caret_rect(content, prefix, scroll);
            painter.rounded_rect(caret, CARET_W / 2.0, theme.text)?;
        }
        painter.pop_clip();
        painter.region(id, rect);
        Ok(())
    }
}

/// Área de texto multilínea sin ajuste de línea; las líneas largas se recortan.
#[derive(Clone, Debug)]
pub struct TextArea {
    pub edit: TextEdit,
    /// Desplazamiento vertical en DIPs; se ajusta solo para que el cursor se vea.
    pub scroll_y: f32,
    /// El cursor solo se dibuja si está enfocado y `blink_on` es verdadero.
    pub blink_on: bool,
    /// Margen derecho reservado en la primera línea (botón superpuesto, p. ej. Pegar).
    pub top_right_inset: f32,
}

impl TextArea {
    pub fn new() -> Self {
        Self {
            edit: TextEdit::new(false),
            scroll_y: 0.0,
            blink_on: true,
            top_right_inset: 0.0,
        }
    }

    pub fn with_text(text: &str) -> Self {
        Self {
            edit: TextEdit::new(false).with_text(text),
            scroll_y: 0.0,
            blink_on: true,
            top_right_inset: 0.0,
        }
    }

    /// Desplaza el contenido `delta` DIPs (rueda: positivo baja); el dibujo lo limita.
    pub fn scroll_by(&mut self, delta: f32) {
        let delta = if delta.is_finite() { delta } else { 0.0 };
        self.scroll_y = (self.scroll_y + delta).max(0.0);
    }

    /// Dibuja la caja, las líneas (o placeholder), la selección y el cursor, y registra `id`.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        id: &'static str,
        rect: Rect,
        focused: bool,
        placeholder: Option<&str>,
    ) -> Result<()> {
        if rect.w <= 2.0 || rect.h <= 2.0 {
            painter.region(id, rect);
            return Ok(());
        }
        draw_field_box(painter, theme, rect, focused)?;
        let inset = if focused { FOCUS_STROKE } else { 1.0 };
        let view = Rect::new(
            rect.x + inset,
            rect.y + inset,
            (rect.w - inset * 2.0).max(0.0),
            (rect.h - inset * 2.0).max(0.0),
        );
        let content_w = (rect.w - AREA_PAD_X * 2.0).max(0.0);
        let view_h = (rect.h - AREA_PAD_Y * 2.0).max(0.0);
        if content_w <= 0.0 || view_h <= 0.0 {
            painter.region(id, rect);
            return Ok(());
        }
        let base_x = rect.x + AREA_PAD_X;
        let first_w = (content_w - self.top_right_inset.max(0.0)).max(0.0);

        let (cursor_line, cursor_offset, scroll_y, max_scroll) = {
            let text = self.edit.text();
            let line_total = text.split('\n').count().max(1);
            let cursor = self.edit.cursor().min(text.len());
            let mut cursor_line = 0usize;
            let mut cursor_offset = 0usize;
            let mut offset = 0usize;
            for (index, line) in text.split('\n').enumerate() {
                let end = offset + line.len();
                if cursor <= end || index + 1 == line_total {
                    cursor_line = index;
                    cursor_offset = cursor.saturating_sub(offset).min(line.len());
                    break;
                }
                offset = end + 1;
            }
            let content_h = line_total as f32 * LINE_HEIGHT;
            let max_scroll = (content_h - view_h).max(0.0);
            let mut scroll = self.scroll_y;
            if focused {
                let top = AREA_PAD_Y + cursor_line as f32 * LINE_HEIGHT;
                let bottom = top + LINE_HEIGHT;
                if bottom > scroll + view_h {
                    scroll = bottom - view_h;
                }
                if top < scroll {
                    scroll = top;
                }
            } else {
                scroll = 0.0;
            }
            (
                cursor_line,
                cursor_offset,
                scroll.clamp(0.0, max_scroll),
                max_scroll,
            )
        };
        self.scroll_y = scroll_y;

        let text = self.edit.text();
        let blink_on = self.blink_on;
        let selection = if focused { self.edit.selection() } else { None };
        painter.push_clip(view);
        if text.is_empty()
            && let Some(placeholder) = placeholder
            && !placeholder.is_empty()
            && first_w > 0.0
        {
            let first = placeholder.lines().next().unwrap_or(placeholder);
            painter.text(
                first,
                Rect::new(base_x, rect.y + AREA_PAD_Y, first_w, LINE_HEIGHT),
                TextStyle::new(TEXT_SIZE, TEXT_WEIGHT, theme.muted, Align::Left),
            )?;
        }
        let mut offset = 0usize;
        for (index, line) in text.split('\n').enumerate() {
            let line_w = if index == 0 { first_w } else { content_w };
            let line_top = rect.y + AREA_PAD_Y + index as f32 * LINE_HEIGHT - scroll_y;
            let line_end = offset + line.len();
            if line_top + LINE_HEIGHT > view.y && line_top < view.y + view.h {
                if let Some((start, end)) = selection {
                    let from = start.max(offset);
                    let to = end.min(line_end);
                    if from < to {
                        let x0 =
                            painter.measure_text(&line[..from - offset], TEXT_SIZE, TEXT_WEIGHT);
                        let x1 = painter.measure_text(&line[..to - offset], TEXT_SIZE, TEXT_WEIGHT);
                        if x1 > x0 {
                            painter.rounded_rect(
                                Rect::new(base_x + x0, line_top + 1.0, x1 - x0, LINE_HEIGHT - 2.0),
                                3.0,
                                theme.accent.with_alpha(SELECTION_ALPHA),
                            )?;
                        }
                    }
                }
                if !line.is_empty() && line_w > 0.0 {
                    painter.text(
                        line,
                        Rect::new(base_x, line_top, line_w, LINE_HEIGHT),
                        TextStyle::new(TEXT_SIZE, TEXT_WEIGHT, theme.text, Align::Left),
                    )?;
                }
                if caret_visible(focused, blink_on) && index == cursor_line {
                    let cut = floor_boundary(line, cursor_offset.min(line.len()));
                    let prefix = painter.measure_text(&line[..cut], TEXT_SIZE, TEXT_WEIGHT);
                    let caret = area_caret_rect(base_x, line_top, prefix);
                    painter.rounded_rect(caret, CARET_W / 2.0, theme.text)?;
                }
            }
            offset = line_end + 1;
        }
        painter.pop_clip();

        if max_scroll > 0.0 {
            let thumb =
                (view_h * view_h / (view_h + max_scroll)).clamp(20.0_f32.min(view_h), view_h);
            let y = rect.y + AREA_PAD_Y + (view_h - thumb) * (scroll_y / max_scroll);
            painter.rounded_rect(
                Rect::new(rect.x + rect.w - 7.0, y, 3.0, thumb),
                1.5,
                theme.muted.with_alpha(110),
            )?;
        }
        painter.region(id, rect);
        Ok(())
    }
}

impl Default for TextArea {
    fn default() -> Self {
        Self::new()
    }
}

/// El cursor solo se pinta con foco y en la fase visible del parpadeo.
fn caret_visible(focused: bool, blink_on: bool) -> bool {
    focused && blink_on
}

/// Rect del cursor de una línea: barra vertical centrada en `content` y desplazada
/// horizontalmente por `scroll`.
fn field_caret_rect(content: Rect, prefix_width: f32, scroll: f32) -> Rect {
    let height = LINE_HEIGHT.min((content.h - 4.0).max(1.0));
    let y = content.y + (content.h - height) / 2.0;
    Rect::new(content.x + prefix_width - scroll, y, CARET_W, height)
}

/// Rect del cursor de una línea del área de texto situada en `line_top`.
fn area_caret_rect(base_x: f32, line_top: f32, prefix_width: f32) -> Rect {
    Rect::new(
        base_x + prefix_width,
        line_top + 2.0,
        CARET_W,
        (LINE_HEIGHT - 4.0).max(1.0),
    )
}

/// Caja común de campo de texto: radio 10, borde de 1 DIP (`accent` a 1,5 DIP si enfocado)
/// y fondo `card`.
pub(crate) fn draw_field_box(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    focused: bool,
) -> Result<()> {
    let (border, stroke) = if focused {
        (theme.accent, FOCUS_STROKE)
    } else {
        (theme.line, 1.0)
    };
    painter.rounded_rect(rect, FIELD_RADIUS, border)?;
    let inner = Rect::new(
        rect.x + stroke,
        rect.y + stroke,
        (rect.w - stroke * 2.0).max(0.0),
        (rect.h - stroke * 2.0).max(0.0),
    );
    painter.rounded_rect(inner, (FIELD_RADIUS - stroke).max(0.0), theme.card)
}

/// Posición de byte de la frontera de carácter en o antes de `index`.
fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Frontera de carácter en o después de `index`.
fn ceil_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

/// Inicio del carácter anterior a `index` (que debe ser frontera válida).
fn prev_boundary(text: &str, index: usize) -> usize {
    let index = floor_boundary(text, index);
    if index == 0 {
        return 0;
    }
    floor_boundary(text, index - 1)
}

/// Fin del carácter siguiente a `index` (que debe ser frontera válida).
fn next_boundary(text: &str, index: usize) -> usize {
    let index = floor_boundary(text, index);
    let len = text.len();
    if index >= len {
        return len;
    }
    ceil_boundary(text, index + 1)
}

/// Inicio de la palabra anterior: salta espacios hacia atrás y luego caracteres de palabra.
fn prev_word(text: &str, index: usize) -> usize {
    let mut index = floor_boundary(text, index);
    while let Some(ch) = text[..index].chars().next_back() {
        if ch.is_whitespace() {
            index -= ch.len_utf8();
        } else {
            break;
        }
    }
    while let Some(ch) = text[..index].chars().next_back() {
        if ch.is_whitespace() {
            break;
        }
        index -= ch.len_utf8();
    }
    index
}

/// Fin de la palabra siguiente: salta espacios hacia delante y luego caracteres de palabra.
fn next_word(text: &str, index: usize) -> usize {
    let mut index = floor_boundary(text, index);
    while let Some(ch) = text[index..].chars().next() {
        if ch.is_whitespace() {
            index += ch.len_utf8();
        } else {
            break;
        }
    }
    while let Some(ch) = text[index..].chars().next() {
        if ch.is_whitespace() {
            break;
        }
        index += ch.len_utf8();
    }
    index
}

fn char_allowed(ch: char, multiline: bool) -> bool {
    if ch == '\r' || ch == '\0' {
        return false;
    }
    if ch == '\n' {
        return multiline;
    }
    !ch.is_control()
}

/// Filtra caracteres insertables (un solo modo).
fn filter_insert(text: &str, multiline: bool) -> String {
    text.chars()
        .filter(|ch| char_allowed(*ch, multiline))
        .collect()
}

/// Normaliza texto pegado: en una línea convierte saltos en espacios; en varias conserva `\n`.
fn sanitize_paste(text: &str, multiline: bool) -> String {
    if multiline {
        return filter_insert(text, true);
    }
    let mut clean = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' => clean.push(' '),
            other if char_allowed(other, false) => clean.push(other),
            _ => {}
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str) -> TextEdit {
        TextEdit::new(true).with_text(text)
    }

    #[test]
    fn insercion_basica_y_cursor() {
        let mut e = TextEdit::new(true);
        assert!(e.insert_char('h'));
        assert!(e.insert_char('o'));
        assert!(e.insert_char('l'));
        assert!(e.insert_char('a'));
        assert_eq!(e.text(), "hola");
        assert_eq!(e.cursor(), 4);
        assert!(!e.has_selection());
        assert!(!e.insert_char('\n'));
        assert!(!e.insert_char('\r'));
        assert!(!e.insert_char('\0'));
        assert_eq!(e.text(), "hola");
    }

    #[test]
    fn insertar_en_medio_y_unicode() {
        let mut e = edit("añ");
        assert_eq!(e.cursor(), "añ".len());
        assert!(e.key(Key::Left, false, false));
        assert_eq!(e.cursor(), 1);
        assert!(e.insert_char('😀'));
        assert_eq!(e.text(), "a😀ñ");
        assert_eq!(e.cursor(), 1 + 4);
        // Retroceder borra el emoji completo, no bytes sueltos.
        assert!(e.key(Key::Backspace, false, false));
        assert_eq!(e.text(), "añ");
        assert_eq!(e.cursor(), 1);
        assert!(e.insert_char('ñ'));
        assert_eq!(e.text(), "aññ");
        assert!(e.text().is_char_boundary(e.cursor()));
    }

    #[test]
    fn borrar_y_suprimir() {
        let mut e = edit("hola");
        assert!(e.key(Key::Backspace, false, false));
        assert_eq!(e.text(), "hol");
        // Suprimir al final no cambia nada.
        assert!(!e.key(Key::Delete, false, false));
        assert!(e.key(Key::Home, false, false));
        assert_eq!(e.cursor(), 0);
        assert!(!e.key(Key::Backspace, false, false));
        assert!(e.key(Key::Delete, false, false));
        assert_eq!(e.text(), "ol");
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn borrar_por_palabras_con_ctrl() {
        let mut e = edit("hola mundo cruel");
        assert!(e.key(Key::Backspace, true, false));
        assert_eq!(e.text(), "hola mundo ");
        assert!(e.key(Key::Backspace, true, false));
        assert_eq!(e.text(), "hola ");
        assert!(e.key(Key::Backspace, true, false));
        assert_eq!(e.text(), "");
        assert!(!e.key(Key::Backspace, true, false));

        let mut e = edit("uno dos tres");
        // Ctrl+Supr borra hasta el final de la palabra siguiente (sin los espacios previos).
        assert!(e.key(Key::Home, true, false));
        assert!(e.key(Key::Delete, true, false));
        assert_eq!(e.text(), " dos tres");
        assert!(e.key(Key::Delete, true, false));
        assert_eq!(e.text(), " tres");
        assert!(e.key(Key::Delete, true, false));
        assert_eq!(e.text(), "");
    }

    #[test]
    fn movimientos_home_end_y_flechas() {
        let mut e = edit("abc");
        assert!(e.key(Key::Home, false, false));
        assert_eq!(e.cursor(), 0);
        assert!(e.key(Key::Right, false, false));
        assert_eq!(e.cursor(), 1);
        assert!(e.key(Key::End, false, false));
        assert_eq!(e.cursor(), 3);
        assert!(!e.key(Key::Right, false, false));
        assert!(e.key(Key::Home, true, false));
        assert_eq!(e.cursor(), 0);
        assert!(e.key(Key::End, true, false));
        assert_eq!(e.cursor(), 3);
        // En una línea, Arriba/Abajo no hacen nada.
        assert!(!e.key(Key::Up, false, false));
        assert!(!e.key(Key::Down, false, false));
    }

    #[test]
    fn seleccion_con_shift_y_reemplazo() {
        let mut e = edit("hola");
        assert!(e.key(Key::Left, false, true));
        assert_eq!(e.selection(), Some((3, 4)));
        assert!(e.key(Key::Left, false, true));
        assert_eq!(e.selection(), Some((2, 4)));
        assert_eq!(e.copy().as_deref(), Some("la"));
        // Mayús y volver al ancla elimina la selección.
        assert!(e.key(Key::Right, false, true));
        assert!(e.key(Key::Right, false, true));
        assert!(!e.has_selection());
        // Selección hacia atrás y colapso sin Mayús al borde izquierdo.
        assert!(e.key(Key::Home, false, true));
        assert_eq!(e.selection(), Some((0, 4)));
        assert!(e.key(Key::Left, false, false));
        assert_eq!(e.cursor(), 0);
        assert!(!e.has_selection());
        // Escribir sustituye la selección.
        assert!(e.select_all());
        assert!(e.insert_char('X'));
        assert_eq!(e.text(), "X");
        assert_eq!(e.cursor(), 1);
    }

    #[test]
    fn colapso_de_seleccion_a_la_derecha() {
        let mut e = edit("hola");
        assert!(e.key(Key::Home, false, true));
        assert_eq!(e.selection(), Some((0, 4)));
        assert!(e.key(Key::Right, false, false));
        assert_eq!(e.cursor(), 4);
        assert!(!e.has_selection());
    }

    #[test]
    fn copiar_cortar_y_pegar() {
        let mut e = edit("hola mundo");
        assert_eq!(e.copy(), None);
        assert_eq!(e.cut(), None);
        assert!(e.key(Key::Home, false, false));
        for _ in 0..4 {
            assert!(e.key(Key::Right, false, true));
        }
        assert_eq!(e.selection(), Some((0, 4)));
        assert_eq!(e.copy().as_deref(), Some("hola"));
        assert_eq!(e.cut().as_deref(), Some("hola"));
        assert_eq!(e.text(), " mundo");
        assert_eq!(e.cursor(), 0);
        assert!(e.paste("adiós"));
        assert_eq!(e.text(), "adiós mundo");
        assert_eq!(e.cursor(), "adiós".len());
        assert!(!e.paste(""));
    }

    #[test]
    fn pegar_en_una_linea_convierte_saltos() {
        let mut e = TextEdit::new(true);
        assert!(e.paste("uno\r\ndos\ntres"));
        assert_eq!(e.text(), "uno dos tres");
        // Los controles no imprimibles se descartan.
        assert!(e.paste("x\u{0007}y\u{0000}z"));
        assert_eq!(e.text(), "uno dos tresxyz");
        // Un salto suelto se convierte en espacio; solo retornos no insertan nada.
        assert!(e.paste("\r\n"));
        assert_eq!(e.text(), "uno dos tresxyz ");
        assert!(!e.paste("\r"));
        let e = TextEdit::new(true).with_text("a\nb");
        assert_eq!(e.text(), "a b");
        assert_eq!(e.cursor(), 3);
    }

    #[test]
    fn insert_str_filtra_y_pega_en_multilinea() {
        let mut e = TextEdit::new(false);
        assert!(e.insert_str("línea 1\nlínea 2"));
        assert_eq!(e.text(), "línea 1\nlínea 2");
        assert!(e.paste("\n\r\nfin"));
        assert_eq!(e.text(), "línea 1\nlínea 2\n\nfin");
        assert!(!e.insert_str("\r"));
    }

    #[test]
    fn multilinea_enter_y_navegacion_vertical() {
        let mut e = TextEdit::new(false).with_text("abc\nde\nfghij");
        assert_eq!(e.cursor(), 12);
        // Desde el final de "fghij" sube a "de" manteniendo la columna 5, limitada a 2.
        assert!(e.key(Key::Up, false, false));
        assert_eq!(e.cursor(), 6); // final de "de"
        assert!(e.key(Key::Up, false, false));
        assert_eq!(e.cursor(), 2); // columna 2 de "abc"
        // Ya en la primera línea no se mueve.
        assert!(!e.key(Key::Up, false, false));
        assert!(e.key(Key::Down, false, false));
        assert_eq!(e.cursor(), 6);
        assert!(e.key(Key::Down, false, false));
        assert_eq!(e.cursor(), 9); // columna 2 de "fghij"
        assert!(!e.key(Key::Down, false, false));

        // Columna por caracteres con Unicode.
        let mut e = TextEdit::new(false).with_text("ñ😀x\nab");
        assert!(e.key(Key::Home, false, false));
        assert!(e.key(Key::End, false, false));
        assert!(e.key(Key::Home, true, false));
        assert!(e.key(Key::Right, false, false));
        assert!(e.key(Key::Right, false, false)); // tras "ñ😀"
        assert!(e.key(Key::Down, false, false));
        assert_eq!(&e.text()[e.cursor()..], ""); // "ab" solo tiene 2 columnas
        assert_eq!(e.cursor(), e.text().len());

        // Enter inserta salto; en una línea no.
        let mut e = TextEdit::new(false).with_text("a");
        assert!(e.key(Key::Enter, false, false));
        assert_eq!(e.text(), "a\n");
        assert!(e.key(Key::Up, false, false));
        assert_eq!(e.cursor(), 0); // la segunda línea está vacía: columna 0 de "a"
        let mut simple = TextEdit::new(true).with_text("a");
        assert!(!simple.key(Key::Enter, false, false));
        assert_eq!(simple.text(), "a");
    }

    #[test]
    fn seleccion_vertical_con_shift() {
        let mut e = TextEdit::new(false).with_text("abc\ndef");
        assert!(e.key(Key::Home, true, false));
        assert!(e.key(Key::Right, false, true));
        assert!(e.key(Key::Right, false, true));
        assert_eq!(e.selection(), Some((0, 2)));
        // Mayús+Abajo extiende desde el ancla 0 hasta la columna 2 de la línea siguiente.
        assert!(e.key(Key::Down, false, true));
        assert_eq!(e.selection(), Some((0, 6)));
        assert!(e.copy().as_deref().unwrap().contains('\n'));
    }

    #[test]
    fn home_end_por_lineas() {
        let mut e = TextEdit::new(false).with_text("abc\ndef\nghi");
        assert!(e.key(Key::Home, false, false));
        assert_eq!(e.cursor(), 8);
        assert!(e.key(Key::End, false, false));
        assert_eq!(e.cursor(), 11);
        assert!(e.key(Key::Home, true, false));
        assert_eq!(e.cursor(), 0);
        assert!(e.key(Key::End, true, false));
        assert_eq!(e.cursor(), 11);
    }

    #[test]
    fn deshacer_y_rehacer() {
        let mut e = TextEdit::new(true);
        assert!(!e.undo());
        assert!(!e.redo());
        e.insert_str("hola");
        e.insert_char('!');
        assert_eq!(e.text(), "hola!");
        assert!(e.undo());
        assert_eq!(e.text(), "hola");
        assert_eq!(e.cursor(), 4);
        assert!(e.undo());
        assert_eq!(e.text(), "");
        assert_eq!(e.cursor(), 0);
        assert!(!e.undo());
        assert!(e.redo());
        assert_eq!(e.text(), "hola");
        // Editar tras deshacer limpia el rehacer.
        assert!(e.insert_char('x'));
        assert!(!e.redo());
        assert!(e.undo());
        assert!(e.undo());
        assert_eq!(
            e.text(),
            "",
            "el historial conserva el estado anterior a 'hola'"
        );
    }

    #[test]
    fn deshacer_incluye_borrado_corte_y_limpiar() {
        let mut e = edit("hola mundo");
        assert!(e.select_all());
        assert!(e.cut().is_some());
        assert_eq!(e.text(), "");
        assert!(e.undo());
        assert_eq!(e.text(), "hola mundo");
        assert!(e.clear());
        assert_eq!(e.text(), "");
        assert!(!e.clear());
        assert!(e.undo());
        assert_eq!(e.text(), "hola mundo");
        // set_text reinicia el historial.
        e.set_text("nuevo");
        assert!(!e.undo());
        assert_eq!(e.text(), "nuevo");
        assert_eq!(e.cursor(), 5);
    }

    #[test]
    fn el_cursor_se_limita_al_deshacer() {
        let mut e = edit("abc");
        e.insert_char('d');
        assert_eq!(e.cursor(), 4);
        assert!(e.undo());
        assert_eq!(e.cursor(), 3);
        assert_eq!(e.text(), "abc");
    }

    #[test]
    fn movimientos_por_palabras_con_ctrl() {
        let mut e = edit("uno dos  tres");
        assert!(e.key(Key::Left, true, false));
        assert_eq!(e.cursor(), 9);
        assert!(e.key(Key::Left, true, false));
        assert_eq!(e.cursor(), 4);
        assert!(e.key(Key::Left, true, false));
        assert_eq!(e.cursor(), 0);
        assert!(!e.key(Key::Left, true, false));
        assert!(e.key(Key::Right, true, false));
        assert_eq!(e.cursor(), 3);
        assert!(e.key(Key::Right, true, false));
        assert_eq!(e.cursor(), 7);
        assert!(e.key(Key::Right, true, false));
        assert_eq!(e.cursor(), 13);
    }

    #[test]
    fn seleccion_normalizada_y_sin_texto() {
        let mut e = TextEdit::new(false);
        assert!(!e.select_all());
        assert!(!e.has_selection());
        assert_eq!(e.copy(), None);
        e.insert_char('a');
        assert!(e.select_all());
        // Mayús+Izquierda desde el final tras seleccionar todo mantiene selección parcial.
        assert!(e.key(Key::Left, false, true));
        assert_eq!(e.selection(), None);
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn cursor_visible_en_campo_y_area() {
        assert!(caret_visible(true, true));
        assert!(!caret_visible(true, false));
        assert!(!caret_visible(false, true));
        assert!(!caret_visible(false, false));

        let content = Rect::new(11.0, 11.0, 200.0, 36.0);
        // Campo vacío: el cursor queda al inicio del contenido.
        let vacio = field_caret_rect(content, 0.0, 0.0);
        assert_eq!(vacio.x, content.x);
        assert_eq!(vacio.w, CARET_W);
        assert!((1.5..=2.0).contains(&vacio.w));
        assert_eq!(vacio.h, LINE_HEIGHT);
        assert!(vacio.y >= content.y && vacio.y + vacio.h <= content.y + content.h);
        // Al final del texto, con scroll, el cursor sigue dentro del campo.
        let fin = field_caret_rect(content, 120.0, 30.0);
        assert_eq!(fin.x, content.x + 90.0);
        assert_eq!(fin.y, vacio.y);
        // Área de texto: primera línea vacía y fin de una línea con contenido.
        let area_vacia = area_caret_rect(40.0, 100.0, 0.0);
        assert_eq!(area_vacia.x, 40.0);
        assert_eq!(area_vacia.w, CARET_W);
        assert_eq!(area_vacia.y, 102.0);
        assert_eq!(area_vacia.h, LINE_HEIGHT - 4.0);
        let area_fin = area_caret_rect(40.0, 120.0, 55.0);
        assert_eq!(area_fin.x, 95.0);
        assert_eq!(area_fin.y, 122.0);
        assert_eq!(area_fin.h, LINE_HEIGHT - 4.0);
    }

    #[test]
    fn campo_y_area_se_construyen() {
        let f = TextField::with_text(true, "abc");
        assert_eq!(f.edit.text(), "abc");
        assert!(f.blink_on);
        assert_eq!(f.scroll, 0.0);
        let mut a = TextArea::with_text("x\ny");
        assert!(a.edit.multiline());
        a.scroll_by(30.0);
        assert_eq!(a.scroll_y, 30.0);
        a.scroll_by(-100.0);
        assert_eq!(a.scroll_y, 0.0);
        let a = TextArea::default();
        assert!(a.edit.is_empty());
    }
}

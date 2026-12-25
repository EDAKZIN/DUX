//! Panel de Notas: lista con busqueda y editor con autoguardado.
//!
//! Regiones de hit-test registradas:
//! - `notes.new`: boton "+ Nueva nota".
//! - `notes.search`: caja de busqueda.
//! - `notes.item`: fila de la lista (`extra` = indice en la lista filtrada).
//! - `notes.title`, `notes.body`: campos del editor.
//! - `notes.pin`, `notes.delete`: acciones de la nota seleccionada.
//!
//! El cursor queda fijo (`blink_on = true`) para no depender de un temporizador.
//! El borrado es de doble clic logico: el primer clic arma `confirm_delete` y el
//! segundo sobre el mismo boton elimina; cualquier otra accion lo limpia.

use std::time::{SystemTime, UNIX_EPOCH};

use dux_core::i18n;
use dux_ui::form::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
};
use dux_ui::input::{Key, TextArea, TextEdit, TextField};
use dux_ui::list::{ListState, draw_list};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Rgba, Theme};

use crate::NoteStore;

/// Boton de nota nueva.
pub const NEW_NOTE: &str = "notes.new";
/// Caja de busqueda.
pub const SEARCH: &str = "notes.search";
/// Fila de la lista (`extra` = indice en la lista filtrada).
pub const ITEM: &str = "notes.item";
/// Campo de titulo de la nota seleccionada.
pub const TITLE: &str = "notes.title";
/// Campo de cuerpo de la nota seleccionada.
pub const BODY: &str = "notes.body";
/// Boton fijar/desfijar la nota seleccionada.
pub const PIN: &str = "notes.pin";
/// Boton eliminar la nota seleccionada (doble clic).
pub const DELETE: &str = "notes.delete";

const VK_A: u32 = 0x41;
const VK_Y: u32 = 0x59;
const VK_Z: u32 = 0x5A;

const PAD: f32 = 24.0;
const CONTENT_TOP: f32 = 82.0;
const LIST_GAP: f32 = 18.0;
const SEARCH_H: f32 = 34.0;
const SEARCH_GAP: f32 = 10.0;
const ROW_H: f32 = 56.0;
const FOOTER_SPACE: f32 = 36.0;
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 6.0;
const EMBED_LIST_GAP: f32 = 12.0;
const EMBED_ROW_H: f32 = 44.0;
const EMBED_FOOTER_H: f32 = 16.0;
/// Por debajo de este ancho embebido se oculta la lista y su busqueda.
const EMBED_SPLIT_MIN: f32 = 480.0;
const ICON_PIN: &str = "\u{E718}";
const ICON_DELETE: &str = "\u{E74D}";
const ICON_NOTES: &str = "\u{E70F}";

/// En modo embebido la lista solo se muestra si cabe junto al editor.
fn embed_shows_list(width: f32) -> bool {
    width >= EMBED_SPLIT_MIN
}

/// Color opaco que aproxima `glass_strong` sobre el fondo de la isla. Los campos dibujan
/// su borde bajo el relleno, asi que el relleno debe taparlo (no puede ser translucido).
fn glass_fill(theme: &Theme) -> Rgba {
    let base = theme.window;
    let top = theme.glass_strong;
    let a = u32::from(top.3);
    let inv = 255 - a;
    Rgba(
        ((u32::from(top.0) * a + u32::from(base.0) * inv) / 255) as u8,
        ((u32::from(top.1) * a + u32::from(base.1) * inv) / 255) as u8,
        ((u32::from(top.2) * a + u32::from(base.2) * inv) / 255) as u8,
        255,
    )
}

/// Tarjeta: opaca en ventana y de vidrio con borde interior en modo embebido.
fn draw_card(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, embedded: bool) -> Result<()> {
    if embedded {
        painter.rounded_rect(rect, 14.0, theme.line)?;
        let inner = Rect::new(
            rect.x + 1.0,
            rect.y + 1.0,
            (rect.w - 2.0).max(0.0),
            (rect.h - 2.0).max(0.0),
        );
        painter.rounded_rect(inner, 13.0, theme.glass)
    } else {
        painter.rounded_rect(rect, 16.0, theme.card)
    }
}

/// Accion que la app debe ejecutar tras un clic del panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelAction {
    /// Copiar el texto indicado al portapapeles.
    Copy(String),
    /// Abrir una ruta o URL; reservado, este panel hoy no lo emite.
    Open(String),
}

/// Campo enfocado del panel de notas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesFocus {
    Search,
    Title,
    Body,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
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

/// Panel de Notas con su almacen abierto.
pub struct NotesPanel {
    store: NoteStore,
    search: TextField,
    title: TextField,
    body: TextArea,
    focus: Option<NotesFocus>,
    selected_id: Option<String>,
    visible_ids: Vec<String>,
    list_state: ListState,
    confirm_delete: Option<String>,
    error: Option<String>,
    regions: Vec<Region>,
    list_rect: Rect,
    list_row_h: f32,
}

impl NotesPanel {
    /// Crea el panel con el almacen ya abierto y selecciona la primera nota visible.
    pub fn new(store: NoteStore) -> Self {
        let mut panel = Self {
            store,
            search: TextField::new(true),
            title: TextField::new(true),
            body: TextArea::new(),
            focus: None,
            selected_id: None,
            visible_ids: Vec::new(),
            list_state: ListState::new(),
            confirm_delete: None,
            error: None,
            regions: Vec::new(),
            list_rect: Rect::default(),
            list_row_h: ROW_H,
        };
        // Cursor fijo para no depender de un temporizador de parpadeo.
        panel.search.blink_on = true;
        panel.title.blink_on = true;
        panel.body.blink_on = true;
        panel.refresh_visible();
        panel.focus = Some(if panel.selected_id.is_some() {
            NotesFocus::Title
        } else {
            NotesFocus::Search
        });
        panel
    }

    /// Devuelve el almacen para guardar o cerrar la vista.
    pub fn into_store(self) -> NoteStore {
        self.store
    }

    pub fn store(&self) -> &NoteStore {
        &self.store
    }

    pub fn focus(&self) -> Option<NotesFocus> {
        self.focus
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected_id.as_deref()
    }

    /// Ids de las notas visibles (resultado del filtro de busqueda, en orden del almacen).
    pub fn visible_ids(&self) -> &[String] {
        &self.visible_ids
    }

    /// Crea una nota vacia, limpia la busqueda y la deja seleccionada.
    pub fn new_note(&mut self) -> bool {
        self.confirm_delete = None;
        match self.store.add("", "", now_ms()) {
            Ok(note) => {
                self.error = None;
                if self.search.edit.clear() {
                    self.search.scroll = 0.0;
                }
                self.selected_id = Some(note.id);
                self.refresh_visible();
                self.list_state.scroll_to(
                    self.selected_index().unwrap_or(0),
                    ROW_H,
                    self.visible_ids.len(),
                    self.list_rect.h,
                );
                self.load_editor();
                self.focus = Some(NotesFocus::Title);
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("notes.save_error"), error));
                false
            }
        }
    }

    /// Selecciona la nota en la posicion `index` de la lista filtrada.
    /// Devuelve si cambio la seleccion.
    pub fn select(&mut self, index: usize) -> bool {
        let Some(id) = self.visible_ids.get(index).cloned() else {
            return false;
        };
        self.confirm_delete = None;
        if self.selected_id.as_deref() == Some(id.as_str()) {
            self.list_state.selected = Some(index);
            return false;
        }
        self.selected_id = Some(id);
        self.list_state.selected = Some(index);
        self.load_editor();
        true
    }

    /// Actualiza el texto de busqueda y filtra en vivo. Devuelve si cambio algo.
    pub fn set_search(&mut self, query: &str) -> bool {
        let query_changed = self.search.edit.text() != query;
        if query_changed {
            self.search.edit.set_text(query);
            self.search.scroll = 0.0;
        }
        self.confirm_delete = None;
        let previous_ids = self.visible_ids.clone();
        let selection_changed = self.refresh_visible();
        query_changed || selection_changed || previous_ids != self.visible_ids
    }

    /// Alterna el estado fijado de la nota seleccionada.
    pub fn toggle_pin_selected(&mut self) -> bool {
        let Some(id) = self.selected_id.clone() else {
            return false;
        };
        self.confirm_delete = None;
        match self.store.toggle_pin(&id) {
            Ok(_) => {
                self.error = None;
                self.refresh_visible();
                self.list_state.scroll_to(
                    self.selected_index().unwrap_or(0),
                    ROW_H,
                    self.visible_ids.len(),
                    self.list_rect.h,
                );
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("notes.save_error"), error));
                false
            }
        }
    }

    /// Borrado en dos pasos de la nota seleccionada: el primer clic solo arma la
    /// confirmacion (devuelve `false`); el segundo elimina y devuelve `true`.
    pub fn delete_selected(&mut self) -> bool {
        let Some(id) = self.selected_id.clone() else {
            return false;
        };
        if self.confirm_delete.as_deref() != Some(id.as_str()) {
            self.confirm_delete = Some(id);
            return false;
        }
        self.confirm_delete = None;
        let index_before = self.selected_index().unwrap_or(0);
        match self.store.delete(&id) {
            Ok(true) => {
                self.error = None;
                self.visible_ids = self
                    .store
                    .search(self.search.edit.text())
                    .into_iter()
                    .map(|note| note.id.clone())
                    .collect();
                self.selected_id = if self.visible_ids.is_empty() {
                    None
                } else {
                    Some(self.visible_ids[index_before.min(self.visible_ids.len() - 1)].clone())
                };
                self.list_state.selected = self.selected_index();
                self.load_editor();
                if self.selected_id.is_none() {
                    self.focus = Some(NotesFocus::Search);
                }
                true
            }
            Ok(false) => false,
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("notes.save_error"), error));
                false
            }
        }
    }

    /// Dibuja la vista completa en `size` DIPs y recalcula las regiones.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_body(painter, theme, size, false)
    }

    /// Dibuja solo el contenido dentro de la isla (sin fondo ni cabecera) en modo compacto.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        self.draw_body(painter, theme, size, true)
    }

    /// Verdadero si hay un campo de texto enfocado.
    pub fn is_typing(&self) -> bool {
        self.focus.is_some()
    }

    /// Enciende o apaga el cursor de los campos de texto (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.search.blink_on = on;
        self.title.blink_on = on;
        self.body.blink_on = on;
    }

    fn draw_body(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Result<()> {
        let (width, height) = size;
        self.regions.clear();
        self.list_state.selected = self.selected_index();

        // En modo embebido los campos usan un vidrio oscuro en vez de tarjeta opaca.
        let field_theme = if embedded {
            Theme {
                card: glass_fill(theme),
                ..*theme
            }
        } else {
            *theme
        };
        let pad = if embedded { EMBED_PAD } else { PAD };
        let new_label = i18n::t("notes.new");
        let mut search_rect: Option<Rect> = None;
        let mut list_card: Option<Rect> = None;
        let mut editor_card: Option<Rect> = None;
        let footer_rect: Rect;

        if embedded {
            let content_w = (width - pad * 2.0).max(0.0);
            if content_w < 120.0 || height < 76.0 {
                return Ok(());
            }
            let top = EMBED_TOP;
            let row_h = 30.0;
            let show_list = embed_shows_list(width);
            let list_w = if show_list {
                (content_w * 0.34).clamp(196.0, 224.0).min(content_w * 0.42)
            } else {
                0.0
            };
            let editor_x = if show_list {
                pad + list_w + EMBED_LIST_GAP
            } else {
                pad
            };
            let editor_w = if show_list {
                (content_w - list_w - EMBED_LIST_GAP).max(0.0)
            } else {
                content_w
            };

            // Fila superior: busqueda a la izquierda y boton de nota nueva a la derecha.
            let new_w = (painter.measure_text(&new_label, 12.5, 600) + 30.0).clamp(104.0, 160.0);
            let new_rect = Rect::new(
                (width - pad - new_w).max(pad),
                top,
                new_w.min(content_w),
                row_h,
            );
            if new_rect.w > 20.0 {
                widgets::button(painter, theme, NEW_NOTE, new_rect, &new_label, true)?;
                self.regions.push(Region {
                    id: NEW_NOTE,
                    rect: new_rect,
                    extra: 0,
                });
            }
            if show_list && list_w > 40.0 {
                search_rect = Some(Rect::new(pad, top, list_w, row_h));
                list_card = Some(Rect::new(pad, top + row_h + 8.0, list_w, 0.0));
            }
            let content_top = top + row_h + 8.0;
            let footer_y = (height - 10.0 - EMBED_FOOTER_H).max(content_top + 20.0);
            let content_bottom = (footer_y - 4.0).max(content_top);
            if let Some(card) = list_card.as_mut() {
                card.h = (content_bottom - content_top).max(0.0);
            }
            if editor_w >= 100.0 && content_bottom > content_top {
                editor_card = Some(Rect::new(
                    editor_x,
                    content_top,
                    editor_w,
                    content_bottom - content_top,
                ));
            }
            footer_rect = Rect::new(editor_x, footer_y, editor_w, EMBED_FOOTER_H);
        } else {
            // Cabecera.
            let icon_rect = Rect::new(PAD, 20.0, 30.0, 30.0);
            painter.rounded_rect(icon_rect, 9.0, theme.accent_soft)?;
            painter.icon(ICON_NOTES, icon_rect, 15.0, theme.accent, Align::Center)?;
            let title_w = (width - PAD * 2.0 - 44.0).max(0.0);
            painter.text(
                &i18n::t("notes.title"),
                Rect::new(PAD + 42.0, 14.0, title_w, 36.0),
                TextStyle::new(26.0, 700, theme.text, Align::Left),
            )?;
            painter.text(
                &i18n::t("notes.subtitle"),
                Rect::new(PAD + 42.0, 50.0, title_w, 18.0),
                TextStyle::new(12.5, 400, theme.muted, Align::Left),
            )?;

            // Boton "+ Nueva nota".
            let new_w = (painter.measure_text(&new_label, 13.0, 600) + 36.0).clamp(112.0, 190.0);
            let new_rect = Rect::new(
                (width - PAD - new_w).max(PAD),
                24.0,
                new_w.min((width - PAD * 2.0).max(0.0)),
                32.0,
            );
            if new_rect.w > 20.0 {
                widgets::button(painter, theme, NEW_NOTE, new_rect, &new_label, true)?;
                self.regions.push(Region {
                    id: NEW_NOTE,
                    rect: new_rect,
                    extra: 0,
                });
            }

            let content_w = (width - PAD * 2.0).max(0.0);
            let content_bottom = (height - FOOTER_SPACE).max(CONTENT_TOP);
            if content_w < 120.0 || content_bottom <= CONTENT_TOP {
                return Ok(());
            }
            let list_w = (content_w * 0.4).clamp(200.0, 260.0).min(content_w);
            let editor_x = PAD + list_w + LIST_GAP;
            let editor_w = (content_w - list_w - LIST_GAP).max(0.0);
            search_rect = Some(Rect::new(PAD, CONTENT_TOP, list_w, SEARCH_H));
            list_card = Some(Rect::new(
                PAD,
                CONTENT_TOP + SEARCH_H + SEARCH_GAP,
                list_w,
                (content_bottom - (CONTENT_TOP + SEARCH_H + SEARCH_GAP)).max(0.0),
            ));
            if editor_w >= 100.0 && content_bottom > CONTENT_TOP {
                editor_card = Some(Rect::new(
                    editor_x,
                    CONTENT_TOP,
                    editor_w,
                    content_bottom - CONTENT_TOP,
                ));
            }
            let status_x = if editor_w >= 100.0 { editor_x } else { PAD };
            let status_w = if editor_w >= 100.0 {
                editor_w
            } else {
                content_w
            };
            footer_rect = Rect::new(status_x, height - 28.0, status_w, 18.0);
        }

        // Columna izquierda: busqueda.
        if let Some(search_rect) = search_rect {
            let placeholder = i18n::t("notes.search.placeholder");
            self.search.draw(
                painter,
                &field_theme,
                SEARCH,
                search_rect,
                self.focus == Some(NotesFocus::Search),
                Some(&placeholder),
            )?;
            self.regions.push(Region {
                id: SEARCH,
                rect: search_rect,
                extra: 0,
            });
        }

        // Columna izquierda: lista.
        if let Some(card) = list_card
            && card.h > 8.0
        {
            draw_card(painter, theme, card, embedded)?;
            let inset = if embedded { 5.0 } else { 6.0 };
            let list_inner = Rect::new(
                card.x + inset,
                card.y + inset,
                (card.w - inset * 2.0).max(0.0),
                (card.h - inset * 2.0).max(0.0),
            );
            self.list_rect = list_inner;
            let list_row_h = if embedded { EMBED_ROW_H } else { ROW_H };
            self.list_row_h = list_row_h;

            let untitled = i18n::t("notes.untitled");
            let rows: Vec<(bool, String, String, bool)> = self
                .visible_ids
                .iter()
                .filter_map(|id| self.store.get(id))
                .map(|note| {
                    let is_untitled = note.title.trim().is_empty();
                    let title = if is_untitled {
                        untitled.clone()
                    } else {
                        note.title.clone()
                    };
                    (is_untitled, title, note.preview(), note.pinned)
                })
                .collect();

            if rows.is_empty() {
                let text = if self.search.edit.is_empty() {
                    i18n::t("notes.empty")
                } else {
                    i18n::t("notes.empty_search")
                };
                painter.text(
                    &text,
                    Rect::new(
                        list_inner.x,
                        list_inner.y + (list_inner.h - 24.0) / 2.0,
                        list_inner.w,
                        24.0,
                    ),
                    TextStyle::new(
                        if embedded { 12.0 } else { 12.5 },
                        400,
                        theme.muted,
                        Align::Center,
                    ),
                )?;
            } else {
                let title_size = if embedded { 13.0 } else { 13.5 };
                let preview_size = if embedded { 11.0 } else { 11.5 };
                let list_state = &mut self.list_state;
                let regions = &mut self.regions;
                draw_list(
                    painter,
                    theme,
                    list_state,
                    ITEM,
                    list_inner,
                    rows.len(),
                    list_row_h,
                    |painter, row, index, selected| {
                        let (is_untitled, title, preview, pinned) = &rows[index];
                        if selected {
                            if embedded {
                                painter.rounded_rect(
                                    Rect::new(
                                        row.x + 2.0,
                                        row.y + 2.0,
                                        (row.w - 4.0).max(0.0),
                                        (row.h - 4.0).max(0.0),
                                    ),
                                    9.0,
                                    theme.glass_strong,
                                )?;
                                // Barra lateral en el acento del modulo.
                                painter.rounded_rect(
                                    Rect::new(row.x + 3.0, row.y + (row.h - 18.0) / 2.0, 3.0, 18.0),
                                    1.5,
                                    theme.accent,
                                )?;
                            } else {
                                painter.rounded_rect(
                                    Rect::new(
                                        row.x + 2.0,
                                        row.y + 3.0,
                                        (row.w - 4.0).max(0.0),
                                        (row.h - 6.0).max(0.0),
                                    ),
                                    10.0,
                                    theme.accent_soft,
                                )?;
                            }
                        }
                        let pin_w = if *pinned {
                            if embedded { 16.0 } else { 18.0 }
                        } else {
                            0.0
                        };
                        let text_x = row.x + 12.0;
                        let text_w = (row.w - 12.0 - 12.0 - pin_w).max(0.0);
                        let color = if *is_untitled {
                            theme.muted
                        } else {
                            theme.text
                        };
                        let title_rect = if embedded {
                            Rect::new(text_x, row.y + 5.0, text_w, 18.0)
                        } else {
                            Rect::new(text_x, row.y + 8.0, text_w, 20.0)
                        };
                        painter.text(
                            title,
                            title_rect,
                            TextStyle::new(title_size, 600, color, Align::Left),
                        )?;
                        if !preview.is_empty() {
                            let preview_rect = if embedded {
                                Rect::new(text_x, row.y + 23.0, text_w, 14.0)
                            } else {
                                Rect::new(text_x, row.y + 28.0, text_w, 16.0)
                            };
                            painter.text(
                                preview,
                                preview_rect,
                                TextStyle::new(preview_size, 400, theme.muted, Align::Left),
                            )?;
                        }
                        if *pinned {
                            let pin_rect = if embedded {
                                Rect::new(row.x + row.w - 24.0, row.y, 16.0, row.h)
                            } else {
                                Rect::new(row.x + row.w - 26.0, row.y, 18.0, row.h)
                            };
                            painter.icon(ICON_PIN, pin_rect, 11.0, theme.accent, Align::Center)?;
                        }
                        let visible_top = row.y.max(list_inner.y);
                        let visible_bottom = (row.y + row.h).min(list_inner.y + list_inner.h);
                        if visible_bottom > visible_top {
                            regions.push(Region {
                                id: ITEM,
                                rect: Rect::new(
                                    row.x,
                                    visible_top,
                                    row.w,
                                    visible_bottom - visible_top,
                                ),
                                extra: index as u64,
                            });
                        }
                        Ok(())
                    },
                )?;
            }
        }

        // Columna derecha: editor.
        if let Some(card) = editor_card {
            draw_card(painter, theme, card, embedded)?;
            let selected = self
                .selected_id
                .as_ref()
                .and_then(|id| self.store.get(id))
                .cloned();
            if let Some(note) = selected {
                let pad = if embedded { 12.0 } else { 16.0 };
                let inner_x = card.x + pad;
                let inner_w = (card.w - pad * 2.0).max(0.0);
                let row_y = card.y + pad;
                let row_h = if embedded { 32.0 } else { 38.0 };
                let btn = if embedded { 30.0 } else { 36.0 };
                let btn_gap = if embedded { 6.0 } else { 8.0 };
                let btn_radius = if embedded { 9.0 } else { 10.0 };
                let btn_text_gap = if embedded { 8.0 } else { 10.0 };
                let icon_size = if embedded { 13.0 } else { 14.0 };

                let delete_rect = Rect::new(inner_x + inner_w - btn, row_y + 1.0, btn, btn);
                let pin_rect = Rect::new(delete_rect.x - btn_gap - btn, row_y + 1.0, btn, btn);
                let title_rect = Rect::new(
                    inner_x,
                    row_y,
                    (pin_rect.x - btn_text_gap - inner_x).max(0.0),
                    row_h,
                );

                let title_placeholder = i18n::t("notes.title.placeholder");
                if title_rect.w > 10.0 {
                    self.title.draw(
                        painter,
                        &field_theme,
                        TITLE,
                        title_rect,
                        self.focus == Some(NotesFocus::Title),
                        Some(&title_placeholder),
                    )?;
                    self.regions.push(Region {
                        id: TITLE,
                        rect: title_rect,
                        extra: 0,
                    });
                }

                let confirming = self.confirm_delete.as_deref() == Some(note.id.as_str());
                let pin_fill = if note.pinned {
                    theme.accent_soft
                } else {
                    theme.glass_strong
                };
                painter.rounded_rect(pin_rect, btn_radius, pin_fill)?;
                painter.icon(
                    ICON_PIN,
                    pin_rect,
                    icon_size,
                    if note.pinned {
                        theme.accent
                    } else {
                        theme.muted
                    },
                    Align::Center,
                )?;
                self.regions.push(Region {
                    id: PIN,
                    rect: pin_rect,
                    extra: 0,
                });
                painter.region(PIN, pin_rect);

                let delete_fill = if confirming {
                    theme.danger
                } else {
                    theme.glass_strong
                };
                painter.rounded_rect(delete_rect, btn_radius, delete_fill)?;
                painter.icon(
                    ICON_DELETE,
                    delete_rect,
                    icon_size,
                    if confirming {
                        theme.on_accent
                    } else {
                        theme.muted
                    },
                    Align::Center,
                )?;
                self.regions.push(Region {
                    id: DELETE,
                    rect: delete_rect,
                    extra: 0,
                });
                painter.region(DELETE, delete_rect);

                let body_top = row_y + row_h + if embedded { 10.0 } else { 12.0 };
                let body_rect = Rect::new(
                    inner_x,
                    body_top,
                    inner_w,
                    (card.y + card.h - pad - body_top).max(0.0),
                );
                if body_rect.h > 4.0 {
                    let body_placeholder = i18n::t("notes.body.placeholder");
                    self.body.draw(
                        painter,
                        &field_theme,
                        BODY,
                        body_rect,
                        self.focus == Some(NotesFocus::Body),
                        Some(&body_placeholder),
                    )?;
                    self.regions.push(Region {
                        id: BODY,
                        rect: body_rect,
                        extra: 0,
                    });
                }
            } else {
                painter.text(
                    &i18n::t("notes.empty_editor"),
                    Rect::new(
                        card.x + 16.0,
                        card.y + (card.h - 24.0) / 2.0,
                        (card.w - 32.0).max(0.0),
                        24.0,
                    ),
                    TextStyle::new(
                        if embedded { 12.0 } else { 12.5 },
                        400,
                        theme.muted,
                        Align::Center,
                    ),
                )?;
            }
        }

        // Pie: confirmacion de borrado, error de guardado o aviso de autoguardado.
        let status_size = if embedded { 11.0 } else { 11.5 };
        if self.confirm_delete.is_some() {
            painter.text(
                &i18n::t("notes.delete.confirm"),
                footer_rect,
                TextStyle::new(
                    if embedded { 11.0 } else { 12.0 },
                    600,
                    theme.danger,
                    Align::Left,
                ),
            )?;
        } else if let Some(error) = &self.error {
            painter.text(
                error,
                footer_rect,
                TextStyle::new(status_size, 500, theme.danger, Align::Left),
            )?;
        }
        Ok(())
    }

    /// Atiende un clic usando las regiones del ultimo `draw`.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let hit = self.hit(x, y);
        let Some(region) = hit else {
            self.confirm_delete = None;
            return None;
        };
        if region.id != DELETE && self.confirm_delete.is_some() {
            self.confirm_delete = None;
        }
        match region.id {
            NEW_NOTE => {
                self.new_note();
            }
            SEARCH => self.focus_from_click(NotesFocus::Search),
            ITEM => {
                self.select(region.extra as usize);
            }
            TITLE => self.focus_from_click(NotesFocus::Title),
            BODY => self.focus_from_click(NotesFocus::Body),
            PIN => {
                self.toggle_pin_selected();
            }
            DELETE => {
                self.delete_selected();
            }
            _ => {}
        }
        None
    }

    /// Aplica una tecla virtual Win32 al campo enfocado.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if vk == VK_TAB {
            return self.cycle_focus(!shift);
        }
        let Some(focus) = self.focus else {
            return false;
        };
        if focus != NotesFocus::Search && self.selected_id.is_none() {
            return false;
        }
        if focus == NotesFocus::Title && vk == VK_RETURN {
            if self.focus == Some(NotesFocus::Body) {
                return false;
            }
            self.confirm_delete = None;
            self.focus = Some(NotesFocus::Body);
            return true;
        }
        let changed = {
            let edit: &mut TextEdit = match focus {
                NotesFocus::Search => &mut self.search.edit,
                NotesFocus::Title => &mut self.title.edit,
                NotesFocus::Body => &mut self.body.edit,
            };
            if ctrl {
                match vk {
                    VK_A => {
                        let before = edit.selection();
                        edit.select_all();
                        before != edit.selection()
                    }
                    VK_Z => {
                        if shift {
                            edit.redo()
                        } else {
                            edit.undo()
                        }
                    }
                    VK_Y => edit.redo(),
                    _ => match map_key(vk) {
                        Some(key) => edit.key(key, ctrl, shift),
                        None => false,
                    },
                }
            } else {
                match map_key(vk) {
                    Some(key) => edit.key(key, ctrl, shift),
                    None => false,
                }
            }
        };
        if !changed {
            return false;
        }
        self.confirm_delete = None;
        match focus {
            NotesFocus::Search => {
                self.refresh_visible();
            }
            NotesFocus::Title | NotesFocus::Body => self.save_editor(),
        }
        true
    }

    /// Inserta un caracter en el campo enfocado.
    pub fn char_input(&mut self, ch: char) -> bool {
        self.confirm_delete = None;
        let Some(focus) = self.focus else {
            return false;
        };
        if focus != NotesFocus::Search && self.selected_id.is_none() {
            return false;
        }
        let changed = match focus {
            NotesFocus::Search => self.search.edit.insert_char(ch),
            NotesFocus::Title => self.title.edit.insert_char(ch),
            NotesFocus::Body => self.body.edit.insert_char(ch),
        };
        if !changed {
            return false;
        }
        match focus {
            NotesFocus::Search => {
                self.refresh_visible();
            }
            NotesFocus::Title | NotesFocus::Body => self.save_editor(),
        }
        true
    }

    /// Pega texto en el campo enfocado.
    pub fn paste(&mut self, text: &str) -> bool {
        self.confirm_delete = None;
        let Some(focus) = self.focus else {
            return false;
        };
        if focus != NotesFocus::Search && self.selected_id.is_none() {
            return false;
        }
        let changed = match focus {
            NotesFocus::Search => self.search.edit.paste(text),
            NotesFocus::Title => self.title.edit.paste(text),
            NotesFocus::Body => self.body.edit.paste(text),
        };
        if !changed {
            return false;
        }
        match focus {
            NotesFocus::Search => {
                self.refresh_visible();
            }
            NotesFocus::Title | NotesFocus::Body => self.save_editor(),
        }
        true
    }

    /// Texto seleccionado del campo enfocado.
    pub fn copy(&self) -> Option<String> {
        match self.focus? {
            NotesFocus::Search => self.search.edit.copy(),
            NotesFocus::Title => self.title.edit.copy(),
            NotesFocus::Body => self.body.edit.copy(),
        }
    }

    /// Desplaza la lista con la rueda (convencion Win32: positivo arriba).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if delta == 0 || self.visible_ids.is_empty() || self.list_rect.h <= 0.0 {
            return false;
        }
        let before = self.list_state.scroll;
        self.list_state.wheel(
            delta,
            self.list_row_h,
            self.visible_ids.len(),
            self.list_rect.h,
        );
        self.list_state.scroll != before
    }

    fn hit(&self, x: f32, y: f32) -> Option<Region> {
        self.regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied()
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected_id.as_deref()?;
        self.visible_ids.iter().position(|visible| visible == id)
    }

    /// Recalcula la lista filtrada; si la seleccion desaparece elige la primera nota.
    fn refresh_visible(&mut self) -> bool {
        let previous = self.selected_id.clone();
        self.visible_ids = self
            .store
            .search(self.search.edit.text())
            .into_iter()
            .map(|note| note.id.clone())
            .collect();
        if !self
            .selected_id
            .as_ref()
            .is_some_and(|id| self.visible_ids.contains(id))
        {
            self.selected_id = self.visible_ids.first().cloned();
        }
        self.list_state.selected = self.selected_index();
        let changed = self.selected_id != previous;
        if changed {
            self.confirm_delete = None;
            self.load_editor();
            if self.selected_id.is_none()
                && matches!(self.focus, Some(NotesFocus::Title | NotesFocus::Body))
            {
                self.focus = Some(NotesFocus::Search);
            }
        }
        changed
    }

    fn load_editor(&mut self) {
        let note = self
            .selected_id
            .as_ref()
            .and_then(|id| self.store.get(id))
            .cloned();
        match note {
            Some(note) => {
                self.title.edit.set_text(&note.title);
                self.body.edit.set_text(&note.body);
            }
            None => {
                self.title.edit.set_text("");
                self.body.edit.set_text("");
            }
        }
    }

    fn save_editor(&mut self) {
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        let title = self.title.edit.text().to_string();
        let body = self.body.edit.text().to_string();
        match self.store.update(&id, title, body, now_ms()) {
            Ok(_) => self.error = None,
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("notes.save_error"), error));
            }
        }
    }

    fn focus_from_click(&mut self, field: NotesFocus) {
        if self.focus == Some(field) {
            return;
        }
        if field != NotesFocus::Search && self.selected_id.is_none() {
            return;
        }
        self.focus = Some(field);
        // Al enfocar con clic, el cursor va al final.
        match field {
            NotesFocus::Search => {
                self.search.edit.key(Key::End, false, false);
            }
            NotesFocus::Title => {
                self.title.edit.key(Key::End, false, false);
            }
            NotesFocus::Body => {
                self.body.edit.key(Key::End, true, false);
            }
        }
    }

    fn cycle_focus(&mut self, forward: bool) -> bool {
        let order: &[NotesFocus] = if self.selected_id.is_some() {
            &[NotesFocus::Search, NotesFocus::Title, NotesFocus::Body]
        } else {
            &[NotesFocus::Search]
        };
        let current = self
            .focus
            .and_then(|focus| order.iter().position(|field| *field == focus));
        let next = match (current, forward) {
            (Some(index), true) => (index + 1) % order.len(),
            (Some(index), false) => (index + order.len() - 1) % order.len(),
            (None, true) => 0,
            (None, false) => order.len() - 1,
        };
        let next = Some(order[next]);
        if self.focus == next {
            return false;
        }
        self.confirm_delete = None;
        self.focus = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoteStore;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("dux-notes-panel-{name}-{nanos}-{seq}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn store_with(names: &[&str]) -> (TempDir, NoteStore) {
        let dir = TempDir::new("store");
        let mut store = NoteStore::open(dir.file("notes.json"));
        for (index, name) in names.iter().enumerate() {
            store.add(*name, "", 100 + index as i64).unwrap();
        }
        (dir, store)
    }

    #[test]
    fn nueva_nota_se_guarda_y_queda_seleccionada() {
        let (dir, store) = store_with(&["Primera"]);
        let mut panel = NotesPanel::new(store);
        assert_eq!(panel.focus(), Some(NotesFocus::Title));
        assert!(panel.new_note());
        assert_eq!(panel.store().len(), 2);
        let id = panel.selected_id().unwrap().to_string();
        assert!(panel.store().get(&id).is_some());
        assert_eq!(panel.focus(), Some(NotesFocus::Title));
        // Al reabrir el archivo la nota vacia persiste.
        let reopened = NoteStore::open(dir.file("notes.json"));
        assert_eq!(reopened.len(), 2);
        assert!(reopened.get(&id).is_some());
    }

    #[test]
    fn editar_titulo_y_cuerpo_autoguarda_en_el_store() {
        let (dir, store) = store_with(&["Original"]);
        let id = store.list()[0].id.clone();
        let mut panel = NotesPanel::new(store);
        assert_eq!(panel.selected_id(), Some(id.as_str()));

        assert!(panel.char_input('!'));
        assert_eq!(panel.store().get(&id).unwrap().title, "Original!");
        // Tab pasa al cuerpo y lo editado se guarda.
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(NotesFocus::Body));
        assert!(panel.paste("Linea 1\nLinea 2"));
        let note = panel.store().get(&id).unwrap();
        assert_eq!(note.body, "Linea 1\nLinea 2");

        // Enter en el titulo pasa al cuerpo.
        panel.key(VK_TAB, false, false);
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(NotesFocus::Title));
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(panel.focus(), Some(NotesFocus::Body));

        let reopened = NoteStore::open(dir.file("notes.json"));
        assert_eq!(reopened.get(&id).unwrap().body, "Linea 1\nLinea 2");
        assert_eq!(reopened.get(&id).unwrap().title, "Original!");
    }

    #[test]
    fn busqueda_filtra_en_vivo_y_ajusta_seleccion() {
        let (_dir, store) = store_with(&["Receta de paella", "Informe mensual"]);
        let mut panel = NotesPanel::new(store);
        assert_eq!(panel.visible_ids().len(), 2);
        assert!(panel.set_search("paella"));
        assert_eq!(panel.visible_ids().len(), 1);
        let target = panel.visible_ids()[0].clone();
        assert_eq!(panel.selected_id(), Some(target.as_str()));
        assert!(!panel.select(1), "solo hay una nota filtrada");
        assert!(panel.set_search("no existe"));
        assert!(panel.visible_ids().is_empty());
        assert_eq!(panel.selected_id(), None);
        assert_eq!(panel.focus(), Some(NotesFocus::Search));
        assert!(panel.set_search(""));
        assert_eq!(panel.visible_ids().len(), 2);
        assert!(panel.selected_id().is_some());
    }

    #[test]
    fn eliminar_requiere_doble_clic_y_limpia_confirmacion() {
        let (_dir, store) = store_with(&["A", "B"]);
        let mut panel = NotesPanel::new(store);
        panel.select(0);
        let first = panel.selected_id().unwrap().to_string();
        assert!(!panel.delete_selected());
        assert_eq!(panel.store().len(), 2);
        assert_eq!(panel.confirm_delete.as_deref(), Some(first.as_str()));
        // Otra accion limpia la confirmacion.
        panel.toggle_pin_selected();
        assert_eq!(panel.confirm_delete, None);
        assert!(!panel.delete_selected());
        assert_eq!(panel.store().len(), 2);
        assert!(panel.delete_selected());
        assert_eq!(panel.store().len(), 1);
        assert!(panel.store().get(&first).is_none());
        assert!(panel.selected_id().is_some());
        // Borrar la ultima deja el editor vacio y el foco en la busqueda.
        assert!(!panel.delete_selected());
        assert!(panel.delete_selected());
        assert!(panel.store().is_empty());
        assert_eq!(panel.selected_id(), None);
        assert_eq!(panel.focus(), Some(NotesFocus::Search));
    }

    #[test]
    fn fijar_mueve_la_nota_arriba_sin_cambiar_seleccion() {
        let (_dir, store) = store_with(&["A", "B"]);
        let mut panel = NotesPanel::new(store);
        let b_id = panel.visible_ids()[1].clone();
        assert!(panel.select(1));
        assert_eq!(panel.selected_id(), Some(b_id.as_str()));
        assert!(panel.toggle_pin_selected());
        assert!(panel.store().get(&b_id).unwrap().pinned);
        assert_eq!(panel.visible_ids()[0], b_id);
        assert_eq!(panel.selected_id(), Some(b_id.as_str()));
        assert!(panel.toggle_pin_selected());
        assert!(!panel.store().get(&b_id).unwrap().pinned);
    }

    #[test]
    fn copiar_y_pegar_en_campos_enfocados() {
        let (_dir, store) = store_with(&["Hola"]);
        let id = store.list()[0].id.clone();
        let mut panel = NotesPanel::new(store);
        // Foco inicial en el titulo; Ctrl+A selecciona todo y copy devuelve el texto.
        assert!(panel.key(VK_A, true, false));
        assert_eq!(panel.copy().as_deref(), Some("Hola"));
        assert!(panel.paste("Adios"));
        assert_eq!(panel.store().get(&id).unwrap().title, "Adios");
        assert_eq!(
            panel.copy(),
            None,
            "pegar coloca el cursor al final sin seleccion"
        );
        // Al pegar se sustituye la seleccion previa.
        assert!(panel.key(VK_HOME, false, false));
        assert!(panel.key(VK_RIGHT, false, true));
        assert_eq!(panel.copy().as_deref(), Some("A"));
        assert!(panel.paste("O"));
        assert_eq!(panel.store().get(&id).unwrap().title, "Odios");
        // Deshacer y rehacer se guardan igualmente.
        assert!(panel.key(VK_Z, true, false));
        assert_eq!(panel.store().get(&id).unwrap().title, "Adios");
        assert!(panel.key(VK_Y, true, false));
        assert_eq!(panel.store().get(&id).unwrap().title, "Odios");
        // Cuerpo y busqueda.
        assert!(panel.key(VK_TAB, false, false));
        assert!(panel.paste("Cuerpo"));
        assert_eq!(panel.store().get(&id).unwrap().body, "Cuerpo");
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(NotesFocus::Search));
        assert!(panel.paste("Odios"));
        assert_eq!(panel.visible_ids().len(), 1);
        assert!(panel.key(VK_A, true, false));
        assert_eq!(panel.copy().as_deref(), Some("Odios"));
    }

    #[test]
    fn teclado_y_rueda_no_cambian_nada_si_no_aplica() {
        let (dir, store) = store_with(&["A"]);
        let mut panel = NotesPanel::new(store);
        assert!(!panel.wheel(120), "sin dibujar no hay viewport");
        assert!(!panel.key(0x20, false, false));
        assert!(!panel.char_input('\n'), "el titulo es de una linea");
        let mut panel = NotesPanel::new(NoteStore::open(dir.file("vacio.json")));
        assert_eq!(panel.focus(), Some(NotesFocus::Search));
        assert!(!panel.key(VK_TAB, true, false));
        assert!(panel.char_input('x'), "la busqueda si admite texto");
        assert_eq!(panel.selected_id(), None);
        assert_eq!(panel.store().len(), 0);
        assert!(!panel.paste(""));
    }

    #[test]
    fn is_typing_y_lista_embebida() {
        let (_dir, store) = store_with(&["A"]);
        let mut panel = NotesPanel::new(store);
        // Los tres campos (busqueda, titulo, cuerpo) son de texto: con foco siempre escribe.
        assert!(panel.is_typing());
        assert!(panel.key(VK_TAB, false, false));
        assert!(panel.is_typing());
        assert!(panel.key(VK_TAB, false, false));
        assert!(panel.is_typing());
        // La lista embebida se oculta por debajo de 480 DIP.
        assert!(embed_shows_list(596.0));
        assert!(embed_shows_list(480.0));
        assert!(!embed_shows_list(479.0));
    }
}

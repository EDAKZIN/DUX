//! Panel de música: portada, metadatos, progreso y controles de la sesión activa del
//! sistema (GSMTC). Lee `snapshot()` en cada dibujo y delega las acciones en el control
//! de medios; la portada se pide al cambiar de pista y se decodifica desde memoria.
//!
//! Las flechas izquierda/derecha y la barra espaciadora actúan de forma global en el
//! panel cuando está enfocado, sin depender de qué botón tenga el foco.

use dux_contracts::media::{MediaController, MediaSnapshot, PlaybackStatus};
use dux_ui::widgets;
use dux_ui::{Align, Painter, Rect, Result, TextStyle, Theme};
#[cfg(test)]
use std::sync::{Arc, Mutex};

use crate::system::SystemMedia;

/// Región del botón de pista anterior.
pub const PREV_ID: &str = "music.prev";
/// Región del botón de reproducir/pausar.
pub const PLAY_ID: &str = "music.play";
/// Región del botón de pista siguiente.
pub const NEXT_ID: &str = "music.next";

/// Acción que la app debe ejecutar tras un clic o una tecla. En Música los controles
/// actúan directamente sobre la sesión, así que el panel no genera acciones propias.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

const PAD: f32 = 32.0;
const HEADER_ICON: f32 = 36.0;
const CARD_Y: f32 = 92.0;
const CARD_RADIUS: f32 = 16.0;
const CARD_PAD: f32 = 24.0;
const BOTTOM_PAD: f32 = 24.0;
const COVER: f32 = 116.0;
const PLAY_R: f32 = 30.0;
const SIDE_R: f32 = 22.0;
const CONTROL_GAP: f32 = 92.0;
const BAR_H: f32 = 6.0;

// Modo embebido dentro de la isla: sin cabecera, vidrio y controles más compactos.
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 6.0;
const EMBED_BOTTOM: f32 = 6.0;
const EMBED_RADIUS: f32 = 14.0;
const EMBED_COVER: f32 = 108.0;
const EMBED_COVER_NARROW: f32 = 84.0;
const EMBED_PLAY_R: f32 = 25.0;
const EMBED_SIDE_R: f32 = 19.0;
const EMBED_CONTROL_GAP: f32 = 70.0;
const EMBED_BAR_H: f32 = 4.5;

// Teclas virtuales de Win32.
const VK_SPACE: u32 = 0x20;
const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;

// Glifos de Segoe Fluent Icons / Segoe MDL2 Assets.
const GLYPH_MUSIC: &str = "\u{E8D6}";
const GLYPH_PLAY: &str = "\u{E768}";
const GLYPH_PAUSE: &str = "\u{E769}";
const GLYPH_PREV: &str = "\u{E892}";
const GLYPH_NEXT: &str = "\u{E893}";

/// Fuente de estado y control de reproducción; `SystemMedia` es la implementación real.
trait MediaSource {
    fn snapshot(&self) -> MediaSnapshot;
    fn play_pause(&self);
    fn next(&self);
    fn previous(&self);
    /// Pide la portada de la pista actual sin bloquear.
    fn request_cover_art(&self) {}
    /// Recoge los bytes de portada listos, si los hay.
    fn take_cover_art(&self) -> Option<Vec<u8>> {
        None
    }
}

impl MediaSource for SystemMedia {
    fn snapshot(&self) -> MediaSnapshot {
        MediaController::snapshot(self)
    }

    fn play_pause(&self) {
        MediaController::play_pause(self);
    }

    fn next(&self) {
        MediaController::next(self);
    }

    fn previous(&self) {
        MediaController::previous(self);
    }

    fn request_cover_art(&self) {
        SystemMedia::request_cover_art(self);
    }

    fn take_cover_art(&self) -> Option<Vec<u8>> {
        SystemMedia::take_cover_art(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Previous,
    PlayPause,
    Next,
}

fn t_or(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Verdadero si hay una sesión que mostrar: no está cerrada/detenida sin título.
pub fn has_session(snapshot: &MediaSnapshot) -> bool {
    let inactive = matches!(
        snapshot.status,
        PlaybackStatus::Closed | PlaybackStatus::Stopped
    );
    !(inactive && snapshot.title.trim().is_empty())
}

/// Formatea milisegundos como `m:ss` o `h:mm:ss` si dura al menos una hora.
pub fn format_time(ms: u64) -> String {
    let total = ms / 1000;
    let seconds = total % 60;
    let minutes = (total / 60) % 60;
    let hours = total / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Tiempo restante precedido de guion (`-m:ss`); `--:--` si la duración es desconocida.
pub fn format_remaining(position_ms: u64, duration_ms: u64) -> String {
    if duration_ms == 0 {
        return "--:--".to_string();
    }
    format!(
        "-{}",
        format_time(duration_ms.saturating_sub(position_ms.min(duration_ms)))
    )
}

/// Fracción 0..=1 de la barra de progreso; `None` si la duración es 0 (indeterminada).
pub fn progress_fraction(snapshot: &MediaSnapshot) -> Option<f32> {
    if snapshot.duration_ms == 0 {
        return None;
    }
    let fraction =
        snapshot.position_ms.min(snapshot.duration_ms) as f32 / snapshot.duration_ms as f32;
    Some(fraction.clamp(0.0, 1.0))
}

/// Disponibilidad de los controles como `(anterior, reproducir/pausar, siguiente)`.
/// Reproducir/pausar exige `can_pause` mientras suena y `can_play` en el resto.
pub fn controls_enabled(snapshot: &MediaSnapshot) -> (bool, bool, bool) {
    let play_pause = if snapshot.status == PlaybackStatus::Playing {
        snapshot.can_pause
    } else {
        snapshot.can_play
    };
    (snapshot.can_previous, play_pause, snapshot.can_next)
}

/// Panel de música del sistema.
pub struct MusicPanel {
    source: Box<dyn MediaSource>,
    prev_rect: Option<Rect>,
    play_rect: Option<Rect>,
    next_rect: Option<Rect>,
    phase: f32,
    /// Bytes de portada de la pista actual, si ya se recibieron.
    cover: Option<Vec<u8>>,
    /// Clave `título\0artista` para la que se pidió la portada.
    cover_key: Option<String>,
}

impl MusicPanel {
    /// Crea el panel sobre una sesión de medios ya arrancada por la app.
    pub fn new(media: SystemMedia) -> Self {
        Self::from_source(Box::new(media))
    }

    fn from_source(source: Box<dyn MediaSource>) -> Self {
        Self {
            source,
            prev_rect: None,
            play_rect: None,
            next_rect: None,
            phase: 0.0,
            cover: None,
            cover_key: None,
        }
    }

    /// Instantánea actual de la sesión de medios.
    pub fn snapshot(&self) -> MediaSnapshot {
        self.source.snapshot()
    }

    /// El panel no tiene campos de texto enfocados.
    pub fn is_typing(&self) -> bool {
        false
    }

    /// Dibuja la vista completa en `size` DIPs y registra las regiones de los controles.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_view(painter, theme, size, false)
    }

    /// Dibuja la vista embebida en la isla: sin `clear` ni cabecera, tarjeta de vidrio y
    /// controles compactos (reduce la carátula si el ancho baja de 480 DIP).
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
        self.prev_rect = None;
        self.play_rect = None;
        self.next_rect = None;
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        let snapshot = self.source.snapshot();
        self.refresh_cover(&snapshot);
        self.phase = (self.phase + 0.02) % 1.0;

        if !embedded {
            let title = t_or("music.title", "Música");
            let subtitle = t_or("music.subtitle", "Controla la reproducción del sistema");
            draw_header(painter, theme, width, &title, &subtitle)?;
        }

        if has_session(&snapshot) {
            self.draw_session(painter, theme, width, height, &snapshot, embedded)
        } else {
            draw_empty(painter, theme, width, height, embedded)
        }
    }

    /// Pide y recoge la portada cuando cambia la pista (título/artista) o aún no hay.
    /// No bloquea: si los bytes no están listos se reintenta en el siguiente dibujo.
    fn refresh_cover(&mut self, snapshot: &MediaSnapshot) {
        if !has_session(snapshot) {
            self.cover = None;
            self.cover_key = None;
            let _ = self.source.take_cover_art();
            return;
        }
        let key = format!("{}\u{1f}{}", snapshot.title, snapshot.artist);
        let changed = self.cover_key.as_deref() != Some(key.as_str());
        if changed {
            // La portada anterior pertenece a otra pista.
            self.cover = None;
            self.cover_key = Some(key);
        }
        if changed || self.cover.is_none() {
            self.source.request_cover_art();
            if let Some(bytes) = self.source.take_cover_art() {
                self.cover = Some(bytes);
            }
        }
    }

    /// Procesa un clic en coordenadas DIPs sobre los botones de la última vista dibujada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        if self.prev_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::Previous);
        } else if self.play_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::PlayPause);
        } else if self.next_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::Next);
        }
        None
    }

    /// Espacio alterna reproducción y las flechas izquierda/derecha cambian de pista.
    /// Devuelve si se ejecutó el control (los desactivados se ignoran).
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if ctrl || shift {
            return false;
        }
        match vk {
            VK_SPACE => self.invoke(Control::PlayPause),
            VK_LEFT => self.invoke(Control::Previous),
            VK_RIGHT => self.invoke(Control::Next),
            _ => false,
        }
    }

    /// El panel no recibe texto.
    pub fn char_input(&mut self, _ch: char) -> bool {
        false
    }

    /// El panel no tiene lista desplazable.
    pub fn wheel(&mut self, _delta: i32) -> bool {
        false
    }

    /// El panel no admite pegado.
    pub fn paste(&mut self, _text: &str) -> bool {
        false
    }

    /// El panel no tiene texto copiable.
    pub fn copy(&self) -> Option<String> {
        None
    }

    fn invoke(&self, control: Control) -> bool {
        let snapshot = self.source.snapshot();
        let (prev, play, next) = controls_enabled(&snapshot);
        match control {
            Control::Previous if prev => self.source.previous(),
            Control::PlayPause if play => self.source.play_pause(),
            Control::Next if next => self.source.next(),
            _ => return false,
        }
        true
    }

    fn draw_session(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
        snapshot: &MediaSnapshot,
        embedded: bool,
    ) -> Result<()> {
        if embedded {
            return self.draw_session_embedded(painter, theme, width, height, snapshot);
        }
        let card = Rect::new(
            PAD,
            CARD_Y,
            (width - PAD * 2.0).max(0.0),
            (height - CARD_Y - BOTTOM_PAD).max(0.0),
        );
        if card.w <= 1.0 || card.h <= 1.0 {
            return Ok(());
        }
        painter.rounded_rect(card, CARD_RADIUS, theme.card)?;

        // Portada genérica: aún no se decodifican los bytes de la carátula.
        let cover_side = COVER
            .min((card.h - CARD_PAD * 2.0).max(0.0))
            .min((card.w - CARD_PAD * 2.0).max(0.0));
        let cover_rect = Rect::new(card.x + CARD_PAD, card.y + CARD_PAD, cover_side, cover_side);
        if cover_side > 1.0 {
            draw_cover(
                painter,
                theme,
                cover_rect,
                18.0,
                self.cover.as_deref(),
                (cover_side * 0.38).clamp(16.0, 44.0),
            )?;
        }

        let text_x = cover_rect.x + cover_rect.w + 24.0;
        let text_w = (card.x + card.w - CARD_PAD - text_x).max(0.0);
        if text_w > 1.0 {
            let top = card.y + CARD_PAD + 4.0;
            let (title, artist, album) = session_texts(snapshot);
            painter.text(
                &title,
                Rect::new(text_x, top, text_w, 32.0),
                TextStyle::new(22.0, 700, theme.text, Align::Left),
            )?;
            painter.text(
                &artist,
                Rect::new(text_x, top + 40.0, text_w, 22.0),
                TextStyle::new(14.0, 400, theme.muted, Align::Left),
            )?;
            painter.text(
                &album,
                Rect::new(text_x, top + 66.0, text_w, 18.0),
                TextStyle::new(12.0, 400, theme.muted, Align::Left),
            )?;
        }

        let cx = card.x + card.w / 2.0;
        let cy = card.y + card.h - CARD_PAD - 6.0 - PLAY_R;
        let play_top = cy - PLAY_R;

        // Barra de progreso entre el bloque de metadatos y los controles.
        let bar_x = card.x + CARD_PAD;
        let bar_w = (card.w - CARD_PAD * 2.0).max(0.0);
        if bar_w > 1.0 {
            let cover_bottom = if cover_side > 1.0 {
                cover_rect.y + cover_rect.h
            } else {
                card.y + CARD_PAD
            };
            let bar_y = ((cover_bottom + play_top) / 2.0 - 14.0).max(cover_bottom + 10.0);
            widgets::progress(
                painter,
                theme,
                Rect::new(bar_x, bar_y, bar_w, BAR_H),
                progress_fraction(snapshot),
                self.phase,
            )?;
            let position = if snapshot.duration_ms > 0 {
                snapshot.position_ms.min(snapshot.duration_ms)
            } else {
                snapshot.position_ms
            };
            let time_w = 140.0_f32.min(bar_w / 2.0);
            painter.text(
                &format_time(position),
                Rect::new(bar_x, bar_y + 12.0, time_w, 18.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
            painter.text(
                &format_remaining(position, snapshot.duration_ms),
                Rect::new(bar_x + bar_w - time_w, bar_y + 12.0, time_w, 18.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Right),
            )?;
        }

        let (prev_on, play_on, next_on) = controls_enabled(snapshot);
        let prev_rect = Rect::new(
            cx - CONTROL_GAP - SIDE_R,
            cy - SIDE_R,
            SIDE_R * 2.0,
            SIDE_R * 2.0,
        );
        let play_rect = Rect::new(cx - PLAY_R, cy - PLAY_R, PLAY_R * 2.0, PLAY_R * 2.0);
        let next_rect = Rect::new(
            cx + CONTROL_GAP - SIDE_R,
            cy - SIDE_R,
            SIDE_R * 2.0,
            SIDE_R * 2.0,
        );
        draw_control(
            painter, theme, PREV_ID, prev_rect, GLYPH_PREV, prev_on, false, 18.0,
        )?;
        let play_glyph = if snapshot.status == PlaybackStatus::Playing {
            GLYPH_PAUSE
        } else {
            GLYPH_PLAY
        };
        draw_control(
            painter, theme, PLAY_ID, play_rect, play_glyph, play_on, true, 24.0,
        )?;
        draw_control(
            painter, theme, NEXT_ID, next_rect, GLYPH_NEXT, next_on, false, 18.0,
        )?;
        self.prev_rect = Some(prev_rect);
        self.play_rect = Some(play_rect);
        self.next_rect = Some(next_rect);

        let source = snapshot.source_app.trim();
        if !source.is_empty() {
            painter.text(
                source,
                Rect::new(card.x + CARD_PAD, card.y + card.h - 23.0, bar_w, 18.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
        }
        Ok(())
    }

    fn draw_session_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
        snapshot: &MediaSnapshot,
    ) -> Result<()> {
        let card = Rect::new(
            EMBED_PAD,
            EMBED_TOP,
            (width - EMBED_PAD * 2.0).max(0.0),
            (height - EMBED_TOP - EMBED_BOTTOM).max(0.0),
        );
        if card.w <= 1.0 || card.h <= 1.0 {
            return Ok(());
        }
        glass_card(painter, theme, card, EMBED_RADIUS)?;

        let narrow = width < 480.0;
        let pad = if narrow { 14.0 } else { 16.0 };

        // Portada genérica: se reduce en anchos estrechos (< 480).
        let cover_max = if narrow {
            EMBED_COVER_NARROW
        } else {
            EMBED_COVER
        };
        let cover_side = cover_max
            .min((card.h - pad * 2.0).max(0.0))
            .min((card.w - pad * 2.0).max(0.0));
        let cover_rect = Rect::new(
            card.x + pad,
            card.y + (card.h - cover_side) / 2.0,
            cover_side,
            cover_side,
        );
        if cover_side > 1.0 {
            draw_cover(
                painter,
                theme,
                cover_rect,
                16.0,
                self.cover.as_deref(),
                (cover_side * 0.36).clamp(16.0, 40.0),
            )?;
        }
        let source = snapshot.source_app.trim();
        if !source.is_empty() && cover_side > 1.0 {
            let label = ellipsize(painter, source, 10.5, 500, cover_rect.w);
            painter.text(
                &label,
                Rect::new(
                    cover_rect.x,
                    cover_rect.y + cover_rect.h + 4.0,
                    cover_rect.w,
                    16.0,
                ),
                TextStyle::new(10.5, 500, theme.muted, Align::Center),
            )?;
        }

        let col_x = cover_rect.x + cover_rect.w + if narrow { 14.0 } else { 18.0 };
        let col_w = (card.x + card.w - pad - col_x).max(0.0);

        // Metadatos: título, artista en acento y álbum.
        let title_size = if narrow { 16.0 } else { 19.0 };
        if col_w > 1.0 {
            let top = card.y + if narrow { 12.0 } else { 14.0 };
            let (title, artist, album) = session_texts(snapshot);
            let title = ellipsize(painter, &title, title_size, 700, col_w);
            painter.text(
                &title,
                Rect::new(col_x, top, col_w, 28.0),
                TextStyle::new(title_size, 700, theme.text, Align::Left),
            )?;
            let artist = ellipsize(painter, &artist, 13.0, 500, col_w);
            painter.text(
                &artist,
                Rect::new(col_x, top + 28.0, col_w, 18.0),
                TextStyle::new(13.0, 500, theme.accent, Align::Left),
            )?;
            let album = ellipsize(painter, &album, 11.5, 400, col_w);
            painter.text(
                &album,
                Rect::new(col_x, top + 47.0, col_w, 16.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
        }

        // Progreso y tiempos compactos.
        if col_w >= 60.0 {
            let bar_y = card.y + 86.0;
            widgets::progress(
                painter,
                theme,
                Rect::new(col_x, bar_y, col_w, EMBED_BAR_H),
                progress_fraction(snapshot),
                self.phase,
            )?;
            let position = if snapshot.duration_ms > 0 {
                snapshot.position_ms.min(snapshot.duration_ms)
            } else {
                snapshot.position_ms
            };
            let time_w = 100.0_f32.min(col_w / 2.0);
            painter.text(
                &format_time(position),
                Rect::new(col_x, bar_y + 9.0, time_w, 16.0),
                TextStyle::new(11.0, 500, theme.muted, Align::Left),
            )?;
            painter.text(
                &format_remaining(position, snapshot.duration_ms),
                Rect::new(col_x + col_w - time_w, bar_y + 9.0, time_w, 16.0),
                TextStyle::new(11.0, 500, theme.muted, Align::Right),
            )?;
        }

        // Controles centrados en la columna derecha.
        let cx = col_x + col_w / 2.0;
        let cy = card.y + card.h - 14.0 - EMBED_PLAY_R;
        let (prev_on, play_on, next_on) = controls_enabled(snapshot);
        let prev_rect = Rect::new(
            cx - EMBED_CONTROL_GAP - EMBED_SIDE_R,
            cy - EMBED_SIDE_R,
            EMBED_SIDE_R * 2.0,
            EMBED_SIDE_R * 2.0,
        );
        let play_rect = Rect::new(
            cx - EMBED_PLAY_R,
            cy - EMBED_PLAY_R,
            EMBED_PLAY_R * 2.0,
            EMBED_PLAY_R * 2.0,
        );
        let next_rect = Rect::new(
            cx + EMBED_CONTROL_GAP - EMBED_SIDE_R,
            cy - EMBED_SIDE_R,
            EMBED_SIDE_R * 2.0,
            EMBED_SIDE_R * 2.0,
        );
        draw_control(
            painter, theme, PREV_ID, prev_rect, GLYPH_PREV, prev_on, false, 16.0,
        )?;
        let play_glyph = if snapshot.status == PlaybackStatus::Playing {
            GLYPH_PAUSE
        } else {
            GLYPH_PLAY
        };
        draw_control(
            painter, theme, PLAY_ID, play_rect, play_glyph, play_on, true, 22.0,
        )?;
        draw_control(
            painter, theme, NEXT_ID, next_rect, GLYPH_NEXT, next_on, false, 16.0,
        )?;
        self.prev_rect = Some(prev_rect);
        self.play_rect = Some(play_rect);
        self.next_rect = Some(next_rect);
        Ok(())
    }
}

/// Dibuja la portada real si hay bytes decodificables; si no o si falla, la carátula
/// genérica con el icono de música.
fn draw_cover(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    radius: f32,
    cover: Option<&[u8]>,
    glyph_size: f32,
) -> Result<()> {
    if let Some(bytes) = cover
        && painter.image(rect, radius, bytes).is_ok()
    {
        return Ok(());
    }
    painter.rounded_rect(rect, radius, theme.accent_soft)?;
    painter.icon(GLYPH_MUSIC, rect, glyph_size, theme.accent, Align::Center)
}

/// Metadatos visibles de la sesión con textos de respaldo traducidos.
fn session_texts(snapshot: &MediaSnapshot) -> (String, String, String) {
    let title = if snapshot.title.trim().is_empty() {
        t_or("music.unknown_title", "Sin título")
    } else {
        snapshot.title.trim().to_string()
    };
    let artist = if snapshot.artist.trim().is_empty() {
        t_or("music.unknown_artist", "Artista desconocido")
    } else {
        snapshot.artist.trim().to_string()
    };
    let album = if snapshot.album.trim().is_empty() {
        t_or("music.unknown_album", "Álbum desconocido")
    } else {
        snapshot.album.trim().to_string()
    };
    (title, artist, album)
}

/// Tarjeta de vidrio: borde exterior de 1 DIP (`line`) y relleno interior (`glass`).
fn glass_card(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, radius: f32) -> Result<()> {
    painter.rounded_rect(rect, radius, theme.line)?;
    let inset = 1.0_f32.min(rect.w / 2.0).min(rect.h / 2.0);
    if inset > 0.0 {
        painter.rounded_rect(
            Rect::new(
                rect.x + inset,
                rect.y + inset,
                rect.w - inset * 2.0,
                rect.h - inset * 2.0,
            ),
            (radius - inset).max(0.0),
            theme.glass,
        )?;
    }
    Ok(())
}

fn ellipsize(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_w {
        return text.to_string();
    }
    let budget = (max_w - painter.measure_text("…", size, weight)).max(0.0);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let byte = chars.get(mid).map_or(text.len(), |(index, _)| *index);
        if painter.measure_text(&text[..byte], size, weight) <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let byte = chars.get(lo).map_or(text.len(), |(index, _)| *index);
    let mut out = text[..byte].trim_end().to_string();
    out.push('…');
    out
}

fn draw_header(
    painter: &mut Painter<'_>,
    theme: &Theme,
    width: f32,
    title: &str,
    subtitle: &str,
) -> Result<()> {
    let icon = Rect::new(PAD, 24.0, HEADER_ICON, HEADER_ICON);
    painter.rounded_rect(icon, 10.0, theme.accent_soft)?;
    painter.icon(GLYPH_MUSIC, icon, 18.0, theme.accent, Align::Center)?;
    let text_x = PAD + HEADER_ICON + 12.0;
    let text_w = (width - text_x - PAD).max(0.0);
    if text_w <= 0.0 {
        return Ok(());
    }
    painter.text(
        title,
        Rect::new(text_x, 18.0, text_w, 36.0),
        TextStyle::new(26.0, 700, theme.text, Align::Left),
    )?;
    painter.text(
        subtitle,
        Rect::new(text_x, 55.0, text_w, 18.0),
        TextStyle::new(12.5, 400, theme.muted, Align::Left),
    )
}

fn draw_empty(
    painter: &mut Painter<'_>,
    theme: &Theme,
    width: f32,
    height: f32,
    embedded: bool,
) -> Result<()> {
    let area = if embedded {
        Rect::new(
            EMBED_PAD,
            EMBED_TOP,
            (width - EMBED_PAD * 2.0).max(0.0),
            (height - EMBED_TOP - EMBED_BOTTOM).max(0.0),
        )
    } else {
        Rect::new(
            PAD,
            CARD_Y,
            (width - PAD * 2.0).max(0.0),
            (height - CARD_Y - BOTTOM_PAD).max(0.0),
        )
    };
    if area.w <= 1.0 || area.h <= 1.0 {
        return Ok(());
    }
    if embedded {
        glass_card(painter, theme, area, EMBED_RADIUS)?;
    }
    let circle = if embedded { 64.0 } else { 96.0 };
    let gap = if embedded { 12.0 } else { 18.0 };
    let heading_h = if embedded { 22.0 } else { 26.0 };
    let block_h = circle + gap + heading_h + 6.0 + 20.0;
    let top = area.y + ((area.h - block_h) / 2.0).max(if embedded { 10.0 } else { 16.0 });
    let cx = area.x + area.w / 2.0;
    let icon_rect = Rect::new(cx - circle / 2.0, top, circle, circle);
    painter.rounded_rect(icon_rect, circle / 2.0, theme.accent_soft)?;
    painter.icon(
        GLYPH_MUSIC,
        icon_rect,
        if embedded { 28.0 } else { 42.0 },
        theme.accent,
        Align::Center,
    )?;

    let text_w = (area.w - 48.0).max(0.0);
    let heading = t_or("music.nothing", "No hay nada reproduciéndose");
    let hint = t_or(
        "music.nothing_hint",
        "Reproduce algo en cualquier app y aparecerá aquí",
    );
    let heading_size = if embedded { 15.0 } else { 17.0 };
    painter.text(
        &heading,
        Rect::new(area.x + 24.0, top + circle + gap, text_w, heading_h),
        TextStyle::new(heading_size, 600, theme.text, Align::Center),
    )?;
    painter.text(
        &hint,
        Rect::new(
            area.x + 24.0,
            top + circle + gap + heading_h + 6.0,
            text_w,
            20.0,
        ),
        TextStyle::new(
            if embedded { 11.5 } else { 12.5 },
            400,
            theme.muted,
            Align::Center,
        ),
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_control(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    rect: Rect,
    glyph: &str,
    enabled: bool,
    primary: bool,
    icon_size: f32,
) -> Result<()> {
    let radius = rect.w.min(rect.h) / 2.0;
    let (fill, color) = if primary {
        if enabled {
            (theme.accent, theme.on_accent)
        } else {
            (theme.track, theme.muted)
        }
    } else if enabled {
        (theme.glass_strong, theme.text)
    } else {
        (theme.track.with_alpha(110), theme.muted.with_alpha(120))
    };
    painter.rounded_rect(rect, radius, fill)?;
    painter.icon(glyph, rect, icon_size, color, Align::Center)?;
    painter.region(id, rect);
    Ok(())
}

/// Contadores de controles compartidos con las pruebas.
#[cfg(test)]
struct FakeSource {
    snapshot: MediaSnapshot,
    plays: Arc<std::sync::atomic::AtomicUsize>,
    nexts: Arc<std::sync::atomic::AtomicUsize>,
    prevs: Arc<std::sync::atomic::AtomicUsize>,
    cover: Arc<Mutex<Option<Vec<u8>>>>,
    cover_requests: Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(test)]
impl MediaSource for FakeSource {
    fn snapshot(&self) -> MediaSnapshot {
        self.snapshot.clone()
    }

    fn play_pause(&self) {
        self.plays.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn next(&self) {
        self.nexts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn previous(&self) {
        self.prevs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn request_cover_art(&self) {
        self.cover_requests
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn take_cover_art(&self) -> Option<Vec<u8>> {
        self.cover.lock().unwrap().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn playing() -> MediaSnapshot {
        MediaSnapshot {
            title: "Canción".into(),
            artist: "Artista".into(),
            album: "Álbum".into(),
            status: PlaybackStatus::Playing,
            position_ms: 30_000,
            duration_ms: 120_000,
            can_play: true,
            can_pause: true,
            can_next: true,
            can_previous: true,
            source_app: "Spotify".into(),
        }
    }

    fn fake_panel(
        snapshot: MediaSnapshot,
    ) -> (
        MusicPanel,
        Arc<AtomicUsize>,
        Arc<AtomicUsize>,
        Arc<AtomicUsize>,
    ) {
        let plays = Arc::new(AtomicUsize::new(0));
        let nexts = Arc::new(AtomicUsize::new(0));
        let prevs = Arc::new(AtomicUsize::new(0));
        let panel = MusicPanel::from_source(Box::new(FakeSource {
            snapshot,
            plays: Arc::clone(&plays),
            nexts: Arc::clone(&nexts),
            prevs: Arc::clone(&prevs),
            cover: Arc::new(Mutex::new(None)),
            cover_requests: Arc::new(AtomicUsize::new(0)),
        }));
        (panel, plays, nexts, prevs)
    }

    #[test]
    fn portada_se_pide_al_cambiar_pista_y_se_limpia_sin_sesion() {
        let cover = Arc::new(Mutex::new(None));
        let requests = Arc::new(AtomicUsize::new(0));
        let mut panel = MusicPanel::from_source(Box::new(FakeSource {
            snapshot: playing(),
            plays: Arc::new(AtomicUsize::new(0)),
            nexts: Arc::new(AtomicUsize::new(0)),
            prevs: Arc::new(AtomicUsize::new(0)),
            cover: Arc::clone(&cover),
            cover_requests: Arc::clone(&requests),
        }));
        let snapshot = playing();
        // Primera petición: aún no hay bytes y se reintenta en el siguiente dibujo.
        panel.refresh_cover(&snapshot);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert!(panel.cover.is_none());
        panel.refresh_cover(&snapshot);
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        // Llegan los bytes: se guardan y no se vuelve a pedir mientras siga la pista.
        *cover.lock().unwrap() = Some(vec![1, 2, 3]);
        panel.refresh_cover(&snapshot);
        assert_eq!(requests.load(Ordering::SeqCst), 3);
        assert_eq!(panel.cover.as_deref(), Some(&[1, 2, 3][..]));
        panel.refresh_cover(&snapshot);
        assert_eq!(requests.load(Ordering::SeqCst), 3);
        assert_eq!(panel.cover.as_deref(), Some(&[1, 2, 3][..]));
        // Cambia la pista: se descarta la portada anterior y se vuelve a pedir.
        let mut otra = playing();
        otra.title = "Otra".into();
        panel.refresh_cover(&otra);
        assert_eq!(requests.load(Ordering::SeqCst), 4);
        assert!(panel.cover.is_none());
        // Sin sesión se limpia la portada y se descartan bytes pendientes.
        *cover.lock().unwrap() = Some(vec![9]);
        let vacia = MediaSnapshot::default();
        panel.refresh_cover(&vacia);
        assert!(panel.cover.is_none());
        assert!(panel.cover_key.is_none());
        assert!(cover.lock().unwrap().is_none());
        assert_eq!(requests.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn formatea_tiempos() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(5_000), "0:05");
        assert_eq!(format_time(65_000), "1:05");
        assert_eq!(format_time(3_599_000), "59:59");
        assert_eq!(format_time(3_600_000), "1:00:00");
        assert_eq!(format_time(3_723_000), "1:02:03");
    }

    #[test]
    fn formatea_tiempo_restante() {
        assert_eq!(format_remaining(0, 65_000), "-1:05");
        assert_eq!(format_remaining(53_000, 65_000), "-0:12");
        assert_eq!(format_remaining(30_000, 3_723_000), "-1:01:33");
        assert_eq!(format_remaining(10_000, 0), "--:--");
        // Posición por encima de la duración se satura en cero.
        assert_eq!(format_remaining(200_000, 60_000), "-0:00");
    }

    #[test]
    fn fraccion_de_progreso() {
        let mut snapshot = playing();
        assert_eq!(progress_fraction(&snapshot), Some(0.25));
        snapshot.position_ms = 0;
        assert_eq!(progress_fraction(&snapshot), Some(0.0));
        snapshot.position_ms = 500_000;
        assert_eq!(progress_fraction(&snapshot), Some(1.0));
        snapshot.duration_ms = 0;
        assert_eq!(progress_fraction(&snapshot), None);
    }

    #[test]
    fn controles_segun_estado_y_permisos() {
        let mut snapshot = MediaSnapshot::default();
        assert_eq!(controls_enabled(&snapshot), (false, false, false));

        snapshot.can_play = true;
        snapshot.can_previous = true;
        snapshot.status = PlaybackStatus::Paused;
        assert_eq!(controls_enabled(&snapshot), (true, true, false));

        let mut snapshot = playing();
        assert_eq!(controls_enabled(&snapshot), (true, true, true));

        // Sonando, reproducir/pausar depende de can_pause, no de can_play.
        snapshot.can_pause = false;
        assert_eq!(controls_enabled(&snapshot), (true, false, true));
    }

    #[test]
    fn detecta_sesion_activa() {
        let mut snapshot = MediaSnapshot::default();
        assert!(!has_session(&snapshot));
        snapshot.status = PlaybackStatus::Closed;
        snapshot.title = "Algo".into();
        assert!(has_session(&snapshot));
        snapshot.title.clear();
        snapshot.status = PlaybackStatus::Stopped;
        assert!(!has_session(&snapshot));
        snapshot.status = PlaybackStatus::Paused;
        assert!(has_session(&snapshot));
    }

    #[test]
    fn teclado_controla_la_reproduccion() {
        let (mut panel, plays, nexts, prevs) = fake_panel(playing());
        assert!(panel.key(VK_SPACE, false, false));
        assert_eq!(plays.load(Ordering::SeqCst), 1);
        assert!(panel.key(VK_LEFT, false, false));
        assert_eq!(prevs.load(Ordering::SeqCst), 1);
        assert!(panel.key(VK_RIGHT, false, false));
        assert_eq!(nexts.load(Ordering::SeqCst), 1);

        // Con Ctrl o Mayús no se ejecuta nada.
        assert!(!panel.key(VK_SPACE, true, false));
        assert!(!panel.key(VK_LEFT, false, true));
        assert_eq!(plays.load(Ordering::SeqCst), 1);
        assert_eq!(prevs.load(Ordering::SeqCst), 1);

        // Teclas ajenas se ignoran.
        assert!(!panel.key(0x41, false, false));
    }

    #[test]
    fn controles_desactivados_se_ignoran() {
        let mut snapshot = playing();
        snapshot.can_play = false;
        snapshot.can_pause = false;
        snapshot.can_next = false;
        snapshot.can_previous = false;
        let (mut panel, plays, nexts, prevs) = fake_panel(snapshot);
        assert!(!panel.key(VK_SPACE, false, false));
        assert!(!panel.key(VK_LEFT, false, false));
        assert!(!panel.key(VK_RIGHT, false, false));
        assert!(!panel.key(VK_SPACE, false, false));
        assert_eq!(plays.load(Ordering::SeqCst), 0);
        assert_eq!(prevs.load(Ordering::SeqCst), 0);
        assert_eq!(nexts.load(Ordering::SeqCst), 0);
        // Sin dibujo previo, un clic fuera de botones no hace nada.
        assert_eq!(panel.click(10.0, 10.0), None);
        assert_eq!(plays.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn sin_entrada_de_texto_ni_portapapeles() {
        let (mut panel, _, _, _) = fake_panel(playing());
        assert!(!panel.is_typing());
        assert!(!panel.char_input('a'));
        assert!(!panel.wheel(120));
        assert!(!panel.paste("texto"));
        assert_eq!(panel.copy(), None);
        assert_eq!(panel.click(10.0, 10.0), None);
        assert_eq!(panel.snapshot(), playing());
    }
}

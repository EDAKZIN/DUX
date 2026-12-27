//! Panel de música: portada, metadatos, barra de búsqueda interactiva y controles de la
//! sesión activa del sistema (GSMTC). Lee `snapshot()` en cada dibujo y delega las acciones
//! en el control de medios; la portada se pide al cambiar de pista y se decodifica desde
//! memoria.
//!
//! La barra de la sesión registra la región [`SEEK_ID`] y es clicable y arrastrable:
//! `click` sobre ella inicia un arrastre con vista previa (cabeza y tiempo destino),
//! `mouse_move` actualiza la vista previa y `mouse_up` confirma llamando a `seek`.
//! `cancel_drag` lo cancela sin buscar e `is_dragging` indica si hay un arrastre activo.
//!
//! Teclado global del panel: Espacio reproduce/pausa; las flechas izquierda/derecha buscan
//! ±5 s (Mayús ±30 s) y Ctrl+flechas cambian de pista.

use dux_contracts::media::{MediaController, MediaSnapshot, PlaybackStatus, RepeatMode};
use dux_ui::{
    Align, ImagePixels, Painter, Rect, Result, Rgba, TextStyle, Theme, decode_image_scaled,
};
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(test)]
use std::sync::{Arc, Mutex};

use crate::system::SystemMedia;

/// Región del botón de pista anterior.
pub const PREV_ID: &str = "music.prev";
/// Región del botón de reproducir/pausar.
pub const PLAY_ID: &str = "music.play";
/// Región del botón de pista siguiente.
pub const NEXT_ID: &str = "music.next";
/// Región del botón de modo aleatorio.
pub const SHUFFLE_ID: &str = "music.shuffle";
/// Región del botón de repetición.
pub const REPEAT_ID: &str = "music.repeat";
/// Región de la barra de búsqueda (pista y zona clicable de 20 DIP de alto).
pub const SEEK_ID: &str = "music.seek";

/// Acción que la app debe ejecutar tras un clic o una tecla. En Música los controles
/// actúan directamente sobre la sesión, así que el panel no genera acciones propias.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Copy(String),
    Open(String),
}

// Ventana completa.
const PAD: f32 = 28.0;
const HEADER_Y: f32 = 16.0;
const HEADER_ICON: f32 = 32.0;
const CARD_Y: f32 = 72.0;
const CARD_RADIUS: f32 = 16.0;
const BOTTOM_PAD: f32 = 18.0;

// Composición de la tarjeta del reproductor (común a ventana y modo embebido).
const CARD_PAD: f32 = 14.0;
const COVER: f32 = 112.0;
/// Lado máximo, en píxeles, de la portada decodificada: la textura que sube a la GPU
/// queda pequeña aunque la sesión entregue una carátula de alta resolución.
const COVER_MAX_PX: u32 = 320;
/// Bytes de portada de la sesión antes de decodificarla.
const COVER_RADIUS: f32 = 14.0;
const COVER_GAP: f32 = 18.0;
const TITLE_TOP: f32 = 0.0;
const ARTIST_TOP: f32 = 28.0;
const ALBUM_TOP: f32 = 46.0;
/// Centro vertical de la barra y los tiempos respecto al borde superior de la columna.
const SEEK_CENTER: f32 = 86.0;
const TIME_SIZE: f32 = 11.0;
const TIME_GAP: f32 = 10.0;
const BAR_TRACK_H: f32 = 4.5;
const BAR_ACTIVE_H: f32 = 6.0;
const SEEK_HIT_H: f32 = 20.0;
const SEEK_HIT_PAD: f32 = 8.0;
const THUMB_R: f32 = 6.0;
const THUMB_DRAG_R: f32 = 7.0;
const PLAY_R: f32 = 20.0;
const SIDE_R: f32 = 17.0;
const TOGGLE_R: f32 = 14.0;
const SIDE_DX: f32 = 48.0;
const TOGGLE_DX: f32 = 86.0;
/// Ancho mínimo de la columna de texto para mostrar aleatorio y repetir.
const MIN_TOGGLE_COL_W: f32 = 220.0;
const FOOTER_H: f32 = 14.0;
const EMPTY_CIRCLE: f32 = 48.0;

// Modo embebido dentro de la isla: sin cabecera, vidrio y carátula menor si es estrecho.
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 6.0;
const EMBED_BOTTOM: f32 = 6.0;
const EMBED_RADIUS: f32 = 14.0;
const EMBED_COVER_NARROW: f32 = 84.0;

// Pasos de búsqueda con el teclado.
const SEEK_STEP_MS: i64 = 5_000;
const SEEK_STEP_LARGE_MS: i64 = 30_000;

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
const GLYPH_SHUFFLE: &str = "\u{E8B1}";
const GLYPH_REPEAT_ALL: &str = "\u{E8EE}";
const GLYPH_REPEAT_ONE: &str = "\u{E8ED}";

/// Fuente de estado y control de reproducción; `SystemMedia` es la implementación real.
trait MediaSource {
    fn snapshot(&self) -> MediaSnapshot;
    fn play_pause(&self);
    fn next(&self);
    fn previous(&self);
    /// Pide mover la reproducción a `position_ms`; devuelve si se aceptó.
    fn seek(&self, position_ms: u64) -> bool {
        let _ = position_ms;
        false
    }
    /// Pide activar o desactivar el modo aleatorio; devuelve si se aceptó.
    fn set_shuffle(&self, on: bool) -> bool {
        let _ = on;
        false
    }
    /// Pide el siguiente modo de repetición; devuelve si se aceptó.
    fn cycle_repeat(&self) -> bool {
        false
    }
    /// Pide la portada de la pista actual sin bloquear.
    fn request_cover_art(&self) {}
    /// Recoge los bytes de portada listos, si los hay.
    fn take_cover_art(&self) -> Option<Vec<u8>> {
        None
    }
    /// Error de arranque del lector de medios, si lo hubo.
    fn take_error(&self) -> Option<String> {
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

    fn seek(&self, position_ms: u64) -> bool {
        MediaController::seek(self, position_ms)
    }

    fn set_shuffle(&self, on: bool) -> bool {
        MediaController::set_shuffle(self, on)
    }

    fn cycle_repeat(&self) -> bool {
        MediaController::cycle_repeat(self)
    }

    fn request_cover_art(&self) {
        SystemMedia::request_cover_art(self);
    }

    fn take_cover_art(&self) -> Option<Vec<u8>> {
        SystemMedia::take_cover_art(self)
    }

    fn take_error(&self) -> Option<String> {
        SystemMedia::take_error(self)
    }
}

/// Elemento interactivo del reproductor (para hover y acciones).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Previous,
    PlayPause,
    Next,
    Shuffle,
    Repeat,
    Seek,
}

/// Estilo visual de un botón circular.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlKind {
    /// Botón principal de reproducir/pausar (relleno de acento).
    Primary,
    /// Botones laterales de pista anterior/siguiente (vidrio).
    Side,
    /// Aleatorio y repetir: sin fondo si están inactivos y con tinte de acento si activos.
    Toggle,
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

/// Verdadero si la sesión permite buscar y conoce su duración.
pub fn can_seek(snapshot: &MediaSnapshot) -> bool {
    snapshot.can_seek && snapshot.duration_ms > 0
}

/// Posición (ms) correspondiente a una fracción `0..=1` de la barra, limitada a la duración.
pub fn position_from_fraction(fraction: f32, duration_ms: u64) -> u64 {
    if duration_ms == 0 {
        return 0;
    }
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (fraction as f64 * duration_ms as f64)
        .round()
        .clamp(0.0, duration_ms as f64) as u64
}

/// Destino de `seek` para una fracción de la barra; `None` si la sesión no permite buscar
/// o no tiene duración.
pub fn seek_target_from_fraction(snapshot: &MediaSnapshot, fraction: f32) -> Option<u64> {
    can_seek(snapshot).then(|| position_from_fraction(fraction, snapshot.duration_ms))
}

/// Fracción `0..=1` de la pista `track` que corresponde a la coordenada `x` (con límites).
pub fn fraction_at_x(track: Rect, x: f32) -> f32 {
    if track.w <= 0.0 {
        return 0.0;
    }
    ((x - track.x) / track.w).clamp(0.0, 1.0)
}

/// Destino de `seek` relativo a la posición actual (`delta_ms` positivo avanza); `None` si
/// la sesión no permite buscar o el resultado no cambia (ya está en el límite).
pub fn seek_step(snapshot: &MediaSnapshot, delta_ms: i64) -> Option<u64> {
    if !can_seek(snapshot) {
        return None;
    }
    let current = snapshot.position_ms.min(snapshot.duration_ms);
    let target = if delta_ms >= 0 {
        current
            .saturating_add(delta_ms as u64)
            .min(snapshot.duration_ms)
    } else {
        current.saturating_sub(delta_ms.unsigned_abs())
    };
    (target != current).then_some(target)
}

/// Panel de música del sistema.
pub struct MusicPanel {
    source: Box<dyn MediaSource>,
    prev_rect: Option<Rect>,
    play_rect: Option<Rect>,
    next_rect: Option<Rect>,
    shuffle_rect: Option<Rect>,
    repeat_rect: Option<Rect>,
    /// Pista de la barra (x y ancho para convertir clics en fracción; alto = zona de arrastre).
    seek_track: Option<Rect>,
    /// Zona clicable de la barra (pista con margen para la cabeza, 20 DIP de alto).
    seek_hit: Option<Rect>,
    /// Fracción `0..=1` de vista previa mientras se arrastra la barra.
    drag: Option<f32>,
    /// Control bajo el puntero.
    hover: Option<Control>,
    phase: f32,
    /// Portada ya decodificada y reducida de la pista actual, si ya se recibió.
    cover: Option<ImagePixels>,
    /// Clave `título\0artista` para la que se pidió la portada.
    cover_key: Option<String>,
    /// Ya se pidió la portada de esta pista (no se repite aunque no llegue).
    cover_requested: bool,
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
            shuffle_rect: None,
            repeat_rect: None,
            seek_track: None,
            seek_hit: None,
            drag: None,
            hover: None,
            phase: 0.0,
            cover: None,
            cover_key: None,
            cover_requested: false,
        }
    }

    /// Instantánea actual de la sesión de medios.
    pub fn snapshot(&self) -> MediaSnapshot {
        self.source.snapshot()
    }

    /// `true` solo mientras hay una sesión reproduciendo: la barra avanza y conviene
    /// el tick de refresco; en pausa o sin sesión la vista es estática.
    pub fn wants_ticks(&self) -> bool {
        let snapshot = self.source.snapshot();
        has_session(&snapshot) && snapshot.status == PlaybackStatus::Playing
    }

    /// Error de arranque del lector de medios, si lo hubo (se entrega una sola vez).
    pub fn take_error(&self) -> Option<String> {
        self.source.take_error()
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
    /// carátula reducida si el ancho baja de 480 DIP.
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
        self.shuffle_rect = None;
        self.repeat_rect = None;
        self.seek_track = None;
        self.seek_hit = None;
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
            self.hover = None;
            self.drag = None;
            draw_empty(painter, theme, width, height, embedded)
        }
    }

    /// Pide la portada una sola vez por pista y, si llega, la decodifica una vez a un
    /// tamaño pequeño. Sin portada disponible se queda el icono genérico: no se repiten
    /// peticiones en cada fotograma.
    fn refresh_cover(&mut self, snapshot: &MediaSnapshot) {
        if !has_session(snapshot) {
            self.cover = None;
            self.cover_key = None;
            self.cover_requested = false;
            let _ = self.source.take_cover_art();
            return;
        }
        let key = format!("{}\u{1f}{}", snapshot.title, snapshot.artist);
        if self.cover_key.as_deref() != Some(key.as_str()) {
            // La portada anterior pertenece a otra pista.
            self.cover = None;
            self.cover_key = Some(key);
            self.cover_requested = false;
        }
        if self.cover.is_some() {
            return;
        }
        if !self.cover_requested {
            self.source.request_cover_art();
            self.cover_requested = true;
        }
        if let Some(bytes) = self.source.take_cover_art() {
            self.cover = decode_image_scaled(&bytes, COVER_MAX_PX);
        }
    }

    /// Procesa un clic en coordenadas DIPs sobre los controles de la última vista dibujada.
    /// Sobre la barra (si la sesión permite buscar) inicia un arrastre con vista previa que
    /// confirma `mouse_up`; el resto de clics actúan directamente sobre la sesión.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let snapshot = self.source.snapshot();
        if self.seek_hit.is_some_and(|rect| rect.contains(x, y))
            && can_seek(&snapshot)
            && let Some(track) = self.seek_track
        {
            self.drag = Some(fraction_at_x(track, x));
            self.hover = Some(Control::Seek);
            return None;
        }
        // Cualquier otro clic descarta un arrastre pendiente (por si no llegó `mouse_up`).
        self.drag = None;
        if self.prev_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::Previous);
        } else if self.play_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::PlayPause);
        } else if self.next_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::Next);
        } else if self.shuffle_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::Shuffle);
        } else if self.repeat_rect.is_some_and(|rect| rect.contains(x, y)) {
            self.invoke(Control::Repeat);
        }
        None
    }

    /// Movimiento del puntero en coordenadas del panel. Si hay un arrastre de la barra,
    /// actualiza la fracción de vista previa (con límites en los extremos); si no, actualiza
    /// el hover de los controles. Devuelve `true` si hay que repintar.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if self.drag.is_some() {
            let Some(track) = self.seek_track else {
                return false;
            };
            let fraction = fraction_at_x(track, x);
            let changed = self.drag != Some(fraction);
            self.drag = Some(fraction);
            if self.hover != Some(Control::Seek) {
                self.hover = Some(Control::Seek);
                return true;
            }
            return changed;
        }
        let hover = self.control_at(x, y);
        if hover != self.hover {
            self.hover = hover;
            true
        } else {
            false
        }
    }

    /// Suelta del botón: si había un arrastre de la barra confirma la búsqueda en la
    /// posición de vista previa (limitada a la duración) y vuelve a dibujar. Devuelve `true`
    /// si había algo que confirmar.
    pub fn mouse_up(&mut self, _x: f32, _y: f32) -> bool {
        let Some(fraction) = self.drag.take() else {
            return false;
        };
        let snapshot = self.source.snapshot();
        if let Some(target) = seek_target_from_fraction(&snapshot, fraction) {
            self.source.seek(target);
        }
        true
    }

    /// Cancela un arrastre de la barra sin buscar. Devuelve `true` si había uno activo.
    pub fn cancel_drag(&mut self) -> bool {
        let had = self.drag.take().is_some();
        if had && self.hover == Some(Control::Seek) {
            self.hover = None;
        }
        had
    }

    /// Verdadero mientras se arrastra la barra de búsqueda (para capturar el ratón).
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    fn control_at(&self, x: f32, y: f32) -> Option<Control> {
        if self.prev_rect.is_some_and(|rect| rect.contains(x, y)) {
            Some(Control::Previous)
        } else if self.play_rect.is_some_and(|rect| rect.contains(x, y)) {
            Some(Control::PlayPause)
        } else if self.next_rect.is_some_and(|rect| rect.contains(x, y)) {
            Some(Control::Next)
        } else if self.shuffle_rect.is_some_and(|rect| rect.contains(x, y)) {
            Some(Control::Shuffle)
        } else if self.repeat_rect.is_some_and(|rect| rect.contains(x, y)) {
            Some(Control::Repeat)
        } else if self.seek_hit.is_some_and(|rect| rect.contains(x, y)) {
            Some(Control::Seek)
        } else {
            None
        }
    }

    /// Teclado: Espacio alterna reproducción; izquierda/derecha buscan ±5 s (Mayús ±30 s) y
    /// Ctrl+izquierda/derecha cambian de pista. Devuelve si se ejecutó la acción (los
    /// controles desactivados o en el límite se ignoran).
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match vk {
            VK_SPACE => !ctrl && !shift && self.invoke(Control::PlayPause),
            VK_LEFT if ctrl => self.invoke(Control::Previous),
            VK_RIGHT if ctrl => self.invoke(Control::Next),
            VK_LEFT => self.seek_relative(if shift {
                -SEEK_STEP_LARGE_MS
            } else {
                -SEEK_STEP_MS
            }),
            VK_RIGHT => self.seek_relative(if shift {
                SEEK_STEP_LARGE_MS
            } else {
                SEEK_STEP_MS
            }),
            _ => false,
        }
    }

    fn seek_relative(&self, delta_ms: i64) -> bool {
        let snapshot = self.source.snapshot();
        let Some(target) = seek_step(&snapshot, delta_ms) else {
            return false;
        };
        self.source.seek(target)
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
            Control::Previous if prev => {
                self.source.previous();
                true
            }
            Control::PlayPause if play => {
                self.source.play_pause();
                true
            }
            Control::Next if next => {
                self.source.next();
                true
            }
            Control::Shuffle if snapshot.can_shuffle => {
                self.source.set_shuffle(!snapshot.shuffle.unwrap_or(false))
            }
            Control::Repeat if snapshot.can_repeat => self.source.cycle_repeat(),
            _ => false,
        }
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
        let card = if embedded {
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
        if card.w <= 1.0 || card.h <= 1.0 {
            return Ok(());
        }
        if embedded {
            glass_card(painter, theme, card, EMBED_RADIUS)?;
        } else {
            painter.rounded_rect(card, CARD_RADIUS, theme.card)?;
            painter.round_rect_stroke(card, CARD_RADIUS, 1.0, theme.line)?;
        }

        let narrow = embedded && width < 480.0;
        let pad = if narrow { 12.0 } else { CARD_PAD };

        // Carátula real si hay bytes decodificables; si no, la genérica.
        let cover_max = if narrow { EMBED_COVER_NARROW } else { COVER };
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
                COVER_RADIUS,
                self.cover.as_ref(),
                (cover_side * 0.36).clamp(15.0, 40.0),
            )?;
        }

        // Pie: fuente de la sesión, discreta y alineada a la izquierda bajo la carátula.
        let source = snapshot.source_app.trim();
        if !source.is_empty() && cover_side > 1.0 {
            let label = ellipsize(painter, source, 10.5, 500, cover_rect.w);
            painter.text(
                &label,
                Rect::new(
                    cover_rect.x,
                    card.y + card.h - pad - FOOTER_H,
                    cover_rect.w,
                    FOOTER_H,
                ),
                TextStyle::new(10.5, 500, theme.muted, Align::Left),
            )?;
        }

        let col_x = cover_rect.x + cover_rect.w + if narrow { 14.0 } else { COVER_GAP };
        let col_w = (card.x + card.w - pad - col_x).max(0.0);
        let top = card.y + pad;
        if col_w > 1.0 {
            let title_size = if narrow { 18.0 } else { 20.0 };
            let (title, artist, album) = session_texts(snapshot);
            let title = ellipsize(painter, &title, title_size, 700, col_w);
            painter.text(
                &title,
                Rect::new(col_x, top + TITLE_TOP, col_w, 26.0),
                TextStyle::new(title_size, 700, theme.text, Align::Left),
            )?;
            let artist = ellipsize(painter, &artist, 13.0, 500, col_w);
            painter.text(
                &artist,
                Rect::new(col_x, top + ARTIST_TOP, col_w, 17.0),
                TextStyle::new(13.0, 500, theme.muted, Align::Left),
            )?;
            let album = ellipsize(painter, &album, 11.5, 400, col_w);
            painter.text(
                &album,
                Rect::new(col_x, top + ALBUM_TOP, col_w, 15.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
        }

        // Barra y tiempos bajo el texto; la barra es clicable y arrastrable.
        let time_w = (col_w * 0.16).clamp(34.0, 48.0);
        self.draw_seek(
            painter,
            theme,
            col_x,
            col_w,
            top + SEEK_CENTER,
            time_w,
            snapshot,
        )?;

        // Controles centrados en la columna de texto.
        self.draw_controls(painter, theme, col_x, col_w, card, pad, snapshot)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_seek(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        col_x: f32,
        col_w: f32,
        center_y: f32,
        time_w: f32,
        snapshot: &MediaSnapshot,
    ) -> Result<()> {
        if col_w < 40.0 {
            return Ok(());
        }
        let bar_x = col_x + time_w + TIME_GAP;
        let bar_w = (col_w - (time_w + TIME_GAP) * 2.0).max(0.0);
        let seekable = can_seek(snapshot);
        let fraction = self.drag.or_else(|| progress_fraction(snapshot));
        let dragging = self.drag.is_some();
        let active = dragging || self.hover == Some(Control::Seek);

        // Tiempos monoespaciados a los lados: actual (o destino durante el arrastre) y total.
        let duration = snapshot.duration_ms;
        let shown_position = match self.drag {
            Some(preview) if duration > 0 => position_from_fraction(preview, duration),
            _ => snapshot.position_ms.min(duration.max(snapshot.position_ms)),
        };
        let time_color = if dragging { theme.text } else { theme.muted };
        painter.text(
            &format_time(shown_position),
            Rect::new(col_x, center_y - 9.0, time_w, 18.0),
            TextStyle::mono(TIME_SIZE, 500, time_color, Align::Left),
        )?;
        let total = if duration > 0 {
            format_time(duration)
        } else {
            "--:--".to_string()
        };
        painter.text(
            &total,
            Rect::new(col_x + col_w - time_w, center_y - 9.0, time_w, 18.0),
            TextStyle::mono(TIME_SIZE, 500, theme.muted, Align::Right),
        )?;
        if bar_w <= 1.0 {
            return Ok(());
        }

        let track_h = if active && seekable {
            BAR_ACTIVE_H
        } else {
            BAR_TRACK_H
        };
        let track_y = center_y - track_h / 2.0;
        painter.rounded_rect(
            Rect::new(bar_x, track_y, bar_w, track_h),
            track_h / 2.0,
            theme.track,
        )?;
        match fraction {
            Some(fraction) => {
                let fraction = if fraction.is_finite() {
                    fraction.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fill_w = bar_w * fraction;
                if fill_w > 0.5 {
                    painter.rounded_rect(
                        Rect::new(bar_x, track_y, fill_w, track_h),
                        track_h / 2.0,
                        theme.load,
                    )?;
                }
                if active && seekable {
                    let thumb_x = bar_x + bar_w * fraction;
                    let r = if dragging { THUMB_DRAG_R } else { THUMB_R };
                    painter.rounded_rect(
                        Rect::new(thumb_x - r, center_y - r + 1.0, r * 2.0, r * 2.0),
                        r,
                        Rgba::BLACK.with_alpha(70),
                    )?;
                    painter.rounded_rect(
                        Rect::new(thumb_x - r, center_y - r, r * 2.0, r * 2.0),
                        r,
                        theme.text,
                    )?;
                }
            }
            None => {
                // Duración desconocida: segmento deslizante mientras suena.
                if snapshot.status == PlaybackStatus::Playing {
                    let width = (bar_w * 0.28).max(track_h).min(bar_w);
                    let x = bar_x + (bar_w - width) * self.phase;
                    painter.rounded_rect(
                        Rect::new(x, track_y, width, track_h),
                        track_h / 2.0,
                        theme.load,
                    )?;
                }
            }
        }

        // Zona clicable: la pista con margen para la cabeza y 20 DIP de alto.
        let hit = Rect::new(
            bar_x - SEEK_HIT_PAD,
            center_y - SEEK_HIT_H / 2.0,
            bar_w + SEEK_HIT_PAD * 2.0,
            SEEK_HIT_H,
        );
        painter.region(SEEK_ID, hit);
        self.seek_track = Some(Rect::new(
            bar_x,
            center_y - SEEK_HIT_H / 2.0,
            bar_w,
            SEEK_HIT_H,
        ));
        self.seek_hit = Some(hit);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_controls(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        col_x: f32,
        col_w: f32,
        card: Rect,
        pad: f32,
        snapshot: &MediaSnapshot,
    ) -> Result<()> {
        if col_w < 80.0 {
            return Ok(());
        }
        let cx = col_x + col_w / 2.0;
        let cy = card.y + card.h - pad - PLAY_R;
        let (prev_on, play_on, next_on) = controls_enabled(snapshot);

        let prev_rect = circle(cx - SIDE_DX, cy, SIDE_R);
        let play_rect = circle(cx, cy, PLAY_R);
        let next_rect = circle(cx + SIDE_DX, cy, SIDE_R);
        draw_control(
            painter,
            theme,
            PREV_ID,
            prev_rect,
            GLYPH_PREV,
            prev_on,
            ControlKind::Side,
            self.hover == Some(Control::Previous),
            false,
            16.0,
        )?;
        let play_glyph = if snapshot.status == PlaybackStatus::Playing {
            GLYPH_PAUSE
        } else {
            GLYPH_PLAY
        };
        draw_control(
            painter,
            theme,
            PLAY_ID,
            play_rect,
            play_glyph,
            play_on,
            ControlKind::Primary,
            self.hover == Some(Control::PlayPause),
            false,
            20.0,
        )?;
        draw_control(
            painter,
            theme,
            NEXT_ID,
            next_rect,
            GLYPH_NEXT,
            next_on,
            ControlKind::Side,
            self.hover == Some(Control::Next),
            false,
            16.0,
        )?;
        self.prev_rect = Some(prev_rect);
        self.play_rect = Some(play_rect);
        self.next_rect = Some(next_rect);

        // Aleatorio y repetir solo si la sesión los admite y cabe la fila de cinco botones.
        if col_w >= MIN_TOGGLE_COL_W && snapshot.can_shuffle {
            let rect = circle(cx - TOGGLE_DX, cy, TOGGLE_R);
            let active = snapshot.shuffle.unwrap_or(false);
            draw_control(
                painter,
                theme,
                SHUFFLE_ID,
                rect,
                GLYPH_SHUFFLE,
                true,
                ControlKind::Toggle,
                self.hover == Some(Control::Shuffle),
                active,
                14.0,
            )?;
            self.shuffle_rect = Some(rect);
        }
        if col_w >= MIN_TOGGLE_COL_W && snapshot.can_repeat {
            let rect = circle(cx + TOGGLE_DX, cy, TOGGLE_R);
            let mode = snapshot.repeat.unwrap_or_default();
            let glyph = if mode == RepeatMode::One {
                GLYPH_REPEAT_ONE
            } else {
                GLYPH_REPEAT_ALL
            };
            draw_control(
                painter,
                theme,
                REPEAT_ID,
                rect,
                glyph,
                true,
                ControlKind::Toggle,
                self.hover == Some(Control::Repeat),
                mode != RepeatMode::Off,
                14.0,
            )?;
            self.repeat_rect = Some(rect);
        }
        Ok(())
    }
}

/// Rectángulo de un botón circular centrado en `(cx, cy)`.
fn circle(cx: f32, cy: f32, r: f32) -> Rect {
    Rect::new(cx - r, cy - r, r * 2.0, r * 2.0)
}

/// Dibuja la portada real si hay bytes decodificables; si no o si falla, la carátula
/// genérica con el icono de música.
fn draw_cover(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    radius: f32,
    cover: Option<&ImagePixels>,
    glyph_size: f32,
) -> Result<()> {
    if let Some(image) = cover
        && painter.pixels(rect, radius, image).is_ok()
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
    let icon = Rect::new(PAD, HEADER_Y, HEADER_ICON, HEADER_ICON);
    painter.rounded_rect(icon, 9.0, theme.accent_soft)?;
    painter.icon(GLYPH_MUSIC, icon, 16.0, theme.accent, Align::Center)?;
    let text_x = PAD + HEADER_ICON + 10.0;
    let text_w = (width - text_x - PAD).max(0.0);
    if text_w <= 0.0 {
        return Ok(());
    }
    painter.text(
        title,
        Rect::new(text_x, HEADER_Y - 3.0, text_w, 22.0),
        TextStyle::new(22.0, 700, theme.text, Align::Left),
    )?;
    painter.text(
        subtitle,
        Rect::new(text_x, HEADER_Y + 17.0, text_w, 16.0),
        TextStyle::new(12.0, 400, theme.muted, Align::Left),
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
    } else {
        painter.rounded_rect(area, CARD_RADIUS, theme.card)?;
        painter.round_rect_stroke(area, CARD_RADIUS, 1.0, theme.line)?;
    }

    let heading = t_or("music.empty_title", "Reproduce algo en tu reproductor");
    let hint = t_or(
        "music.empty_hint",
        "Abre tu app de música y pulsa reproducir",
    );
    let gap_icon = 12.0;
    let heading_h = 22.0;
    let gap_text = 4.0;
    let hint_h = 18.0;
    let block_h = EMPTY_CIRCLE + gap_icon + heading_h + gap_text + hint_h;
    let top = area.y + ((area.h - block_h) / 2.0).max(8.0);
    let cx = area.x + area.w / 2.0;
    let icon_rect = Rect::new(cx - EMPTY_CIRCLE / 2.0, top, EMPTY_CIRCLE, EMPTY_CIRCLE);
    painter.rounded_rect(icon_rect, EMPTY_CIRCLE / 2.0, theme.accent_soft)?;
    painter.icon(GLYPH_MUSIC, icon_rect, 22.0, theme.accent, Align::Center)?;

    let text_w = (area.w - 48.0).max(0.0);
    painter.text(
        &heading,
        Rect::new(
            area.x + 24.0,
            top + EMPTY_CIRCLE + gap_icon,
            text_w,
            heading_h,
        ),
        TextStyle::new(15.0, 600, theme.text, Align::Center),
    )?;
    painter.text(
        &hint,
        Rect::new(
            area.x + 24.0,
            top + EMPTY_CIRCLE + gap_icon + heading_h + gap_text,
            text_w,
            hint_h,
        ),
        TextStyle::new(12.0, 400, theme.muted, Align::Center),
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
    kind: ControlKind,
    hovered: bool,
    active: bool,
    icon_size: f32,
) -> Result<()> {
    let radius = rect.w.min(rect.h) / 2.0;
    let (fill, color) = match kind {
        ControlKind::Primary => {
            if enabled {
                (theme.accent, theme.on_accent)
            } else {
                (theme.track, theme.muted)
            }
        }
        ControlKind::Side => {
            if enabled {
                let fill = if hovered {
                    theme.glass_hover
                } else {
                    theme.glass_strong
                };
                (fill, theme.text)
            } else {
                (theme.track.with_alpha(110), theme.muted.with_alpha(120))
            }
        }
        ControlKind::Toggle => {
            if active {
                (theme.accent_soft, theme.accent)
            } else if hovered {
                (theme.glass_hover, theme.text)
            } else {
                (Rgba::TRANSPARENT, theme.muted)
            }
        }
    };
    if fill.3 > 0 {
        painter.rounded_rect(rect, radius, fill)?;
    }
    if hovered && enabled {
        let ring = if kind == ControlKind::Primary {
            theme.on_accent.with_alpha(48)
        } else {
            theme.border
        };
        painter.round_rect_stroke(rect, radius, 1.0, ring)?;
    }
    painter.icon(glyph, rect, icon_size, color, Align::Center)?;
    painter.region(id, rect);
    Ok(())
}

/// Fuente simulada para las pruebas: registra las llamadas y actualiza su estado.
#[cfg(test)]
struct FakeInner {
    snapshot: Mutex<MediaSnapshot>,
    plays: AtomicUsize,
    nexts: AtomicUsize,
    prevs: AtomicUsize,
    seeks: Mutex<Vec<u64>>,
    shuffles: Mutex<Vec<bool>>,
    repeats: AtomicUsize,
    cover: Mutex<Option<Vec<u8>>>,
    cover_requests: AtomicUsize,
}

#[cfg(test)]
#[derive(Clone)]
struct FakeSource {
    inner: Arc<FakeInner>,
}

#[cfg(test)]
impl FakeSource {
    fn new(snapshot: MediaSnapshot) -> Self {
        Self {
            inner: Arc::new(FakeInner {
                snapshot: Mutex::new(snapshot),
                plays: AtomicUsize::new(0),
                nexts: AtomicUsize::new(0),
                prevs: AtomicUsize::new(0),
                seeks: Mutex::new(Vec::new()),
                shuffles: Mutex::new(Vec::new()),
                repeats: AtomicUsize::new(0),
                cover: Mutex::new(None),
                cover_requests: AtomicUsize::new(0),
            }),
        }
    }
}

#[cfg(test)]
impl MediaSource for FakeSource {
    fn snapshot(&self) -> MediaSnapshot {
        self.inner.snapshot.lock().unwrap().clone()
    }

    fn play_pause(&self) {
        self.inner.plays.fetch_add(1, Ordering::SeqCst);
    }

    fn next(&self) {
        self.inner.nexts.fetch_add(1, Ordering::SeqCst);
    }

    fn previous(&self) {
        self.inner.prevs.fetch_add(1, Ordering::SeqCst);
    }

    fn seek(&self, position_ms: u64) -> bool {
        let mut snapshot = self.inner.snapshot.lock().unwrap();
        if !snapshot.can_seek || snapshot.duration_ms == 0 {
            return false;
        }
        let target = position_ms.min(snapshot.duration_ms);
        self.inner.seeks.lock().unwrap().push(target);
        snapshot.position_ms = target;
        true
    }

    fn set_shuffle(&self, on: bool) -> bool {
        let mut snapshot = self.inner.snapshot.lock().unwrap();
        if !snapshot.can_shuffle {
            return false;
        }
        self.inner.shuffles.lock().unwrap().push(on);
        snapshot.shuffle = Some(on);
        true
    }

    fn cycle_repeat(&self) -> bool {
        let mut snapshot = self.inner.snapshot.lock().unwrap();
        if !snapshot.can_repeat {
            return false;
        }
        self.inner.repeats.fetch_add(1, Ordering::SeqCst);
        snapshot.repeat = Some(snapshot.repeat.unwrap_or_default().next());
        true
    }

    fn request_cover_art(&self) {
        self.inner.cover_requests.fetch_add(1, Ordering::SeqCst);
    }

    fn take_cover_art(&self) -> Option<Vec<u8>> {
        self.inner.cover.lock().unwrap().take()
    }
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

//! Cliente GSMTC (WinRT) con hilo MTA propio, eventos y portada.
//!
//! Diseño: un único hilo MTA (`dux-music`) posee el `GlobalSystemMediaTransportControlsSessionManager`
//! y la sesión actual. Los manejadores de eventos no llaman a WinRT ni bloquean: solo marcan
//! banderas y despiertan al hilo, que hace las lecturas asíncronas (`join`), actualiza la
//! instantánea y llama a `on_change` fuera de cualquier cerrojo. Los controles (`play_pause`,
//! `next`, `previous`, seek, aleatorio y repetir) tampoco bloquean al llamador: encolan la
//! petición y el hilo la ejecuta.
//!
//! `Position` es la posición en el instante `LastUpdatedTime`; mientras suena, la posición
//! efectiva es `Position + (ahora - LastUpdatedTime)`. Las lecturas nuevas del reproductor
//! se aplican con el reloj local: un desfase pequeño ajusta la velocidad (slew) y uno
//! grande (seek) o un cambio de pista reanclan; las lecturas estancadas se ignoran.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dux_contracts::media::{MediaController, MediaSnapshot, PlaybackStatus, RepeatMode};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IRandomAccessStream};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::Interface;

use crate::metadata::{
    friendly_app_name, ms_to_ticks, parse_title_artist, playback_status_from_raw,
    repeat_mode_from_raw, repeat_mode_to_raw, seek_target, timeline_ms,
};

const WAKE_SESSION: u32 = 1;
const WAKE_MEDIA: u32 = 2;
const WAKE_PLAYBACK: u32 = 4;
const WAKE_COVER: u32 = 8;
const WAKE_STOP: u32 = 16;
const WAKE_COMMAND: u32 = 32;

/// Cada cuánto se relee la posición del timeline mientras hay reproducción activa.
const POSITION_REFRESH: Duration = Duration::from_millis(1000);
/// Espera máxima del hilo antes de comprobar el reloj de posición.
const WAIT_SLICE: Duration = Duration::from_millis(250);
/// Tamaño máximo de la portada que se descarga en memoria.
const MAX_COVER_BYTES: u64 = 4 * 1024 * 1024;

/// Banderas pendientes con condvar: los manejadores despiertan al hilo sin bloquear.
struct Signal {
    pending: Mutex<u32>,
    condvar: Condvar,
}

impl Signal {
    fn new() -> Self {
        Self {
            pending: Mutex::new(0),
            condvar: Condvar::new(),
        }
    }

    fn raise(&self, flag: u32) {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *pending |= flag;
        self.condvar.notify_all();
    }

    fn take(&self) -> u32 {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *pending)
    }

    fn wait(&self, timeout: Duration) -> u32 {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *pending == 0 {
            let (guard, _) = self
                .condvar
                .wait_timeout(pending, timeout)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            pending = guard;
        }
        std::mem::take(&mut *pending)
    }
}

/// Estado de transporte del reproductor tal como lo informa GSMTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransportState {
    Playing,
    Paused,
    Stopped,
    /// `Changing`, `Opened`, `Closed` o desconocido: no reancla la barra.
    Transient,
}

impl TransportState {
    fn from_raw_status(raw: i32) -> Self {
        match raw {
            4 => Self::Playing,
            5 => Self::Paused,
            3 => Self::Stopped,
            _ => Self::Transient,
        }
    }
}

/// Lectura cruda del timeline. `position_ms` es `Position` tal como lo reporta el
/// reproductor (válido en `last_updated_ms`, no en el instante de lectura).
#[derive(Clone, Copy, Debug)]
struct TimelineReading {
    position_ms: u64,
    duration_ms: u64,
    /// `LastUpdatedTime` en ms Unix; 0 si falta o es anterior a 1970.
    last_updated_ms: u64,
    state: TransportState,
}

/// Posición efectiva en `now_ms` (reloj UTC en ms). Mientras suena se suma el tiempo
/// transcurrido desde `LastUpdatedTime`; en pausa se devuelve `Position` tal cual. Una
/// marca ausente, en el futuro o anterior a 1970 no suma nada, y se acota a la duración.
fn effective_position(
    now_ms: u64,
    position_ms: u64,
    last_updated_ms: u64,
    duration_ms: u64,
    playing: bool,
) -> u64 {
    let mut position = position_ms;
    if playing && last_updated_ms > 0 {
        position = position.saturating_add(now_ms.saturating_sub(last_updated_ms));
    }
    if duration_ms > 0 {
        position = position.min(duration_ms);
    }
    position
}

/// Diferencia (ms) a partir de la cual una lectura se considera un salto real de posición.
const SNAP_THRESHOLD_MS: f64 = 1200.0;
/// Ventana (ms) en la que se reparte la corrección de velocidad de un desfase.
const CORRECTION_WINDOW_MS: f64 = 2000.0;
/// Desfase (ms) por debajo del cual no se corrige la velocidad para no oscilar.
const RATE_DEADBAND_MS: f64 = 60.0;
/// Velocidad mínima y máxima de la barra durante la corrección (±10 %).
const MIN_RATE: f64 = 0.90;
const MAX_RATE: f64 = 1.10;
/// Ventana (ms) tras un seek propio en la que se ignoran lecturas que aún reflejan la
/// posición anterior hasta que el reproductor publica la nueva.
const SEEK_GUARD_MS: u64 = 1500;

/// Reloj local de la barra con la lógica pura de anclaje. `now_ms` es un reloj monótono
/// local y `wall_ms` el reloj UTC que se compara con `LastUpdatedTime`.
#[derive(Clone, Debug)]
struct TimelineCore {
    base_position_ms: u64,
    updated_at_ms: u64,
    rate: f64,
    /// Instante local en que termina la corrección de velocidad y vuelve a 1.0.
    rate_until_ms: u64,
    duration_ms: u64,
    playing: bool,
    state: TransportState,
    last_updated_ms: Option<u64>,
    last_raw_position_ms: Option<u64>,
    /// Hasta este instante local (exclusivo) se descartan lecturas frescas que contradicen
    /// un seek pedido por DUX; 0 si no hay guarda.
    seek_guard_until_ms: u64,
}

impl TimelineCore {
    fn new() -> Self {
        Self {
            base_position_ms: 0,
            updated_at_ms: 0,
            rate: 1.0,
            rate_until_ms: 0,
            duration_ms: 0,
            playing: false,
            state: TransportState::Transient,
            last_updated_ms: None,
            last_raw_position_ms: None,
            seek_guard_until_ms: 0,
        }
    }

    /// Limpia el estado (cambio de sesión o fin de sesión).
    fn reset(&mut self, now_ms: u64) {
        *self = Self::new();
        self.updated_at_ms = now_ms;
    }

    /// Posición mostrada sin redondear en `now_ms`. La corrección de velocidad dura
    /// `CORRECTION_WINDOW_MS`; después la barra sigue a velocidad normal.
    fn shown_f64(&self, now_ms: u64) -> f64 {
        if !self.playing {
            return self.base_position_ms as f64;
        }
        let elapsed = now_ms.saturating_sub(self.updated_at_ms);
        let window = self.rate_until_ms.saturating_sub(self.updated_at_ms);
        if self.rate != 1.0 && elapsed > window {
            self.base_position_ms as f64 + window as f64 * self.rate + (elapsed - window) as f64
        } else {
            self.base_position_ms as f64 + elapsed as f64 * self.rate
        }
    }

    /// Posición actual extrapolada según el estado de reproducción.
    fn position(&self, now_ms: u64) -> u64 {
        if !self.playing {
            return Self::clamp_duration(self.base_position_ms, self.duration_ms);
        }
        let elapsed = now_ms.saturating_sub(self.updated_at_ms);
        let window = self.rate_until_ms.saturating_sub(self.updated_at_ms);
        if self.rate == 1.0 || window == 0 || elapsed <= window {
            return extrapolate_rate(
                self.base_position_ms,
                elapsed,
                self.rate,
                self.duration_ms,
                true,
            );
        }
        let adjusted = (window as f64 * self.rate).round().max(0.0) as u64;
        let advanced = self
            .base_position_ms
            .saturating_add(adjusted)
            .saturating_add(elapsed - window);
        Self::clamp_duration(advanced, self.duration_ms)
    }

    fn clamp_duration(position_ms: u64, duration_ms: u64) -> u64 {
        if duration_ms > 0 {
            position_ms.min(duration_ms)
        } else {
            position_ms
        }
    }

    /// Una lectura es nueva si `LastUpdatedTime` avanzó (o es la primera). Sin marca
    /// válida solo cuenta como nueva si cambió `Position`; una lectura repetida
    /// (estancada) no debe reanclar la barra.
    fn reading_is_fresh(&self, last_updated_ms: u64, raw_position_ms: u64) -> bool {
        if last_updated_ms > 0 {
            self.last_updated_ms
                .is_none_or(|previous| last_updated_ms > previous)
        } else {
            match (self.last_updated_ms, self.last_raw_position_ms) {
                (Some(_), _) => true,
                (None, Some(previous)) => raw_position_ms != previous,
                (None, None) => true,
            }
        }
    }

    fn remember(&mut self, last_updated_ms: u64, raw_position_ms: u64) {
        self.last_updated_ms = (last_updated_ms > 0).then_some(last_updated_ms);
        self.last_raw_position_ms = Some(raw_position_ms);
    }

    fn anchor_exact(&mut self, position_ms: u64, now_ms: u64, playing: bool) {
        self.base_position_ms = position_ms;
        self.updated_at_ms = now_ms;
        self.rate = 1.0;
        self.rate_until_ms = now_ms;
        self.playing = playing;
    }

    /// Ancla la barra en la posición de un seek propio ya aceptado y activa la guarda para
    /// no retroceder con lecturas antiguas que el reproductor aún no ha reemplazado.
    fn seek_to(&mut self, now_ms: u64, position_ms: u64, playing: bool) {
        let clamped = Self::clamp_duration(position_ms, self.duration_ms);
        self.anchor_exact(clamped, now_ms, playing);
        self.seek_guard_until_ms = now_ms.saturating_add(SEEK_GUARD_MS);
    }

    /// Verdadero si la lectura contradice un seek propio todavía en guarda (se ignora).
    fn contradice_seek(&self, now_ms: u64, leida_ms: u64, mostrada_ms: u64) -> bool {
        self.seek_guard_until_ms > now_ms
            && leida_ms.abs_diff(mostrada_ms) > SNAP_THRESHOLD_MS as u64
    }

    /// Aplica una lectura del reproductor. Devuelve si movió el ancla.
    fn apply(&mut self, now_ms: u64, wall_ms: u64, reading: TimelineReading) -> bool {
        if reading.state == TransportState::Transient {
            // Changing/Opened no mueven la barra: se conserva ancla, velocidad y reloj.
            self.state = TransportState::Transient;
            return false;
        }
        let raw = Self::clamp_duration(reading.position_ms, reading.duration_ms);
        let fresh = self.reading_is_fresh(reading.last_updated_ms, raw);
        let previous_state = self.state;
        self.duration_ms = reading.duration_ms;
        self.state = reading.state;
        let elapsed_ms = now_ms.saturating_sub(self.updated_at_ms);
        match reading.state {
            TransportState::Playing => {
                let continuing = self.playing
                    && !matches!(
                        previous_state,
                        TransportState::Paused | TransportState::Stopped
                    );
                if continuing {
                    if !fresh {
                        // Lectura estancada: sigue el reloj local sin tocar el ancla.
                        return false;
                    }
                    let effective = effective_position(
                        wall_ms,
                        raw,
                        reading.last_updated_ms,
                        reading.duration_ms,
                        true,
                    );
                    // Lectura anterior a un seek propio: se descarta hasta que el
                    // reproductor publique la posición nueva o venza la guarda.
                    if self.contradice_seek(now_ms, effective, self.position(now_ms)) {
                        return false;
                    }
                    self.seek_guard_until_ms = 0;
                    // La base sigue en lo mostrado; solo se ajusta la velocidad.
                    let shown = self.shown_f64(now_ms).round().clamp(0.0, u64::MAX as f64) as u64;
                    let (base, rate) = reanchor(shown, 0, 1.0, effective, true);
                    self.base_position_ms = base;
                    self.rate = rate;
                    self.rate_until_ms = if rate == 1.0 {
                        now_ms
                    } else {
                        now_ms.saturating_add(CORRECTION_WINDOW_MS as u64)
                    };
                    self.updated_at_ms = now_ms;
                    self.remember(reading.last_updated_ms, raw);
                    true
                } else {
                    // Vuelta a Playing: ancla en la posición efectiva. Si venimos de una
                    // pausa y la marca no avanzó, es la marca de la pausa y no se debe
                    // contar el tiempo en pausa.
                    let paused_before = matches!(
                        previous_state,
                        TransportState::Paused | TransportState::Stopped
                    );
                    let effective = if paused_before && !fresh {
                        raw
                    } else {
                        effective_position(
                            wall_ms,
                            raw,
                            reading.last_updated_ms,
                            reading.duration_ms,
                            true,
                        )
                    };
                    self.anchor_exact(effective, now_ms, true);
                    self.remember(reading.last_updated_ms, raw);
                    true
                }
            }
            TransportState::Paused | TransportState::Stopped => {
                if fresh {
                    // En pausa una lectura anterior al seek propio no debe deshacerlo.
                    if self.contradice_seek(now_ms, raw, self.base_position_ms) {
                        return false;
                    }
                    self.seek_guard_until_ms = 0;
                    let target = if self.playing {
                        // Al dejar de sonar no se retrocede por una diferencia pequeña de
                        // reloj; solo un salto atrás grande (seek confirmado) se acepta.
                        let shown = Self::clamp_duration(
                            self.shown_f64(now_ms).round().clamp(0.0, u64::MAX as f64) as u64,
                            reading.duration_ms,
                        );
                        if raw.saturating_add(SNAP_THRESHOLD_MS as u64) < shown {
                            raw
                        } else {
                            raw.max(shown)
                        }
                    } else {
                        raw
                    };
                    self.anchor_exact(target, now_ms, false);
                    self.remember(reading.last_updated_ms, raw);
                    true
                } else if self.playing {
                    // Llegó la pausa antes de que el reproductor publique su timeline:
                    // se congela la posición mostrada en vez de retroceder a la vieja.
                    let shown = extrapolate_rate(
                        self.base_position_ms,
                        elapsed_ms,
                        self.rate,
                        reading.duration_ms,
                        true,
                    );
                    self.anchor_exact(shown, now_ms, false);
                    true
                } else {
                    false
                }
            }
            TransportState::Transient => false,
        }
    }

    /// Ancla en seco con una lectura (cambio de pista real o reinicio de sesión). Un
    /// estado transitorio conserva la barra donde estaba.
    fn force_apply(&mut self, now_ms: u64, wall_ms: u64, reading: TimelineReading) -> bool {
        if reading.state == TransportState::Transient {
            self.state = TransportState::Transient;
            return false;
        }
        let playing = reading.state == TransportState::Playing;
        let effective = effective_position(
            wall_ms,
            reading.position_ms,
            reading.last_updated_ms,
            reading.duration_ms,
            playing,
        );
        self.duration_ms = reading.duration_ms;
        self.state = reading.state;
        self.seek_guard_until_ms = 0;
        self.anchor_exact(effective, now_ms, playing);
        self.remember(
            reading.last_updated_ms,
            Self::clamp_duration(reading.position_ms, reading.duration_ms),
        );
        true
    }
}

/// Posición mostrada: avanza con el reloj a la velocidad indicada mientras suena y se
/// satura en la duración cuando se conoce.
fn extrapolate_rate(
    base_ms: u64,
    elapsed_ms: u64,
    rate: f64,
    duration_ms: u64,
    playing: bool,
) -> u64 {
    if !playing {
        return base_ms;
    }
    let delta = (elapsed_ms as f64 * rate).round().max(0.0) as u64;
    let advanced = base_ms.saturating_add(delta);
    if duration_ms > 0 {
        advanced.min(duration_ms)
    } else {
        advanced
    }
}

/// Calcula `(base, velocidad)` tras una lectura del reproductor. Un desfase mayor que
/// `SNAP_THRESHOLD_MS` es un salto real (seek) y se ancla exacto; si no, la base sigue en
/// la posición mostrada y solo se ajusta la velocidad (`diff / 2000 s`) dentro de ±10 %.
/// En pausa la posición leída es la real y no se extrapola.
fn reanchor(
    base_ms: u64,
    elapsed_ms: u64,
    rate: f64,
    reading_ms: u64,
    playing: bool,
) -> (u64, f64) {
    if !playing {
        return (reading_ms, 1.0);
    }
    let shown = base_ms as f64 + elapsed_ms as f64 * rate;
    let diff = reading_ms as f64 - shown;
    if diff.abs() > SNAP_THRESHOLD_MS {
        return (reading_ms, 1.0);
    }
    let new_base = shown.round().clamp(0.0, u64::MAX as f64) as u64;
    let new_rate = if diff.abs() < RATE_DEADBAND_MS {
        1.0
    } else {
        (1.0 + diff / CORRECTION_WINDOW_MS).clamp(MIN_RATE, MAX_RATE)
    };
    (new_base, new_rate)
}

/// Petición de control que el hilo ejecuta en orden (las que no son transporte simple).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Seek(u64),
    Shuffle(bool),
    Repeat(RepeatMode),
}

struct Shared {
    snapshot: RwLock<MediaSnapshot>,
    timeline: Mutex<TimelineCore>,
    /// Origen del reloj monótono local que usa la barra.
    clock_origin: Instant,
    cover: Mutex<Option<Vec<u8>>>,
    cover_key: Mutex<String>,
    signal: Signal,
    stop: AtomicBool,
    toggle_requests: AtomicU32,
    next_requests: AtomicU32,
    previous_requests: AtomicU32,
    commands: Mutex<Vec<Command>>,
    /// Error al obtener el gestor GSMTC; lo recoge `take_error` una sola vez.
    init_error: Mutex<Option<String>>,
    on_change: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    /// Instantánea sin extrapolar (última leída de la sesión).
    fn base_snapshot(&self) -> MediaSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn now_ms(&self) -> u64 {
        self.clock_origin.elapsed().as_millis() as u64
    }

    /// Instantánea con la posición del timeline extrapolada al instante actual.
    fn snapshot(&self) -> MediaSnapshot {
        let mut snapshot = self.base_snapshot();
        let timeline = self
            .timeline
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        snapshot.position_ms = timeline.position(self.now_ms());
        snapshot
    }

    fn reset_timeline(&self) {
        let now_ms = self.now_ms();
        self.timeline
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .reset(now_ms);
    }

    fn notify(&self) {
        (self.on_change)();
    }

    /// Encola una petición de control y despierta al hilo MTA. No bloquea.
    fn enqueue(&self, command: Command) -> bool {
        if self.stop.load(Ordering::SeqCst) {
            return false;
        }
        self.commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(command);
        self.signal.raise(WAKE_COMMAND);
        true
    }
}

/// Suscripción a los eventos de una sesión concreta; se da de baja al cambiar de sesión.
struct SessionHooks {
    session: GlobalSystemMediaTransportControlsSession,
    media_token: Option<i64>,
    playback_token: Option<i64>,
    timeline_token: Option<i64>,
}

impl SessionHooks {
    fn subscribe(session: GlobalSystemMediaTransportControlsSession, shared: &Arc<Shared>) -> Self {
        let media_handler = {
            let shared = Arc::clone(shared);
            TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                MediaPropertiesChangedEventArgs,
            >::new(move |_sender, _args| {
                shared.signal.raise(WAKE_MEDIA);
                Ok(())
            })
        };
        let playback_handler = {
            let shared = Arc::clone(shared);
            TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                PlaybackInfoChangedEventArgs,
            >::new(move |_sender, _args| {
                shared.signal.raise(WAKE_PLAYBACK);
                Ok(())
            })
        };
        let timeline_handler = {
            let shared = Arc::clone(shared);
            TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                TimelinePropertiesChangedEventArgs,
            >::new(move |_sender, _args| {
                shared.signal.raise(WAKE_PLAYBACK);
                Ok(())
            })
        };
        Self {
            media_token: session.MediaPropertiesChanged(&media_handler).ok(),
            playback_token: session.PlaybackInfoChanged(&playback_handler).ok(),
            timeline_token: session.TimelinePropertiesChanged(&timeline_handler).ok(),
            session,
        }
    }

    fn unsubscribe(&self) {
        if let Some(token) = self.media_token {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback_token {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline_token {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

fn reset_snapshot(shared: &Shared) -> bool {
    let mut snapshot = shared
        .snapshot
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let changed = *snapshot != MediaSnapshot::default();
    *snapshot = MediaSnapshot::default();
    drop(snapshot);
    shared.reset_timeline();
    // Las peticiones pendientes pertenecen a la sesión anterior.
    shared
        .commands
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    let cover_taken = shared
        .cover
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
        .is_some();
    *shared
        .cover_key
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = String::new();
    changed || cover_taken
}

/// Lee título, artista y álbum ya normalizados desde las propiedades de medios.
fn extract_metadata(
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> (String, String, String) {
    let title = props
        .Title()
        .map(|value| value.to_string_lossy())
        .unwrap_or_default();
    let artist = props
        .Artist()
        .map(|value| value.to_string_lossy())
        .unwrap_or_default();
    let album_artist = props
        .AlbumArtist()
        .map(|value| value.to_string_lossy())
        .unwrap_or_default();
    let album = props
        .AlbumTitle()
        .map(|value| value.to_string_lossy())
        .unwrap_or_default();
    let (title, artist) = parse_title_artist(&title, &artist, &album_artist);
    (title, artist, album.trim().to_string())
}

/// Abre el `Thumbnail` de la sesión y lee hasta 4 MB en memoria (en el hilo MTA).
fn load_thumbnail(
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let thumbnail = props.Thumbnail().ok()?;
    let stream = thumbnail.OpenReadAsync().ok()?.join().ok()?;
    let random_access: IRandomAccessStream = stream.cast().ok()?;
    let size = random_access.Size().ok()?;
    if size == 0 {
        return None;
    }
    let to_read = size.min(MAX_COVER_BYTES) as u32;
    let input = random_access.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(to_read).ok()?.join().ok()?;
    let mut bytes = vec![0u8; loaded as usize];
    let result = reader.ReadBytes(&mut bytes);
    let _ = reader.Close();
    result.ok()?;
    Some(bytes)
}

/// Actualiza la portada si cambió la clave del medio (o si `force`). Devuelve si cambió el estado.
fn update_cover(
    shared: &Shared,
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
    metadata: &(String, String, String),
    force: bool,
) -> bool {
    let key = format!("{}\u{1f}{}\u{1f}{}", metadata.0, metadata.1, metadata.2);
    {
        let current = shared
            .cover_key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !force && *current == key {
            return false;
        }
    }
    let bytes = load_thumbnail(props);
    *shared
        .cover_key
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = key;
    let mut cover = shared
        .cover
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let changed = *cover != bytes;
    *cover = bytes;
    changed
}

/// Actualiza los metadatos. Devuelve `(cambió algo, cambió el título de pista)`.
fn refresh_media(shared: &Shared, hooks: Option<&SessionHooks>) -> (bool, bool) {
    let Some(hooks) = hooks else {
        return (false, false);
    };
    let Ok(props) = hooks
        .session
        .TryGetMediaPropertiesAsync()
        .and_then(|operation| operation.join())
    else {
        return (false, false);
    };
    let metadata = extract_metadata(&props);
    let source_app = hooks
        .session
        .SourceAppUserModelId()
        .map(|id| friendly_app_name(&id.to_string_lossy()))
        .unwrap_or_default();
    let mut changed = false;
    let mut track_changed = false;
    {
        let mut snapshot = shared
            .snapshot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if snapshot.title != metadata.0 {
            track_changed = true;
            snapshot.title.clone_from(&metadata.0);
            changed = true;
        }
        if snapshot.artist != metadata.1 {
            snapshot.artist.clone_from(&metadata.1);
            changed = true;
        }
        if snapshot.album != metadata.2 {
            snapshot.album.clone_from(&metadata.2);
            changed = true;
        }
        if snapshot.source_app != source_app {
            snapshot.source_app = source_app;
            changed = true;
        }
    }
    changed |= update_cover(shared, &props, &metadata, false);
    (changed, track_changed)
}

fn refresh_cover(shared: &Shared, hooks: Option<&SessionHooks>) -> bool {
    let Some(hooks) = hooks else {
        return false;
    };
    let Ok(props) = hooks
        .session
        .TryGetMediaPropertiesAsync()
        .and_then(|operation| operation.join())
    else {
        return false;
    };
    let metadata = extract_metadata(&props);
    update_cover(shared, &props, &metadata, true)
}

/// Reloj UTC del sistema en ms Unix; cero si el reloj está antes de 1970.
fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Lee el timeline bruto de la sesión, con `Position` sin extrapolar y `LastUpdatedTime`
/// en ms Unix (0 si falta, es anterior a 1970 o no es válida).
fn session_timeline(hooks: &SessionHooks) -> Option<TimelineReading> {
    let timeline = hooks.session.GetTimelineProperties().ok()?;
    let start = timeline.StartTime().map(|span| span.duration).unwrap_or(0);
    let end = timeline.EndTime().map(|span| span.duration).unwrap_or(0);
    let position = timeline.Position().map(|span| span.duration).unwrap_or(0);
    let (position_ms, duration_ms) = timeline_ms(start, end, position);
    let last_updated_ms = timeline
        .LastUpdatedTime()
        .map(|time| {
            let unix = time.unix_millis();
            if unix > 0 { unix as u64 } else { 0 }
        })
        .unwrap_or(0);
    Some(TimelineReading {
        position_ms,
        duration_ms,
        last_updated_ms,
        state: TransportState::Transient,
    })
}

/// Relee estado de reproducción y timeline. Con `track_changed` ancla en seco (pista
/// nueva); si no, el anclaje es suave y las lecturas estancadas se ignoran.
fn refresh_playback_with(
    shared: &Shared,
    hooks: Option<&SessionHooks>,
    track_changed: bool,
) -> bool {
    let Some(hooks) = hooks else {
        return false;
    };
    let mut next = shared.base_snapshot();
    let mut transport = None;
    if let Ok(info) = hooks.session.GetPlaybackInfo() {
        if let Ok(status) = info.PlaybackStatus() {
            next.status = playback_status_from_raw(status.0);
            transport = Some(TransportState::from_raw_status(status.0));
        }
        if let Ok(controls) = info.Controls() {
            next.can_play = controls.IsPlayEnabled().unwrap_or(false);
            next.can_pause = controls.IsPauseEnabled().unwrap_or(false);
            next.can_next = controls.IsNextEnabled().unwrap_or(false);
            next.can_previous = controls.IsPreviousEnabled().unwrap_or(false);
            next.can_seek = controls.IsPlaybackPositionEnabled().unwrap_or(false);
            next.can_shuffle = controls.IsShuffleEnabled().unwrap_or(false);
            next.can_repeat = controls.IsRepeatEnabled().unwrap_or(false);
        }
        next.shuffle = info.IsShuffleActive().and_then(|value| value.Value()).ok();
        next.repeat = info
            .AutoRepeatMode()
            .and_then(|value| value.Value())
            .ok()
            .and_then(|mode| repeat_mode_from_raw(mode.0));
    }
    let reading = session_timeline(hooks);
    let now_ms = shared.now_ms();
    let wall_ms = unix_now_ms();
    {
        let mut timeline = shared
            .timeline
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let (Some(state), Some(mut reading)) = (transport, reading) {
            reading.state = state;
            if track_changed {
                timeline.force_apply(now_ms, wall_ms, reading);
            } else {
                timeline.apply(now_ms, wall_ms, reading);
            }
            next.position_ms = reading.position_ms;
            next.duration_ms = reading.duration_ms;
        }
    }
    let mut snapshot = shared
        .snapshot
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *snapshot == next {
        false
    } else {
        *snapshot = next;
        true
    }
}

fn refresh_playback(shared: &Shared, hooks: Option<&SessionHooks>) -> bool {
    refresh_playback_with(shared, hooks, false)
}

/// Relee el timeline tras un cambio de propiedades del medio: ancla en seco solo si
/// cambió la pista; para el mismo medio usa el anclaje suave.
fn refresh_timeline(shared: &Shared, hooks: Option<&SessionHooks>, track_changed: bool) -> bool {
    refresh_playback_with(shared, hooks, track_changed)
}

/// Toma la sesión actual del gestor y vuelve a suscribirse a sus eventos.
fn attach_session(
    shared: &Arc<Shared>,
    manager: &SessionManager,
    hooks: &mut Option<SessionHooks>,
) -> bool {
    if let Some(old) = hooks.take() {
        old.unsubscribe();
    }
    let session = match manager.GetCurrentSession() {
        Ok(session) => session,
        Err(_) => return reset_snapshot(shared),
    };
    *hooks = Some(SessionHooks::subscribe(session, shared));
    let mut changed = reset_snapshot(shared);
    let (media_changed, track_changed) = refresh_media(shared, hooks.as_ref());
    changed |= media_changed;
    changed |= refresh_playback_with(shared, hooks.as_ref(), track_changed);
    changed
}

/// Ejecuta los controles encolados por el hilo llamador; devuelve si ejecutó alguno.
fn run_commands(shared: &Shared, hooks: Option<&SessionHooks>) -> bool {
    let toggles = shared.toggle_requests.swap(0, Ordering::SeqCst);
    let nexts = shared.next_requests.swap(0, Ordering::SeqCst);
    let previous = shared.previous_requests.swap(0, Ordering::SeqCst);
    let commands: Vec<Command> = {
        let mut queue = shared
            .commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *queue)
    };
    if toggles == 0 && nexts == 0 && previous == 0 && commands.is_empty() {
        return false;
    }
    let Some(hooks) = hooks else {
        return false;
    };
    for _ in 0..toggles {
        let _ = hooks
            .session
            .TryTogglePlayPauseAsync()
            .and_then(|operation| operation.join());
    }
    for _ in 0..nexts {
        let _ = hooks
            .session
            .TrySkipNextAsync()
            .and_then(|operation| operation.join());
    }
    for _ in 0..previous {
        let _ = hooks
            .session
            .TrySkipPreviousAsync()
            .and_then(|operation| operation.join());
    }
    for command in commands {
        match command {
            Command::Seek(position_ms) => {
                let accepted = hooks
                    .session
                    .TryChangePlaybackPositionAsync(ms_to_ticks(position_ms))
                    .and_then(|operation| operation.join())
                    .unwrap_or(false);
                if accepted {
                    // Ancla la barra en el destino para no esperar al siguiente timeline.
                    let playing = shared.base_snapshot().status == PlaybackStatus::Playing;
                    let now_ms = shared.now_ms();
                    shared
                        .timeline
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .seek_to(now_ms, position_ms, playing);
                }
            }
            Command::Shuffle(on) => {
                let _ = hooks
                    .session
                    .TryChangeShuffleActiveAsync(on)
                    .and_then(|operation| operation.join());
            }
            Command::Repeat(mode) => {
                let _ = hooks
                    .session
                    .TryChangeAutoRepeatModeAsync(MediaPlaybackAutoRepeatMode(repeat_mode_to_raw(
                        mode,
                    )))
                    .and_then(|operation| operation.join());
            }
        }
    }
    true
}

fn worker(shared: Arc<Shared>) {
    // SAFETY: COM MTA propio del hilo; se libera al terminar si lo inicializamos aquí.
    let com_owned = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let manager = match SessionManager::RequestAsync().and_then(|operation| operation.join()) {
        Ok(manager) => manager,
        Err(error) => {
            *shared
                .init_error
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(format!(
                "no se pudo obtener la sesion de medios del sistema: {error}"
            ));
            shared.notify();
            if com_owned {
                // SAFETY: equilibra el CoInitializeEx correcto de este hilo.
                unsafe { CoUninitialize() };
            }
            return;
        }
    };
    let manager_handler = {
        let shared = Arc::clone(&shared);
        let handler = TypedEventHandler::<SessionManager, CurrentSessionChangedEventArgs>::new(
            move |_sender, _args| {
                shared.signal.raise(WAKE_SESSION);
                Ok(())
            },
        );
        manager.CurrentSessionChanged(&handler).ok()
    };

    let mut hooks: Option<SessionHooks> = None;
    let mut pending = WAKE_SESSION;
    let mut last_position = Instant::now();

    loop {
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        let flags = if pending != 0 {
            pending
        } else {
            let flags = shared.signal.wait(WAIT_SLICE);
            if shared.stop.load(Ordering::SeqCst) {
                break;
            }
            if flags == 0 {
                if last_position.elapsed() >= POSITION_REFRESH {
                    last_position = Instant::now();
                    if shared.snapshot().status == PlaybackStatus::Playing
                        && refresh_playback(&shared, hooks.as_ref())
                    {
                        shared.notify();
                    }
                }
                continue;
            }
            flags
        };

        let mut changed = false;
        if run_commands(&shared, hooks.as_ref()) {
            changed |= refresh_playback(&shared, hooks.as_ref());
            last_position = Instant::now();
        }
        if flags & WAKE_SESSION != 0 {
            changed |= attach_session(&shared, &manager, &mut hooks);
            last_position = Instant::now();
        }
        if flags & WAKE_MEDIA != 0 {
            let (media_changed, track_changed) = refresh_media(&shared, hooks.as_ref());
            changed |= media_changed;
            changed |= refresh_timeline(&shared, hooks.as_ref(), track_changed);
            last_position = Instant::now();
        }
        if flags & (WAKE_PLAYBACK | WAKE_COMMAND) != 0 {
            changed |= refresh_playback(&shared, hooks.as_ref());
            last_position = Instant::now();
        }
        if flags & WAKE_COVER != 0 {
            changed |= refresh_cover(&shared, hooks.as_ref());
        }
        if changed || flags & !WAKE_COMMAND != 0 {
            shared.notify();
        }
        pending = shared.signal.take();
    }

    if let Some(hooks) = hooks.take() {
        hooks.unsubscribe();
    }
    if let Some(token) = manager_handler {
        let _ = manager.RemoveCurrentSessionChanged(token);
    }
    drop(manager);
    if com_owned {
        // SAFETY: equilibra el CoInitializeEx correcto de este hilo.
        unsafe { CoUninitialize() };
    }
}

/// Control de la sesión de medios activa del sistema (GSMTC).
pub struct SystemMedia {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl SystemMedia {
    /// Arranca el hilo MTA y devuelve el control sin esperar a que GSMTC esté listo: la
    /// inicialización ocurre en el hilo y avisa con `on_change` (o deja el error para
    /// [`SystemMedia::take_error`]). `on_change` se invoca desde ese hilo cada vez que
    /// cambia la instantánea; debe ser rápido y no bloquear (por ejemplo, solo publicar
    /// un mensaje Win32). Funciona aunque no haya ninguna sesión activa.
    pub fn start(on_change: Box<dyn Fn() + Send + Sync>) -> Result<SystemMedia, String> {
        let shared = Arc::new(Shared {
            snapshot: RwLock::new(MediaSnapshot::default()),
            timeline: Mutex::new(TimelineCore::new()),
            clock_origin: Instant::now(),
            cover: Mutex::new(None),
            cover_key: Mutex::new(String::new()),
            signal: Signal::new(),
            stop: AtomicBool::new(false),
            toggle_requests: AtomicU32::new(0),
            next_requests: AtomicU32::new(0),
            previous_requests: AtomicU32::new(0),
            commands: Mutex::new(Vec::new()),
            init_error: Mutex::new(None),
            on_change,
        });
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("dux-music".to_string())
            .spawn(move || worker(worker_shared))
            .map_err(|error| format!("no se pudo crear el hilo de medios: {error}"))?;
        Ok(Self {
            shared,
            thread: Mutex::new(Some(handle)),
        })
    }

    /// Error al inicializar GSMTC, si lo hubo (se entrega una sola vez).
    pub fn take_error(&self) -> Option<String> {
        self.shared
            .init_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    /// Detiene el hilo, da de baja los eventos y espera a que termine. Idempotente.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.signal.raise(WAKE_STOP);
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.shared.stop.load(Ordering::SeqCst)
    }

    /// Pide al hilo que vuelva a leer la portada de la sesión actual (no bloquea).
    pub fn request_cover_art(&self) {
        if !self.is_stopped() {
            self.shared.signal.raise(WAKE_COVER);
        }
    }

    /// Devuelve las últimas imágenes de portada leídas (JPEG/PNG en bruto) y las consume.
    /// El hilo descarga la portada al cambiar el medio y cuando se llama a `request_cover_art`.
    pub fn take_cover_art(&self) -> Option<Vec<u8>> {
        self.shared
            .cover
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

impl Drop for SystemMedia {
    fn drop(&mut self) {
        self.stop();
    }
}

impl MediaController for SystemMedia {
    fn snapshot(&self) -> MediaSnapshot {
        self.shared.snapshot()
    }

    fn play_pause(&self) {
        if !self.is_stopped() {
            self.shared.toggle_requests.fetch_add(1, Ordering::SeqCst);
            self.shared.signal.raise(WAKE_COMMAND);
        }
    }

    fn next(&self) {
        if !self.is_stopped() {
            self.shared.next_requests.fetch_add(1, Ordering::SeqCst);
            self.shared.signal.raise(WAKE_COMMAND);
        }
    }

    fn previous(&self) {
        if !self.is_stopped() {
            self.shared.previous_requests.fetch_add(1, Ordering::SeqCst);
            self.shared.signal.raise(WAKE_COMMAND);
        }
    }

    fn seek(&self, position_ms: u64) -> bool {
        if self.is_stopped() {
            return false;
        }
        let snapshot = self.shared.base_snapshot();
        let Some(target) = seek_target(position_ms, snapshot.duration_ms, snapshot.can_seek) else {
            return false;
        };
        self.shared.enqueue(Command::Seek(target))
    }

    fn set_shuffle(&self, on: bool) -> bool {
        if self.is_stopped() || !self.shared.base_snapshot().can_shuffle {
            return false;
        }
        self.shared.enqueue(Command::Shuffle(on))
    }

    fn cycle_repeat(&self) -> bool {
        if self.is_stopped() {
            return false;
        }
        let snapshot = self.shared.base_snapshot();
        if !snapshot.can_repeat {
            return false;
        }
        let next = snapshot.repeat.unwrap_or_default().next();
        self.shared.enqueue(Command::Repeat(next))
    }
}

#[cfg(test)]
#[path = "../tests/unit/system_tests.rs"]
mod tests;

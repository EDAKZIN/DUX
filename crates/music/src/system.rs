//! Cliente GSMTC (WinRT) con hilo MTA propio, eventos y portada.
//!
//! Diseño: un único hilo MTA (`dux-music`) posee el `GlobalSystemMediaTransportControlsSessionManager`
//! y la sesión actual. Los manejadores de eventos no llaman a WinRT ni bloquean: solo marcan
//! banderas y despiertan al hilo, que hace las lecturas asíncronas (`join`), actualiza la
//! instantánea y llama a `on_change` fuera de cualquier cerrojo. Los controles (`play_pause`,
//! `next`, `previous`) tampoco bloquean al llamador: encolan la petición y el hilo la ejecuta.
//!
//! `Position` es la posición en el instante `LastUpdatedTime`; mientras suena, la posición
//! efectiva es `Position + (ahora - LastUpdatedTime)`. Las lecturas nuevas del reproductor
//! se aplican con el reloj local: un desfase pequeño ajusta la velocidad (slew) y uno
//! grande (seek) o un cambio de pista reanclan; las lecturas estancadas se ignoran.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dux_contracts::media::{MediaController, MediaSnapshot, PlaybackStatus};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStream};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::Interface;

use crate::metadata::{
    friendly_app_name, parse_title_artist, playback_status_from_raw, timeline_ms,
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
        }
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
    if toggles == 0 && nexts == 0 && previous == 0 {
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
    true
}

fn worker(shared: Arc<Shared>, ready: Sender<Result<(), String>>) {
    // SAFETY: COM MTA propio del hilo; se libera al terminar si lo inicializamos aquí.
    let com_owned = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let manager = match SessionManager::RequestAsync().and_then(|operation| operation.join()) {
        Ok(manager) => manager,
        Err(error) => {
            let _ = ready.send(Err(format!(
                "no se pudo obtener la sesion de medios del sistema: {error}"
            )));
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
    let _ = ready.send(Ok(()));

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
    /// Arranca el hilo MTA y obtiene el gestor GSMTC. `on_change` se invoca desde ese hilo
    /// cada vez que cambia la instantánea; debe ser rápido y no bloquear (por ejemplo, solo
    /// publicar un mensaje Win32). Funciona aunque no haya ninguna sesión activa.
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
            on_change,
        });
        let (ready, initialized) = mpsc::channel::<Result<(), String>>();
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("dux-music".to_string())
            .spawn(move || worker(worker_shared, ready))
            .map_err(|error| format!("no se pudo crear el hilo de medios: {error}"))?;
        match initialized.recv() {
            Ok(Ok(())) => Ok(Self {
                shared,
                thread: Mutex::new(Some(handle)),
            }),
            Ok(Err(message)) => {
                let _ = handle.join();
                Err(message)
            }
            Err(_) => {
                let _ = handle.join();
                Err("el hilo de medios termino antes de arrancar".to_string())
            }
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn extrapolacion_del_timeline() {
        // A velocidad normal avanza con el reloj local y se satura en la duración.
        assert_eq!(extrapolate_rate(30_000, 500, 1.0, 120_000, true), 30_500);
        assert_eq!(extrapolate_rate(119_800, 500, 1.0, 120_000, true), 120_000);
        // Con velocidad ajustada avanza solo esa fracción del tiempo.
        assert_eq!(extrapolate_rate(30_000, 1_000, 0.9, 120_000, true), 30_900);
        assert_eq!(extrapolate_rate(30_000, 1_000, 1.1, 120_000, true), 31_100);
        // Redondeo al milisegundo más cercano.
        assert_eq!(extrapolate_rate(30_000, 333, 0.9, 0, true), 30_300);
        assert_eq!(extrapolate_rate(30_000, 5, 0.5, 0, true), 30_003);
        // Sin duración conocida no hay tope.
        assert_eq!(extrapolate_rate(30_000, 500, 1.0, 0, true), 30_500);
        // En pausa o detenido devuelve la base sin avanzar.
        assert_eq!(extrapolate_rate(30_000, 5_000, 1.1, 120_000, false), 30_000);
        assert_eq!(extrapolate_rate(0, 1_000, 1.0, 0, false), 0);
        // El tiempo cero no cambia la posición y la suma no desborda.
        assert_eq!(extrapolate_rate(30_000, 0, 1.0, 0, true), 30_000);
        assert_eq!(extrapolate_rate(u64::MAX, 10, 1.0, 0, true), u64::MAX);
        assert_eq!(extrapolate_rate(u64::MAX, 10, 1.0, 60_000, true), 60_000);
        // La saturación en la duración también aplica con velocidad acelerada.
        assert_eq!(
            extrapolate_rate(119_950, 1_000, 1.1, 120_000, true),
            120_000
        );
    }

    #[test]
    fn reanclaje_suave_por_desfase_de_lectura() {
        // Lectura 300 ms por delante: no salta, acelera al máximo (+10 %).
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 31_300, true);
        assert_eq!(base, 31_000);
        assert!((rate - 1.10).abs() < 1e-9);
        // Lectura 400 ms por detrás: no retrocede, frena al mínimo (-10 %).
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 30_600, true);
        assert_eq!(base, 31_000);
        assert!((rate - 0.90).abs() < 1e-9);
        // Desfase intermedio: el ajuste es diff / 2000 sin tocar los topes.
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 31_100, true);
        assert_eq!(base, 31_000);
        assert!((rate - 1.05).abs() < 1e-9);
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 30_900, true);
        assert_eq!(base, 31_000);
        assert!((rate - 0.95).abs() < 1e-9);
        // Desfase dentro de la banda muerta: mantiene velocidad para no oscilar.
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 31_030, true);
        assert_eq!(base, 31_000);
        assert_eq!(rate, 1.0);
    }

    #[test]
    fn reanclaje_exacto_en_saltos_pausa_y_redondeo() {
        // Más de 1200 ms por delante: salto real (seek hacia delante).
        assert_eq!(reanchor(30_000, 1_000, 1.0, 32_500, true), (32_500, 1.0));
        // Más de 1200 ms por detrás: salto real (seek hacia atrás).
        assert_eq!(reanchor(30_000, 1_000, 1.0, 20_000, true), (20_000, 1.0));
        // Justo en el umbral todavía no es salto: corrige con la velocidad limitada.
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 32_200, true);
        assert_eq!(base, 31_000);
        assert!((rate - 1.10).abs() < 1e-9);
        let (base, rate) = reanchor(30_000, 1_000, 1.0, 29_800, true);
        assert_eq!(base, 31_000);
        assert!((rate - 0.90).abs() < 1e-9);
        // En pausa la posición es la real, sin extrapolar ni suavizar.
        assert_eq!(reanchor(30_000, 1_000, 1.1, 29_000, false), (29_000, 1.0));
        assert_eq!(reanchor(30_000, 1_000, 0.9, 31_000, false), (31_000, 1.0));
        // Redondeo del nuevo anclaje al milisegundo más cercano.
        let (base, rate) = reanchor(30_000, 333, 0.9, 30_300, true);
        assert_eq!(base, 30_300);
        assert_eq!(rate, 1.0);
        // Valores extremos sin desbordar.
        assert_eq!(reanchor(u64::MAX, 10, 1.0, 0, true), (0, 1.0));
        let (base, _) = reanchor(u64::MAX, 10, 1.0, u64::MAX, true);
        assert_eq!(base, u64::MAX);
    }

    /// Época UTC falsa para las pruebas (2023-11-14).
    const T0: u64 = 1_700_000_000_000;

    fn reading(
        position_ms: u64,
        duration_ms: u64,
        last_updated_ms: u64,
        state: TransportState,
    ) -> TimelineReading {
        TimelineReading {
            position_ms,
            duration_ms,
            last_updated_ms,
            state,
        }
    }

    /// Simula la barra mientras un reproductor publica timeline cada `period_ms` con
    /// `Position` y `LastUpdatedTime` estancados entre publicaciones; las lecturas del
    /// worker llegan cada ~1 s con desfase. Devuelve el error máximo respecto al reloj.
    fn simulate_publisher(period_ms: u64, total_ms: u64, read_offset_ms: u64) -> u64 {
        let mut core = TimelineCore::new();
        assert!(core.apply(0, T0, reading(0, 240_000, T0, TransportState::Playing)));
        let mut next_read = if read_offset_ms == 0 {
            1_000
        } else {
            read_offset_ms
        };
        let mut last = 0u64;
        let mut max_error = 0u64;
        for t in (55..=total_ms).step_by(55) {
            if t >= next_read {
                next_read += 1_000;
                let updated = (t / period_ms) * period_ms;
                core.apply(
                    t,
                    T0 + t,
                    reading(updated, 240_000, T0 + updated, TransportState::Playing),
                );
            }
            let shown = core.position(t);
            assert!(shown >= last, "retroceso en t={t}: {shown} < {last}");
            max_error = max_error.max(shown.abs_diff(t));
            last = shown;
        }
        max_error
    }

    #[test]
    fn posicion_efectiva_desde_last_updated_time() {
        // Sonando: Position es la posición en LastUpdatedTime; se suma el tiempo desde entonces.
        assert_eq!(
            effective_position(T0 + 5_000, 30_000, T0 + 2_500, 120_000, true),
            32_500
        );
        // En pausa se devuelve Position tal cual, sin extrapolar.
        assert_eq!(
            effective_position(T0 + 5_000, 30_000, T0 + 2_500, 120_000, false),
            30_000
        );
        // Marca en el futuro o ausente: no se suma nada.
        assert_eq!(
            effective_position(T0 + 5_000, 30_000, T0 + 6_000, 120_000, true),
            30_000
        );
        assert_eq!(
            effective_position(T0 + 5_000, 30_000, 0, 120_000, true),
            30_000
        );
        // Se acota a la duración conocida y satura sin desbordar.
        assert_eq!(
            effective_position(T0 + 50_000, 119_000, T0, 120_000, true),
            120_000
        );
        assert_eq!(effective_position(u64::MAX, u64::MAX, 1, 0, true), u64::MAX);
        // Sin duración conocida no hay tope.
        assert_eq!(
            effective_position(T0 + 5_000, 30_000, T0 + 2_500, 0, true),
            32_500
        );
        assert_eq!(
            effective_position(T0 + 5_000, 30_000, T0 + 2_500, 0, false),
            30_000
        );
    }

    #[test]
    fn simulacion_spotify_timeline_estancado_sin_saltos() {
        // Publica timeline cada 4 s con Position estancado entre publicaciones.
        assert!(simulate_publisher(4_000, 20_000, 0) <= 2);
        // Publicaciones cada 5 s y lecturas con desfase respecto al segundo exacto.
        assert!(simulate_publisher(5_000, 20_000, 700) <= 2);
        assert!(simulate_publisher(4_000, 20_000, 2_300) <= 2);
    }

    #[test]
    fn lectura_estancada_no_mueve_la_barra() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        core.apply(
            1_000,
            T0 + 1_000,
            reading(1_000, 200_000, T0 + 1_000, TransportState::Playing),
        );
        // Misma marca de tiempo repetida: se ignora y sigue el reloj local.
        core.apply(
            2_000,
            T0 + 2_000,
            reading(500, 200_000, T0 + 1_000, TransportState::Playing),
        );
        core.apply(
            3_000,
            T0 + 3_000,
            reading(500, 200_000, T0 + 1_000, TransportState::Playing),
        );
        assert_eq!(core.position(3_000), 3_000);
        // Marca más antigua que la última vista: también se ignora.
        core.apply(
            4_000,
            T0 + 4_000,
            reading(500, 200_000, T0, TransportState::Playing),
        );
        assert_eq!(core.position(4_000), 4_000);
        // Una marca nueva con la posición efectiva correcta mantiene velocidad normal.
        core.apply(
            4_000,
            T0 + 4_000,
            reading(4_000, 200_000, T0 + 4_000, TransportState::Playing),
        );
        assert_eq!(core.rate, 1.0);
        assert_eq!(core.position(5_000), 5_000);
    }

    #[test]
    fn pausa_y_reanudacion() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        assert_eq!(core.position(5_000), 5_000);
        // Pausa con timeline actualizado: la barra se congela en la posición leída.
        assert!(core.apply(
            5_000,
            T0 + 5_000,
            reading(5_000, 200_000, T0 + 5_000, TransportState::Paused)
        ));
        assert_eq!(core.position(8_000), 5_000);
        // Reanuda con marca nueva: sigue desde la posición de pausa.
        assert!(core.apply(
            10_000,
            T0 + 10_000,
            reading(5_000, 200_000, T0 + 10_000, TransportState::Playing)
        ));
        assert_eq!(core.position(10_000), 5_000);
        assert_eq!(core.position(11_500), 6_500);
        // Pausa y reanudación sin marca nueva (sigue la de la pausa): no cuenta la pausa.
        assert!(core.apply(
            12_000,
            T0 + 12_000,
            reading(7_000, 200_000, T0 + 12_000, TransportState::Paused)
        ));
        assert_eq!(core.position(20_000), 7_000);
        assert!(core.apply(
            30_000,
            T0 + 30_000,
            reading(7_000, 200_000, T0 + 12_000, TransportState::Playing)
        ));
        assert_eq!(core.position(30_000), 7_000);
        assert_eq!(core.position(31_000), 8_000);
    }

    #[test]
    fn pausa_con_timeline_estancado_no_retrocede() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        // Llega el aviso de pausa antes de que el reproductor publique el timeline.
        core.apply(
            5_000,
            T0 + 5_000,
            reading(0, 200_000, T0, TransportState::Paused),
        );
        assert_eq!(core.position(6_000), 5_000);
        assert_eq!(core.position(9_000), 5_000);
        // Después llega el timeline de pausa y se ajusta a la posición real.
        core.apply(
            9_100,
            T0 + 9_100,
            reading(5_000, 200_000, T0 + 5_000, TransportState::Paused),
        );
        assert_eq!(core.position(12_000), 5_000);
        // Una lectura nueva en pausa (por ejemplo, seek) se acepta tal cual.
        core.apply(
            12_100,
            T0 + 12_100,
            reading(5_200, 200_000, T0 + 12_000, TransportState::Paused),
        );
        assert_eq!(core.position(13_000), 5_200);
    }

    #[test]
    fn pausar_no_retrocede_por_desfase_pequeno_pero_si_acepta_seek_grande() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        // 100 ms por detrás de lo mostrado al pausar: se queda donde estaba la barra.
        core.apply(
            5_000,
            T0 + 5_000,
            reading(4_900, 200_000, T0 + 5_000, TransportState::Paused),
        );
        assert_eq!(core.position(6_000), 5_000);
        // Seek atrás confirmado (> 1200 ms) justo antes de pausar: se acepta.
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        core.apply(
            5_000,
            T0 + 5_000,
            reading(3_000, 200_000, T0 + 5_000, TransportState::Paused),
        );
        assert_eq!(core.position(6_000), 3_000);
    }

    #[test]
    fn seek_real_y_correccion_suave() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 300_000, T0, TransportState::Playing));
        // Seek hacia delante: marca nueva y salto > 1200 ms, se acepta.
        core.apply(
            2_000,
            T0 + 2_000,
            reading(90_000, 300_000, T0 + 2_000, TransportState::Playing),
        );
        assert_eq!(core.position(2_000), 90_000);
        // Desfase pequeño (+700 ms): no salta; acelera al +10 % sin retroceder.
        core.apply(
            3_000,
            T0 + 3_000,
            reading(91_700, 300_000, T0 + 3_000, TransportState::Playing),
        );
        assert_eq!(core.position(3_000), 91_000);
        assert!((core.rate - MAX_RATE).abs() < 1e-9);
        // Desfase pequeño (-200 ms): frena al -10 % sin retroceder.
        core.apply(
            4_000,
            T0 + 4_000,
            reading(91_900, 300_000, T0 + 4_000, TransportState::Playing),
        );
        assert_eq!(core.position(4_000), 92_100);
        assert!((core.rate - MIN_RATE).abs() < 1e-9);
        // Vuelve a coincidir: velocidad normal.
        core.apply(
            5_000,
            T0 + 5_000,
            reading(93_000, 300_000, T0 + 5_000, TransportState::Playing),
        );
        assert_eq!(core.position(5_000), 93_000);
        assert_eq!(core.rate, 1.0);
        // Seek hacia atrás: salto > 1200 ms, se acepta el retroceso.
        core.apply(
            6_000,
            T0 + 6_000,
            reading(1_000, 300_000, T0 + 6_000, TransportState::Playing),
        );
        assert_eq!(core.position(6_000), 1_000);
        assert_eq!(core.rate, 1.0);
    }

    #[test]
    fn la_correccion_de_velocidad_termina_a_los_dos_segundos() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        // Lectura efectiva 500 ms por delante: acelera al +10 % durante 2 s.
        core.apply(
            1_000,
            T0 + 1_000,
            reading(1_500, 200_000, T0 + 1_000, TransportState::Playing),
        );
        assert_eq!(core.position(1_000), 1_000);
        assert!((core.rate - MAX_RATE).abs() < 1e-9);
        // A los 2 s de corrección (t=3000) la velocidad vuelve a 1.0.
        assert_eq!(core.position(3_000), 3_200);
        assert_eq!(core.position(4_000), 4_200);
    }

    #[test]
    fn estados_transitorios_y_cambio_de_pista() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        // Changing con timeline nuevo: no reancla ni cambia la velocidad.
        core.apply(
            2_000,
            T0 + 2_000,
            reading(0, 200_000, T0 + 2_000, TransportState::Transient),
        );
        assert_eq!(core.position(2_000), 2_000);
        assert_eq!(core.position(2_500), 2_500);
        // Al volver a Playing con marca nueva se aplica la posición efectiva.
        core.apply(
            3_000,
            T0 + 3_000,
            reading(3_000, 200_000, T0 + 3_000, TransportState::Playing),
        );
        assert_eq!(core.position(3_000), 3_000);
        // Empezar en Opened/Changing no mueve la barra.
        let mut opened = TimelineCore::new();
        opened.force_apply(
            1_000,
            T0 + 1_000,
            reading(0, 200_000, T0 + 1_000, TransportState::Transient),
        );
        opened.apply(
            2_000,
            T0 + 2_000,
            reading(50_000, 200_000, T0 + 2_000, TransportState::Transient),
        );
        assert_eq!(opened.position(2_000), 0);
        // Cambio de pista real: ancla en seco a la posición efectiva nueva.
        core.force_apply(
            4_000,
            T0 + 4_000,
            reading(0, 180_000, T0 + 4_000, TransportState::Playing),
        );
        assert_eq!(core.position(5_000), 1_000);
        assert_eq!(core.duration_ms, 180_000);
        // En pausa, un cambio de pista ancla a la posición leída sin avanzar.
        core.force_apply(
            6_000,
            T0 + 6_000,
            reading(10_000, 180_000, T0 + 6_000, TransportState::Paused),
        );
        assert_eq!(core.position(7_000), 10_000);
    }

    #[test]
    fn sin_marca_de_tiempo_se_usa_position_y_se_ignoran_lecturas_estancadas() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, 0, TransportState::Playing));
        assert_eq!(core.position(1_000), 1_000);
        core.apply(
            1_000,
            T0 + 1_000,
            reading(1_000, 200_000, 0, TransportState::Playing),
        );
        assert_eq!(core.position(1_000), 1_000);
        core.apply(
            2_000,
            T0 + 2_000,
            reading(2_000, 200_000, 0, TransportState::Playing),
        );
        assert_eq!(core.position(2_000), 2_000);
        // Position estancada sin marca: sigue el reloj local.
        core.apply(
            3_000,
            T0 + 3_000,
            reading(2_000, 200_000, 0, TransportState::Playing),
        );
        core.apply(
            4_000,
            T0 + 4_000,
            reading(2_000, 200_000, 0, TransportState::Playing),
        );
        assert_eq!(core.position(4_000), 4_000);
        // Una fecha anterior a 1970 se trata como marca ausente.
        assert_eq!(effective_position(T0, 5_000, 0, 0, true), 5_000);
    }

    #[test]
    fn duracion_desconocida_y_cero() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(100, 0, T0, TransportState::Playing));
        // Sin duración no hay tope.
        assert_eq!(core.position(1_000), 1_100);
        // Cuando llega la duración se acota la posición mostrada.
        core.apply(
            1_000,
            T0 + 1_000,
            reading(100, 1_000, T0, TransportState::Playing),
        );
        assert_eq!(core.position(1_000), 1_000);
        // Duración 0 en pausa no altera la posición.
        let mut paused = TimelineCore::new();
        paused.apply(0, T0 + 1_000, reading(500, 0, T0, TransportState::Paused));
        assert_eq!(paused.position(2_000), 500);
    }

    #[test]
    fn reiniciar_limpia_el_estado() {
        let mut core = TimelineCore::new();
        core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
        core.apply(
            3_000,
            T0 + 3_000,
            reading(3_000, 200_000, T0 + 3_000, TransportState::Playing),
        );
        core.reset(4_000);
        assert_eq!(core.position(10_000), 0);
        // Tras reiniciar, una lectura con marca antigua se acepta como primera.
        core.apply(
            4_000,
            T0 + 4_000,
            reading(500, 200_000, T0 + 1_000, TransportState::Paused),
        );
        assert_eq!(core.position(5_000), 500);
    }

    #[test]
    fn arranca_sin_sesion_y_se_detiene_ordenadamente() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let media = match SystemMedia::start(Box::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        })) {
            Ok(media) => media,
            Err(error) => panic!("start no debe fallar: {error}"),
        };
        // Sin sesión activa la instantánea es válida (normalmente Closed).
        let snapshot = media.snapshot();
        assert!(snapshot.duration_ms == 0 || snapshot.position_ms <= snapshot.duration_ms);

        // Los controles no bloquean ni fallan aunque no haya sesión.
        media.play_pause();
        media.previous();
        media.next();

        let started = Instant::now();
        media.stop();
        assert!(media.is_stopped());
        assert!(started.elapsed() < Duration::from_secs(3));
        // stop es idempotente y Drop no vuelve a bloquear.
        media.stop();
        drop(media);
    }
}

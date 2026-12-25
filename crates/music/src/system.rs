//! Cliente GSMTC (WinRT) con hilo MTA propio, eventos y portada.
//!
//! Diseño: un único hilo MTA (`dux-music`) posee el `GlobalSystemMediaTransportControlsSessionManager`
//! y la sesión actual. Los manejadores de eventos no llaman a WinRT ni bloquean: solo marcan
//! banderas y despiertan al hilo, que hace las lecturas asíncronas (`join`), actualiza la
//! instantánea y llama a `on_change` fuera de cualquier cerrojo. Los controles (`play_pause`,
//! `next`, `previous`) tampoco bloquean al llamador: encolan la petición y el hilo la ejecuta.
//!
//! La posición se refresca cada 1000 ms mientras el estado es `Playing` releyendo el timeline
//! de la sesión; no se extrapola entre refrescos.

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

struct Shared {
    snapshot: RwLock<MediaSnapshot>,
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
    fn snapshot(&self) -> MediaSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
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

fn refresh_media(shared: &Shared, hooks: Option<&SessionHooks>) -> bool {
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
    let source_app = hooks
        .session
        .SourceAppUserModelId()
        .map(|id| friendly_app_name(&id.to_string_lossy()))
        .unwrap_or_default();
    let mut changed = false;
    {
        let mut snapshot = shared
            .snapshot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if snapshot.title != metadata.0 {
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
    changed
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

fn refresh_playback(shared: &Shared, hooks: Option<&SessionHooks>) -> bool {
    let Some(hooks) = hooks else {
        return false;
    };
    let mut next = shared.snapshot();
    if let Ok(info) = hooks.session.GetPlaybackInfo() {
        if let Ok(status) = info.PlaybackStatus() {
            next.status = playback_status_from_raw(status.0);
        }
        if let Ok(controls) = info.Controls() {
            next.can_play = controls.IsPlayEnabled().unwrap_or(false);
            next.can_pause = controls.IsPauseEnabled().unwrap_or(false);
            next.can_next = controls.IsNextEnabled().unwrap_or(false);
            next.can_previous = controls.IsPreviousEnabled().unwrap_or(false);
        }
    }
    if let Ok(timeline) = hooks.session.GetTimelineProperties() {
        let start = timeline.StartTime().map(|span| span.duration).unwrap_or(0);
        let end = timeline.EndTime().map(|span| span.duration).unwrap_or(0);
        let position = timeline.Position().map(|span| span.duration).unwrap_or(0);
        let (position_ms, duration_ms) = timeline_ms(start, end, position);
        next.position_ms = position_ms;
        next.duration_ms = duration_ms;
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
    changed |= refresh_media(shared, hooks.as_ref());
    changed |= refresh_playback(shared, hooks.as_ref());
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
            changed |= refresh_media(&shared, hooks.as_ref());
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

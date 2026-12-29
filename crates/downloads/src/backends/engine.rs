//! Motor de descargas: cola persistente, concurrencia acotada, pausa/reanudación, historial,
//! eventos y elección automática de backend (`probe`).
//!
//! Rutado de `probe` (en este orden):
//! 1. Extensión de archivo directa conocida -> backend directo (formato «Archivo»).
//! 2. Lista HLS (`.m3u8`/`.m3u`) -> backend HLS.
//! 3. Si está el sidecar `yt-dlp`, se prueban sus formatos; si responde, se usan.
//! 4. Si está el sidecar `gallery-dl` y la URL es de galería -> formato «Galería de imágenes».
//! 5. Página HTML -> recursos descargables con identificador `res:<url>` (backend directo u HLS),
//!    medios incrustados en scripts/JSON y, si hay varios, una lista `list:<url>` que los descarga
//!    todos.
//! 6. Cualquier otra URL -> backend directo como archivo genérico.
//!
//! Al enrutar un formato para `enqueue`, el prefijo `res:` se quita de la URL real y el backend
//! queda fijado en la entrada; el prefijo `list:` fija el backend de lista de página (`page-list`)
//! conservando la URL de la página. Los formatos sin prefijo se enrutan por URL/extensión: `.m3u8`
//! -> HLS, `gallery` -> gallery-dl, `direct` o extensión conocida -> directo, resto -> yt-dlp.
//!
//! Pausa/reanudación: el backend directo conserva `.part` y el motor recuerda su ruta
//! (`part_path`) para reanudar con `Range`; HLS descarta los segmentos temporales y vuelve a
//! empezar; yt-dlp y gallery-dl se relanzan (yt-dlp continúa sus `.part` propios si existen).
//! Cancelar elimina el `.part` del backend directo cuando el hilo termina.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::{CancelToken, Progress};

use crate::model::{DownloadEntry, DownloadEvent, DownloadId, DownloadState};
use crate::store::Store;

use super::direct::{DirectBackend, PartHook};
use super::discover;
pub use super::gallerydl::GALLERY_FORMAT_ID;
use super::gallerydl::GalleryDlBackend;
use super::hls::HlsBackend;
use super::pagelist::PageListBackend;
use super::ytdlp::YtDlpBackend;
use super::{has_direct_extension, is_hls_url, is_http_url};

/// Límite duro de descargas simultáneas.
pub const MAX_CONCURRENCY: usize = 8;
/// Cada cuánto se persiste el progreso en disco como máximo.
const PERSIST_INTERVAL: Duration = Duration::from_millis(500);
/// Tiempo máximo de espera de los hilos al cerrar.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackendKind {
    Direct,
    Hls,
    YtDlp,
    GalleryDl,
    /// Lista de recursos de una página (`PageListBackend`).
    List,
}

impl BackendKind {
    fn as_str(self) -> &'static str {
        match self {
            BackendKind::Direct => "direct",
            BackendKind::Hls => "hls",
            BackendKind::YtDlp => "yt-dlp",
            BackendKind::GalleryDl => "gallery-dl",
            BackendKind::List => "page-list",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "direct" => Some(BackendKind::Direct),
            "hls" => Some(BackendKind::Hls),
            "yt-dlp" => Some(BackendKind::YtDlp),
            "gallery-dl" => Some(BackendKind::GalleryDl),
            "page-list" => Some(BackendKind::List),
            _ => None,
        }
    }
}

/// Decide URL real y backend para una URL y un id de formato.
fn resolve_route(url: &str, format_id: &str) -> (String, BackendKind) {
    if let Some(actual) = format_id.strip_prefix("res:") {
        let kind = if is_hls_url(actual) {
            BackendKind::Hls
        } else {
            BackendKind::Direct
        };
        return (actual.to_string(), kind);
    }
    if let Some(actual) = format_id.strip_prefix("list:") {
        return (actual.to_string(), BackendKind::List);
    }
    if is_hls_url(url) {
        return (url.to_string(), BackendKind::Hls);
    }
    if format_id == GALLERY_FORMAT_ID || format_id.starts_with("gallery") {
        return (url.to_string(), BackendKind::GalleryDl);
    }
    if format_id == "direct" {
        return (url.to_string(), BackendKind::Direct);
    }
    if has_direct_extension(url) {
        return (url.to_string(), BackendKind::Direct);
    }
    (url.to_string(), BackendKind::YtDlp)
}

/// Normaliza el id de formato cuando viene de un recurso descubierto (`res:<url>`) o de la lista
/// de una página (`list:<url>`).
fn normalize_route(url: &str, format_id: &str) -> (String, BackendKind, String) {
    let (actual, kind) = resolve_route(url, format_id);
    let normalized_id = if format_id.starts_with("res:") {
        match kind {
            BackendKind::Hls => "source".to_string(),
            _ => "direct".to_string(),
        }
    } else if format_id.starts_with("list:") {
        "list".to_string()
    } else {
        format_id.to_string()
    };
    (actual, kind, normalized_id)
}

fn title_from_url(url: &str) -> String {
    if let Ok(parsed) = url::Url::parse(url) {
        if let Some(segment) = parsed
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            && !segment.is_empty()
        {
            return segment.to_string();
        }
        if let Some(host) = parsed.host_str() {
            return host.to_string();
        }
    }
    if url.trim().is_empty() {
        // Texto por defecto traducido por la interfaz con la clave `downloads.untitled`.
        "descarga".to_string()
    } else {
        url.to_string()
    }
}

/// Contexto de cancelación interna para `probe`.
struct ProbeCtx {
    token: CancelToken,
}

impl Progress for ProbeCtx {
    fn report(&self, _fraction: Option<f32>, _message: &str) {}

    fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }
}

fn probe_inner(url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError> {
    let url = url.trim();
    if !is_http_url(url) {
        return Err(DownloadError::new(format!(
            "solo se admiten URLs http o https: {url}"
        )));
    }
    if ctx.is_cancelled() {
        return Err(DownloadError::new("cancelado"));
    }
    if is_hls_url(url) {
        return HlsBackend::new().formats(url, ctx);
    }
    if has_direct_extension(url) {
        return DirectBackend::new().formats(url, ctx);
    }
    if YtDlpBackend::available() {
        if let Ok(formats) = YtDlpBackend::new().formats(url, ctx)
            && !formats.is_empty()
        {
            return Ok(formats);
        }
        if ctx.is_cancelled() {
            return Err(DownloadError::new("cancelado"));
        }
    }
    if GalleryDlBackend::available() && GalleryDlBackend::new().can_handle(url) {
        return GalleryDlBackend::new().formats(url, ctx);
    }
    match discover::detect_resources(url, ctx) {
        Ok(links) if !links.is_empty() => {
            let formats = links
                .into_iter()
                .map(|link| {
                    let id = if link.kind == dux_contracts::download::DownloadKind::Playlist {
                        format!("list:{}", link.url)
                    } else {
                        format!("res:{}", link.url)
                    };
                    DownloadFormat {
                        id,
                        label: link.label,
                        extension: link.extension.unwrap_or_default(),
                        kind: link.kind,
                        height: None,
                        bitrate_kbps: None,
                        size_bytes: None,
                    }
                })
                .collect();
            return Ok(formats);
        }
        Ok(_) => {}
        Err(_) if ctx.is_cancelled() => return Err(DownloadError::new("cancelado")),
        // Si la URL no es HTML (o falla el análisis), se intenta como archivo directo.
        Err(_) => {}
    }
    if ctx.is_cancelled() {
        return Err(DownloadError::new("cancelado"));
    }
    DirectBackend::new().formats(url, ctx)
}

/// Prueba qué backend y formatos puede ofrecer una URL (puede hacer red y lanzar procesos).
/// No tiene cancelación externa; usar `probe_cancellable` desde hilos con token.
pub fn probe(url: &str) -> Result<Vec<DownloadFormat>, DownloadError> {
    probe_inner(
        url,
        &ProbeCtx {
            token: CancelToken::new(),
        },
    )
}

/// Como `probe`, pero respetando `token` entre fases y dentro de los backends.
pub fn probe_cancellable(
    url: &str,
    token: CancelToken,
) -> Result<Vec<DownloadFormat>, DownloadError> {
    probe_inner(url, &ProbeCtx { token })
}

struct RunningTask {
    cancel: CancelToken,
}

struct State {
    entries: Vec<DownloadEntry>,
    next_id: u64,
    concurrency: usize,
    running: HashMap<DownloadId, RunningTask>,
    shutdown: bool,
}

struct EngineInner {
    store: Store,
    /// Carpeta de destino de las nuevas descargas (se puede cambiar en caliente).
    download_dir: RwLock<PathBuf>,
    state: Mutex<State>,
    idle: Condvar,
    events: Sender<DownloadEvent>,
    persist_lock: Mutex<()>,
}

struct TaskProgress {
    token: CancelToken,
}

impl Progress for TaskProgress {
    fn report(&self, _fraction: Option<f32>, _message: &str) {}

    fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }
}

impl EngineInner {
    fn persist(&self) {
        let _guard = self
            .persist_lock
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let snapshot = {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.entries.clone()
        };
        let _ = self.store.save(&snapshot);
    }

    fn emit(&self, event: DownloadEvent) {
        let _ = self.events.send(event);
    }

    fn notify_idle(&self) {
        self.idle.notify_all();
    }

    fn set_part_path(&self, id: DownloadId, path: PathBuf) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
            entry.part_path = Some(path);
        }
    }

    fn record_progress(&self, id: DownloadId, progress: &DownloadProgress) {
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) else {
                return;
            };
            if entry.state != DownloadState::Running {
                return;
            }
            if let Some(fraction) = progress.fraction {
                entry.fraction = Some(fraction.clamp(0.0, 1.0));
            }
            if let Some(downloaded) = progress.downloaded_bytes {
                entry.downloaded_bytes = downloaded;
            }
            if let Some(total) = progress.total_bytes {
                entry.total_bytes = Some(total);
            }
            entry.speed_bps = progress.speed_bytes_per_sec;
            entry.updated_at = Utc::now();
        }
        self.emit(DownloadEvent::Progress {
            id,
            progress: progress.clone(),
        });
    }

    /// Arranca hilos cooperantes hasta `concurrency`. Debe llamarse sin el lock tomado.
    fn dispatch(self: &Arc<Self>) {
        let mut to_start: Vec<(DownloadId, CancelToken)> = Vec::new();
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state.shutdown {
                return;
            }
            let limit = state.concurrency;
            if state.running.len() < limit {
                let queued: Vec<DownloadId> = state
                    .entries
                    .iter()
                    .filter(|entry| {
                        entry.state == DownloadState::Queued
                            && !state.running.contains_key(&entry.id)
                    })
                    .map(|entry| entry.id)
                    .collect();
                for id in queued {
                    if state.running.len() >= limit {
                        break;
                    }
                    let token = CancelToken::new();
                    state.running.insert(
                        id,
                        RunningTask {
                            cancel: token.clone(),
                        },
                    );
                    if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
                        entry.state = DownloadState::Running;
                        entry.error = None;
                        entry.speed_bps = None;
                        entry.updated_at = Utc::now();
                    }
                    to_start.push((id, token));
                }
            }
        }
        if to_start.is_empty() {
            return;
        }
        self.persist();
        for (id, token) in to_start {
            self.emit(DownloadEvent::Started(id));
            let inner = Arc::clone(self);
            let spawned = thread::Builder::new()
                .name(format!("dux-download-{}", id.0))
                .spawn(move || inner.run_entry(id, token));
            if spawned.is_err() {
                self.spawn_failed(id);
            }
        }
    }

    fn spawn_failed(self: &Arc<Self>, id: DownloadId) {
        let mut failed = false;
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.running.remove(&id);
            if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id)
                && entry.state == DownloadState::Running
            {
                entry.state = DownloadState::Failed;
                entry.error = Some("no se pudo iniciar el hilo de descarga".to_string());
                entry.speed_bps = None;
                entry.updated_at = Utc::now();
                failed = true;
            }
            self.idle.notify_all();
        }
        if failed {
            self.persist();
            self.emit(DownloadEvent::Failed {
                id,
                error: "no se pudo iniciar el hilo de descarga".to_string(),
            });
        }
        self.dispatch();
    }

    fn run_entry(self: Arc<Self>, id: DownloadId, token: CancelToken) {
        let entry = {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.entries.iter().find(|entry| entry.id == id).cloned()
        };
        let Some(entry) = entry else {
            self.finish_entry(id, Err(DownloadError::new("descarga eliminada")));
            return;
        };
        let request = DownloadRequest {
            url: entry.url.clone(),
            output_dir: entry.output_dir.clone(),
            format: DownloadFormat::new(
                entry.format_id.clone(),
                entry.format_label.clone(),
                entry.extension.clone(),
                entry.kind,
            ),
            referer: None,
        };
        let kind = BackendKind::parse(&entry.backend).unwrap_or(BackendKind::Direct);
        let backend: Box<dyn DownloadBackend> = match kind {
            BackendKind::Direct => {
                let weak = Arc::downgrade(&self);
                let hook: PartHook = Arc::new(move |path: PathBuf| {
                    if let Some(inner) = weak.upgrade() {
                        inner.set_part_path(id, path);
                    }
                });
                let mut direct = DirectBackend::new().with_part_hook(hook);
                if let Some(part) = entry.part_path.clone() {
                    direct = direct.with_resume_part(part);
                }
                Box::new(direct)
            }
            BackendKind::Hls => Box::new(HlsBackend::new()),
            BackendKind::YtDlp => Box::new(YtDlpBackend::new()),
            BackendKind::GalleryDl => Box::new(GalleryDlBackend::new()),
            BackendKind::List => Box::new(PageListBackend::new()),
        };
        let ctx = TaskProgress {
            token: token.clone(),
        };
        let inner = Arc::clone(&self);
        let mut last_persist = Instant::now() - PERSIST_INTERVAL;
        let mut on_progress = |progress: DownloadProgress| {
            inner.record_progress(id, &progress);
            if last_persist.elapsed() >= PERSIST_INTERVAL {
                inner.persist();
                last_persist = Instant::now();
            }
        };
        let result = backend.run(&request, &ctx, &mut on_progress);
        self.finish_entry(id, result);
    }

    fn finish_entry(self: &Arc<Self>, id: DownloadId, result: Result<PathBuf, DownloadError>) {
        let mut completed: Option<PathBuf> = None;
        let mut failed: Option<String> = None;
        let mut discard: Option<PathBuf> = None;
        let mut cleanup_part: Option<PathBuf> = None;
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.running.remove(&id);
            match result {
                Ok(path) => {
                    let mut keep = false;
                    if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
                        entry.part_path = None;
                        if entry.state == DownloadState::Cancelled {
                            entry.updated_at = Utc::now();
                        } else {
                            entry.state = DownloadState::Completed;
                            entry.file_path = Some(path.clone());
                            entry.fraction = Some(1.0);
                            entry.error = None;
                            entry.speed_bps = None;
                            entry.updated_at = Utc::now();
                            keep = true;
                        }
                    }
                    if keep {
                        completed = Some(path);
                    } else {
                        discard = Some(path);
                    }
                }
                Err(error) => {
                    if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
                        match entry.state {
                            DownloadState::Cancelled => {
                                cleanup_part = entry.part_path.take();
                            }
                            // Pausa o reanudación en curso: el estado ya lo fijó el usuario y el
                            // parcial se conserva.
                            DownloadState::Paused | DownloadState::Queued => {}
                            DownloadState::Running => {
                                entry.state = DownloadState::Failed;
                                entry.error = Some(error.to_string());
                                entry.speed_bps = None;
                                entry.updated_at = Utc::now();
                                failed = Some(error.to_string());
                            }
                            DownloadState::Completed | DownloadState::Failed => {}
                        }
                    }
                }
            }
            // Las limpiezas se hacen antes de soltar el lock para que `wait_idle` no observe
            // el estado terminal con archivos parciales aún en disco.
            if let Some(path) = discard.take() {
                let _ = fs::remove_file(path);
            }
            if let Some(part) = cleanup_part.take() {
                let _ = fs::remove_file(part);
            }
            self.idle.notify_all();
        }
        if let Some(error) = &failed {
            dux_core::logging::warn(&format!("descarga {id} fallida: {error}"));
        }
        self.persist();
        if let Some(path) = completed {
            self.emit(DownloadEvent::Completed { id, path });
        }
        if let Some(error) = failed {
            self.emit(DownloadEvent::Failed { id, error });
        }
        self.dispatch();
    }

    fn shutdown(&self) {
        let deadline = Instant::now() + SHUTDOWN_WAIT;
        let mut paused_ids: Vec<DownloadId> = Vec::new();
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state.shutdown && state.running.is_empty() {
                return;
            }
            state.shutdown = true;
            for task in state.running.values() {
                task.cancel.cancel();
            }
            for entry in state.entries.iter_mut() {
                if entry.state == DownloadState::Running {
                    entry.state = DownloadState::Paused;
                    entry.speed_bps = None;
                    entry.updated_at = Utc::now();
                    paused_ids.push(entry.id);
                }
            }
            while !state.running.is_empty() {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let (guard, _) = self
                    .idle
                    .wait_timeout(state, deadline - now)
                    .unwrap_or_else(|poison| poison.into_inner());
                state = guard;
            }
            self.idle.notify_all();
        }
        if !paused_ids.is_empty() {
            self.persist();
            for id in paused_ids {
                self.emit(DownloadEvent::Paused(id));
            }
        }
    }
}

/// Motor de descargas. Se crea con `Engine::new` y devuelve también el receptor de eventos.
pub struct Engine {
    inner: Arc<EngineInner>,
    load_notice: Option<String>,
}

impl Engine {
    /// Crea el motor cargando el historial persistido. Las entradas que estaban en curso pasan
    /// a `Paused` (ver `Store::load`). Devuelve el motor y el receptor de eventos.
    pub fn new(
        store_path: PathBuf,
        download_dir: PathBuf,
        concurrency: usize,
    ) -> (Self, Receiver<DownloadEvent>) {
        let store = Store::new(store_path);
        let (entries, notice) = store.load();
        let next_id = entries.iter().map(|entry| entry.id.0).max().unwrap_or(0) + 1;
        let (sender, receiver) = mpsc::channel();
        let inner = Arc::new(EngineInner {
            store,
            download_dir: RwLock::new(download_dir),
            state: Mutex::new(State {
                entries,
                next_id,
                concurrency: concurrency.clamp(1, MAX_CONCURRENCY),
                running: HashMap::new(),
                shutdown: false,
            }),
            idle: Condvar::new(),
            events: sender,
            persist_lock: Mutex::new(()),
        });
        (
            Self {
                inner,
                load_notice: notice,
            },
            receiver,
        )
    }

    /// Aviso de carga si el archivo de historial estaba corrupto y se apartó a `.bad`.
    pub fn load_notice(&self) -> Option<&str> {
        self.load_notice.as_deref()
    }

    /// Carpeta de destino actual de las nuevas descargas.
    pub fn download_dir(&self) -> PathBuf {
        self.inner
            .download_dir
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// Cambia la carpeta de destino de las nuevas descargas; las ya encoladas conservan la suya.
    pub fn set_download_dir(&self, dir: PathBuf) {
        *self
            .inner
            .download_dir
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = dir;
    }

    /// Encola una descarga y devuelve su identificador. `output_dir` usa la carpeta del motor
    /// si es `None`. La entrada nueva siempre empieza en `Queued` y se despacha si hay hueco.
    pub fn enqueue(
        &self,
        url: &str,
        format: DownloadFormat,
        output_dir: Option<PathBuf>,
    ) -> DownloadId {
        let (actual_url, backend, format_id) = normalize_route(url.trim(), &format.id);
        let mut normalized_format = format;
        normalized_format.id = format_id;
        let title = title_from_url(&actual_url);
        let dir = output_dir.unwrap_or_else(|| self.download_dir());
        let id = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let id = DownloadId(state.next_id);
            state.next_id += 1;
            let entry = DownloadEntry::new(
                id,
                actual_url,
                &normalized_format,
                dir,
                backend.as_str(),
                title,
            );
            state.entries.push(entry);
            id
        };
        self.inner.persist();
        self.inner.emit(DownloadEvent::Queued(id));
        self.inner.dispatch();
        id
    }

    /// Todas las entradas (activas y del historial), de la más reciente a la más antigua.
    pub fn list(&self) -> Vec<DownloadEntry> {
        let mut entries = {
            let state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.entries.clone()
        };
        entries.sort_by(|a, b| b.id.cmp(&a.id));
        entries
    }

    /// Solo entradas terminales (completadas, fallidas o canceladas), más recientes primero.
    pub fn history(&self) -> Vec<DownloadEntry> {
        let mut entries: Vec<DownloadEntry> = self
            .list()
            .into_iter()
            .filter(|entry| entry.state.is_terminal())
            .collect();
        entries.sort_by(|a, b| b.id.cmp(&a.id));
        entries
    }

    pub fn entry(&self, id: DownloadId) -> Option<DownloadEntry> {
        let state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        state.entries.iter().find(|entry| entry.id == id).cloned()
    }

    /// Pausa una descarga activa. En curso se cancela su señal (conservando `.part`), la
    /// entrada queda `Paused` y el hilo termina en segundo plano.
    pub fn pause(&self, id: DownloadId) -> bool {
        let changed = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let running_cancel = state.running.get(&id).map(|task| task.cancel.clone());
            let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) else {
                return false;
            };
            match entry.state {
                DownloadState::Running => {
                    if let Some(token) = running_cancel {
                        token.cancel();
                    }
                    entry.state = DownloadState::Paused;
                    entry.speed_bps = None;
                    entry.updated_at = Utc::now();
                    true
                }
                DownloadState::Queued => {
                    entry.state = DownloadState::Paused;
                    entry.updated_at = Utc::now();
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.inner.persist();
            self.inner.emit(DownloadEvent::Paused(id));
            self.inner.notify_idle();
            self.inner.dispatch();
        }
        changed
    }

    /// Reanuda una descarga en pausa (vuelve a `Queued` y entra en el reparto de concurrencia).
    pub fn resume(&self, id: DownloadId) -> bool {
        let changed = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state.shutdown {
                return false;
            }
            let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) else {
                return false;
            };
            if entry.state != DownloadState::Paused {
                return false;
            }
            entry.state = DownloadState::Queued;
            entry.error = None;
            entry.speed_bps = None;
            entry.updated_at = Utc::now();
            true
        };
        if changed {
            self.inner.persist();
            self.inner.emit(DownloadEvent::Resumed(id));
            self.inner.dispatch();
        }
        changed
    }

    /// Cancela una descarga activa. En curso la señal se atiende en el hilo, que elimina el
    /// `.part` al salir; en pausa o cola el `.part` se elimina de inmediato.
    pub fn cancel(&self, id: DownloadId) -> bool {
        let mut cleanup_part: Option<PathBuf> = None;
        let changed = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let running_cancel = state.running.get(&id).map(|task| task.cancel.clone());
            let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) else {
                return false;
            };
            match entry.state {
                DownloadState::Running => {
                    if let Some(token) = running_cancel {
                        token.cancel();
                    }
                    entry.state = DownloadState::Cancelled;
                    entry.speed_bps = None;
                    entry.updated_at = Utc::now();
                    true
                }
                DownloadState::Queued | DownloadState::Paused => {
                    cleanup_part = entry.part_path.take();
                    entry.state = DownloadState::Cancelled;
                    entry.speed_bps = None;
                    entry.updated_at = Utc::now();
                    true
                }
                _ => false,
            }
        };
        if changed {
            if let Some(part) = cleanup_part {
                let _ = fs::remove_file(part);
            }
            self.inner.persist();
            self.inner.emit(DownloadEvent::Cancelled(id));
            self.inner.notify_idle();
        }
        changed
    }

    /// Reintenta una descarga fallida o cancelada. Reutiliza el `.part` si quedó alguno.
    pub fn retry(&self, id: DownloadId) -> bool {
        let changed = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state.shutdown {
                return false;
            }
            let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) else {
                return false;
            };
            if !matches!(
                entry.state,
                DownloadState::Failed | DownloadState::Cancelled
            ) {
                return false;
            }
            entry.state = DownloadState::Queued;
            entry.error = None;
            entry.speed_bps = None;
            entry.fraction = None;
            entry.downloaded_bytes = 0;
            entry.total_bytes = None;
            entry.updated_at = Utc::now();
            true
        };
        if changed {
            self.inner.persist();
            self.inner.emit(DownloadEvent::Queued(id));
            self.inner.dispatch();
        }
        changed
    }

    /// Quita una entrada del historial o la cola (no mientras está en curso). Si estaba en
    /// pausa, elimina su `.part`; los archivos completados no se tocan.
    pub fn remove(&self, id: DownloadId) -> bool {
        let mut cleanup_part: Option<PathBuf> = None;
        let removed = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state.running.contains_key(&id) {
                return false;
            }
            let Some(index) = state.entries.iter().position(|entry| entry.id == id) else {
                return false;
            };
            if state.entries[index].state == DownloadState::Running {
                return false;
            }
            let entry = state.entries.remove(index);
            if entry.state == DownloadState::Paused {
                cleanup_part = entry.part_path;
            }
            true
        };
        if removed {
            if let Some(part) = cleanup_part {
                let _ = fs::remove_file(part);
            }
            self.inner.persist();
            self.inner.notify_idle();
        }
        removed
    }

    /// Borra del historial las entradas terminales y devuelve cuántas quitó.
    pub fn clear_history(&self) -> usize {
        let removed = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let before = state.entries.len();
            state.entries.retain(|entry| !entry.state.is_terminal());
            before - state.entries.len()
        };
        if removed > 0 {
            self.inner.persist();
            self.inner.notify_idle();
        }
        removed
    }

    /// Cambia el límite de descargas simultáneas (entre 1 y `MAX_CONCURRENCY`).
    pub fn set_concurrency(&self, concurrency: usize) {
        {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.concurrency = concurrency.clamp(1, MAX_CONCURRENCY);
        }
        self.inner.dispatch();
    }

    pub fn concurrency(&self) -> usize {
        let state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        state.concurrency
    }

    /// Espera hasta que no queden entradas en cola ni en curso (las pausadas no cuentan).
    /// Devuelve `false` si vence el tiempo. Pensado para pruebas y cierres controlados.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        loop {
            let idle = state.running.is_empty()
                && !state.entries.iter().any(|entry| {
                    matches!(entry.state, DownloadState::Queued | DownloadState::Running)
                });
            if idle {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _) = self
                .inner
                .idle
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|poison| poison.into_inner());
            state = guard;
        }
    }

    /// Prueba qué formatos ofrece una URL (ver rutado en la documentación del módulo).
    /// Puede bloquear por red y procesos: llamar desde un hilo de trabajo.
    pub fn probe(&self, url: &str) -> Result<Vec<DownloadFormat>, DownloadError> {
        probe(url)
    }

    /// Igual que `probe`, con token de cancelación.
    pub fn probe_cancellable(
        &self,
        url: &str,
        token: CancelToken,
    ) -> Result<Vec<DownloadFormat>, DownloadError> {
        probe_cancellable(url, token)
    }

    /// Alias de `probe`: formatos descubiertos (incluidos recursos `res:<url>` de una página).
    pub fn discover(&self, url: &str) -> Result<Vec<DownloadFormat>, DownloadError> {
        probe(url)
    }

    /// Detiene la cola y los hilos en curso (hasta 5 s) dejando lo interrumpido en `Paused`.
    pub fn shutdown(&self) {
        self.inner.shutdown();
    }

    /// Inserta o reemplaza entradas en el estado del motor (solo pruebas unitarias del crate).
    #[cfg(test)]
    pub(crate) fn insert_test_entries(&self, entries: Vec<DownloadEntry>) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        for entry in entries {
            state.entries.retain(|current| current.id != entry.id);
            state.next_id = state.next_id.max(entry.id.0 + 1);
            state.entries.push(entry);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
#[path = "../../tests/unit/backends_engine_tests.rs"]
mod tests;

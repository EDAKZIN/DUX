//! Captura opcional de FPS con dos fuentes: NVIDIA FrameView SDK (primaria) y PresentMon (respaldo).
//!
//! - **FrameView SDK** (`vendor/bin/frameview/fv-fps.exe`): sidecar propio que usa el SDK que
//!   instala NVIDIA App. Sin elevación, el SDK dispara el arranque del servicio `FvSvc`
//!   (LocalSystem) por trigger ETW y devuelve FPS por proceso (`AvgFPS`, 1 % low, p99 y
//!   latencia de presentación). El sidecar escribe líneas `fps,...` por stdout y `tick` al
//!   terminar cada ciclo; este módulo filtra, elige el proceso en primer plano (o el de más
//!   FPS) y publica el valor en la caché atómica.
//! - **PresentMon** (`vendor/bin/presentmon/PresentMon.exe`): respaldo cuando FrameView no
//!   está disponible o falla. Inicia su propia sesión ETW y requiere administrador o
//!   pertenecer al grupo "Usuarios de registro de rendimiento"; sin permiso devuelve el
//!   mensaje real de PresentMon.
//!
//! La captura nunca se lanza sola: la app llama a [`start_fps_capture`] tras una acción
//! explícita (mejor desde un hilo de trabajo: FrameView bloquea ~1,2 s y PresentMon ~0,7 s
//! mientras comprueba que el proceso arrancó). `sample()` solo lee [`cached_fps`]: devuelve
//! N/D si no hay captura o si no llegan datos frescos en 3 s.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dux_core::logging;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PCWSTR;

/// Subcarpeta de sidecars que contiene PresentMon (respaldo).
pub const FPS_SIDECAR_DIR: &str = "presentmon";
/// Nombre del ejecutable portable de PresentMon.
pub const FPS_SIDECAR_EXE: &str = "PresentMon.exe";
/// Subcarpeta de sidecars que contiene el sidecar de FrameView SDK.
pub const FPS_FRAMEVIEW_DIR: &str = "frameview";
/// Nombre del ejecutable del sidecar de FrameView SDK.
pub const FPS_FRAMEVIEW_EXE: &str = "fv-fps.exe";
/// Nombre de la sesión ETW propia para no chocar con una captura de PresentMon abierta.
pub const FPS_SESSION_NAME: &str = "DuxFpsCapture";
/// Ventana de suavizado del FPS de PresentMon en milisegundos.
const WINDOW_MS: u64 = 1000;
/// Antigüedad máxima de un dato para considerarlo fresco.
const STALE_MS: u64 = 3000;
/// Espera máxima para detectar que PresentMon murió al arrancar.
const STARTUP_PROBE_MS: u64 = 700;
/// Espera máxima para que el sidecar FrameView emita `ready` (arranque de FvSvc por trigger).
const FRAMEVIEW_STARTUP_TIMEOUT_MS: u64 = 6000;
/// Margen para que el sidecar FrameView cierre la sesión del SDK al parar la captura.
const FRAMEVIEW_STOP_GRACE_MS: u64 = 2500;
/// Vida máxima de un candidato FrameView sin recibir una fila nueva (el sidecar emite cada ~400 ms).
const FV_CANDIDATE_TTL_MS: u64 = 1200;
/// Límite superior razonable de FPS: el SDK usa 9999 como centinela de "sin datos".
const FV_MAX_FPS: f64 = 9000.0;
/// No crea ventana de consola visible.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Cadencia de consulta del proceso en primer plano.
const FOREGROUND_POLL_MS: u64 = 100;
/// Clave de registro del servicio de FrameView SDK que instala NVIDIA App.
const FV_SERVICE_KEY: &str = r"SYSTEM\CurrentControlSet\Services\FvSvc";
/// Valor `Start` de un servicio deshabilitado.
const SERVICE_DISABLED: u32 = 4;
/// Argumentos de PresentMon: CSV por stdout, sin estadísticas de consola, solo fotogramas
/// mostrados y sesión ETW propia (PresentMon decide si puede abrirla según permisos).
const FPS_ARGS: [&str; 6] = [
    "--output_stdout",
    "--no_console_stats",
    "--exclude_dropped",
    "--session_name",
    FPS_SESSION_NAME,
    "--stop_existing_session",
];

/// Backend activo de la captura de FPS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FpsBackend {
    /// NVIDIA FrameView SDK (primario, sin administrador, requiere NVIDIA App).
    FrameView,
    /// PresentMon portable (respaldo, ETW directo; requiere administrador o PLU).
    PresentMon,
}

impl FpsBackend {
    /// Identificador corto para la UI o los logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FrameView => "frameview",
            Self::PresentMon => "presentmon",
        }
    }
}

static FPS_CENTI: AtomicI32 = AtomicI32::new(-1);
static FPS_STAMP_MS: AtomicU64 = AtomicU64::new(u64::MAX);
static RUNNING: AtomicBool = AtomicBool::new(false);
static BACKEND: AtomicU8 = AtomicU8::new(0);
static FV_READY: AtomicBool = AtomicBool::new(false);
static CLOCK: OnceLock<Instant> = OnceLock::new();

struct Capture {
    backend: FpsBackend,
    child: Child,
    /// Extremo de escritura de stdin del sidecar FrameView: al soltarlo, el sidecar ve EOF
    /// y cierra la sesión del SDK de forma ordenada. PresentMon no lo usa.
    stdin: Option<ChildStdin>,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<String>>,
}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

fn monotonic_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn store_backend(backend: Option<FpsBackend>) {
    let value = match backend {
        Some(FpsBackend::FrameView) => 1,
        Some(FpsBackend::PresentMon) => 2,
        None => 0,
    };
    BACKEND.store(value, Ordering::SeqCst);
}

/// Backend de la captura en curso (`None` si no hay captura activa).
pub fn fps_backend() -> Option<FpsBackend> {
    match BACKEND.load(Ordering::SeqCst) {
        1 => Some(FpsBackend::FrameView),
        2 => Some(FpsBackend::PresentMon),
        _ => None,
    }
}

/// Ruta de `vendor/bin/presentmon/PresentMon.exe` (o `bin/presentmon` instalado), si existe.
pub fn presentmon_path() -> Option<PathBuf> {
    let dir = dux_core::sidecars::sidecar_dir()?;
    let path = dir.join(FPS_SIDECAR_DIR).join(FPS_SIDECAR_EXE);
    path.is_file().then_some(path)
}

/// Ruta de `vendor/bin/frameview/fv-fps.exe` (o `bin/frameview` instalado), si existe.
pub fn frameview_path() -> Option<PathBuf> {
    let dir = dux_core::sidecars::sidecar_dir()?;
    let path = dir.join(FPS_FRAMEVIEW_DIR).join(FPS_FRAMEVIEW_EXE);
    path.is_file().then_some(path)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Valor `Start` del servicio `FvSvc` en el registro (`None` si no existe o no se puede leer).
fn frameview_service_start() -> Option<u32> {
    let subkey = wide(FV_SERVICE_KEY);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let value = wide("Start");
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    let query = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    (query == ERROR_SUCCESS && size == size_of::<u32>() as u32).then_some(data)
}

/// `true` si `%SystemRoot%\System32\FvSDK_x64.dll` existe (lo instala NVIDIA App).
fn frameview_sdk_dll_present() -> bool {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("FvSDK_x64.dll").is_file()
}

/// Regla pura de disponibilidad de FrameView: sidecar presente, servicio `FvSvc` existente y
/// no deshabilitado, y DLL del SDK en System32. Los tres estados son inyectables en tests.
fn frameview_available_with(
    sidecar_present: bool,
    service_start: Option<u32>,
    sdk_dll_present: bool,
) -> bool {
    sidecar_present
        && sdk_dll_present
        && matches!(service_start, Some(start) if start != SERVICE_DISABLED)
}

/// `true` si FrameView SDK se puede usar en esta máquina (sidecar + FvSvc habilitado + DLL).
pub fn frameview_sdk_available() -> bool {
    frameview_available_with(
        frameview_path().is_some(),
        frameview_service_start(),
        frameview_sdk_dll_present(),
    )
}

/// Elección pura de backend: FrameView si está disponible; si no, PresentMon si está.
fn select_backend(frameview_available: bool, presentmon_available: bool) -> Option<FpsBackend> {
    if frameview_available {
        Some(FpsBackend::FrameView)
    } else if presentmon_available {
        Some(FpsBackend::PresentMon)
    } else {
        None
    }
}

/// `true` si la captura de FPS está activa (cualquiera de los dos backends).
pub fn fps_capture_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

/// FPS actual en caché: `None` si no hay captura, nunca se publicó o el último dato tiene más
/// de 3 s.
pub fn cached_fps() -> Option<f32> {
    fresh_fps(
        FPS_CENTI.load(Ordering::Relaxed),
        FPS_STAMP_MS.load(Ordering::Relaxed),
        monotonic_ms(),
    )
}

/// Regla pura de frescura: centésimas de FPS y marca de tiempo frente al reloj actual.
fn fresh_fps(centi: i32, stamp_ms: u64, now_ms: u64) -> Option<f32> {
    if centi < 0 || stamp_ms == u64::MAX {
        return None;
    }
    (now_ms.saturating_sub(stamp_ms) <= STALE_MS).then_some(centi as f32 / 100.0)
}

fn publish_fps(fps: f64) {
    if !fps.is_finite() || fps <= 0.0 || fps >= FV_MAX_FPS {
        return;
    }
    let centi = (fps * 100.0).round().clamp(0.0, i32::MAX as f64) as i32;
    FPS_STAMP_MS.store(monotonic_ms(), Ordering::Relaxed);
    FPS_CENTI.store(centi, Ordering::Relaxed);
}

fn reset_cache() {
    FPS_CENTI.store(-1, Ordering::Relaxed);
    FPS_STAMP_MS.store(u64::MAX, Ordering::Relaxed);
}

fn foreground_pid() -> Option<u32> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

// ---------------------------------------------------------------------------------------
// FrameView SDK: parseo de la salida del sidecar y selección de proceso
// ---------------------------------------------------------------------------------------

/// Línea interpretada de la salida de `fv-fps.exe`.
#[derive(Clone, Debug, PartialEq)]
enum FvLine {
    /// `ready`: el SDK quedó inicializado y suscrito; el sidecar empieza a muestrear.
    Ready,
    /// `tick`: fin de un ciclo de muestras; es el momento de elegir proceso.
    Tick,
    /// `fps,<pid>,<nombre>,<avg>,<low1>,<p99>,<latencia>`.
    Row(FvSample),
}

/// Fila de FPS por proceso emitida por el sidecar FrameView.
#[derive(Clone, Debug, PartialEq)]
struct FvSample {
    pid: u32,
    name: String,
    fps: f64,
    low1_fps: f64,
    p99_fps: f64,
    latency_ms: f64,
}

/// Parsea una línea del sidecar. Devuelve `None` para líneas vacías, comentarios (`#`),
/// filas mal formadas o valores fuera de rango (incluido el centinela 9999 de "sin datos").
fn parse_frameview_line(line: &str) -> Option<FvLine> {
    let line = line.trim_end_matches(['\r', '\n']);
    match line {
        "" => return None,
        "ready" => return Some(FvLine::Ready),
        "tick" => return Some(FvLine::Tick),
        _ => {}
    }
    if line.starts_with('#') {
        return None;
    }
    let fields: Vec<&str> = line.split(',').collect();
    if fields.len() != 7 || fields[0] != "fps" {
        return None;
    }
    let pid = fields[1]
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|pid| *pid != 0)?;
    let name = fields[2].trim();
    if name.is_empty() {
        return None;
    }
    let numero = |text: &str| -> Option<f64> {
        let value = text.trim().parse::<f64>().ok()?;
        value.is_finite().then_some(value)
    };
    let fps = numero(fields[3])?;
    if !(fps > 0.0 && fps < FV_MAX_FPS) {
        return None;
    }
    let low1_fps = numero(fields[4]).filter(|value| *value >= 0.0)?;
    let p99_fps = numero(fields[5]).filter(|value| *value >= 0.0)?;
    let latency_ms = numero(fields[6]).filter(|value| *value >= 0.0)?;
    Some(FvLine::Row(FvSample {
        pid,
        name: name.to_string(),
        fps,
        low1_fps,
        p99_fps,
        latency_ms,
    }))
}

/// Nombres que nunca se muestran como FPS del usuario: el compositor de Windows, DUX y el
/// propio sidecar.
fn frameview_name_excluded(name: &str) -> bool {
    ["dwm.exe", "dwm", "dux.exe", "fv-fps.exe"]
        .iter()
        .any(|excluded| name.eq_ignore_ascii_case(excluded))
}

#[derive(Clone, Debug)]
struct FvRow {
    name: String,
    fps: f64,
    low1_fps: f64,
    p99_fps: f64,
    latency_ms: f64,
    stamp_ms: u64,
}

/// Candidato elegido por [`FvTracker::select`].
#[derive(Clone, Debug, PartialEq)]
struct FvSelected {
    pid: u32,
    name: String,
    fps: f64,
    low1_fps: f64,
    p99_fps: f64,
    latency_ms: f64,
}

/// Último FPS por proceso recibido del sidecar FrameView, con marca de recepción local.
#[derive(Default)]
struct FvTracker {
    rows: HashMap<u32, FvRow>,
}

impl FvTracker {
    /// Registra una muestra; descarta PID 0, el proceso propio, nombres excluidos y valores
    /// fuera de rango. Devuelve `true` si se guardó.
    fn push(&mut self, sample: FvSample, now_ms: u64, own_pid: u32) -> bool {
        if sample.pid == 0 || sample.pid == own_pid {
            return false;
        }
        if frameview_name_excluded(&sample.name) {
            return false;
        }
        if !(sample.fps.is_finite() && sample.fps > 0.0 && sample.fps < FV_MAX_FPS) {
            return false;
        }
        if !sample.low1_fps.is_finite()
            || !sample.p99_fps.is_finite()
            || !sample.latency_ms.is_finite()
        {
            return false;
        }
        self.rows.insert(
            sample.pid,
            FvRow {
                name: sample.name,
                fps: sample.fps,
                low1_fps: sample.low1_fps,
                p99_fps: sample.p99_fps,
                latency_ms: sample.latency_ms,
                stamp_ms: now_ms,
            },
        );
        true
    }

    /// Elimina candidatos sin muestras recientes.
    fn prune(&mut self, now_ms: u64) {
        self.rows
            .retain(|_, row| now_ms.saturating_sub(row.stamp_ms) <= FV_CANDIDATE_TTL_MS);
    }

    /// Elige el proceso en primer plano si tiene datos frescos; si no, el de más FPS.
    fn select(&mut self, now_ms: u64, foreground_pid: Option<u32>) -> Option<FvSelected> {
        self.prune(now_ms);
        if let Some(pid) = foreground_pid
            && let Some(row) = self.rows.get(&pid)
        {
            return Some(Self::selected(pid, row));
        }
        self.rows
            .iter()
            .max_by(|(pid_a, a), (pid_b, b)| {
                a.fps
                    .total_cmp(&b.fps)
                    .then(a.stamp_ms.cmp(&b.stamp_ms))
                    .then(pid_b.cmp(pid_a))
            })
            .map(|(pid, row)| Self::selected(*pid, row))
    }

    fn selected(pid: u32, row: &FvRow) -> FvSelected {
        FvSelected {
            pid,
            name: row.name.clone(),
            fps: row.fps,
            low1_fps: row.low1_fps,
            p99_fps: row.p99_fps,
            latency_ms: row.latency_ms,
        }
    }
}

fn reader_loop_frameview(stdout: std::process::ChildStdout) {
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut tracker = FvTracker::default();
    let mut last_logged_pid: Option<u32> = None;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else {
            break;
        };
        match parse_frameview_line(&line) {
            Some(FvLine::Ready) => {
                FV_READY.store(true, Ordering::SeqCst);
            }
            Some(FvLine::Row(sample)) => {
                tracker.push(sample, monotonic_ms(), own_pid);
            }
            Some(FvLine::Tick) => {
                let now = monotonic_ms();
                if let Some(selected) = tracker.select(now, foreground_pid()) {
                    publish_fps(selected.fps);
                    if last_logged_pid != Some(selected.pid) {
                        logging::info(&format!(
                            "sensores: FPS con FrameView SDK: {} (pid {}, {:.1} FPS, 1% low {:.1}, p99 {:.1}, latencia {:.2} ms)",
                            selected.name,
                            selected.pid,
                            selected.fps,
                            selected.low1_fps,
                            selected.p99_fps,
                            selected.latency_ms
                        ));
                        last_logged_pid = Some(selected.pid);
                    }
                }
            }
            None => {}
        }
    }
    reset_cache();
    RUNNING.store(false, Ordering::SeqCst);
    store_backend(None);
}

// ---------------------------------------------------------------------------------------
// PresentMon (respaldo): CSV por stdout y agregación por proceso
// ---------------------------------------------------------------------------------------

/// Divide una línea CSV respetando comillas dobles y comas entrecomilladas.
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.trim_end_matches(['\r', '\n']).chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

/// Columnas útiles de la cabecera CSV de PresentMon (v1 y v2).
#[derive(Clone, Debug, PartialEq, Eq)]
struct CsvHeader {
    app: Option<usize>,
    pid: Option<usize>,
    ms_between: usize,
}

impl CsvHeader {
    fn parse(line: &str) -> Option<Self> {
        let clean = line.trim().trim_start_matches('\u{feff}');
        let columns = split_csv_line(clean);
        let find = |names: &[&str]| {
            columns.iter().position(|column| {
                let column = column.trim().trim_matches('"');
                names.iter().any(|name| column.eq_ignore_ascii_case(name))
            })
        };
        let ms_between = find(&["MsBetweenPresents", "msBetweenPresents"])?;
        Some(Self {
            app: find(&["Application", "ProcessName"]),
            pid: find(&["ProcessID", "PID"]),
            ms_between,
        })
    }
}

/// Fila de fotograma presentado extraída del CSV.
#[derive(Clone, Debug, PartialEq)]
struct FrameRecord {
    app: String,
    pid: u32,
    ms_between: f64,
}

fn parse_csv_row(line: &str, header: &CsvHeader) -> Option<FrameRecord> {
    let columns = split_csv_line(line);
    let ms_text = columns.get(header.ms_between)?.trim();
    if ms_text.is_empty() {
        return None;
    }
    let ms_between: f64 = ms_text.parse().ok()?;
    if !ms_between.is_finite() || ms_between <= 0.0 {
        return None;
    }
    let pid = header
        .pid
        .and_then(|index| columns.get(index))
        .and_then(|text| text.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let app = header
        .app
        .and_then(|index| columns.get(index))
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .unwrap_or("<unknown>")
        .to_string();
    Some(FrameRecord {
        app,
        pid,
        ms_between,
    })
}

/// Divide un FPS instantáneo de un intervalo entre presents; `None` si no es positivo.
fn fps_from_ms(ms_between: f64) -> Option<f64> {
    (ms_between.is_finite() && ms_between > 0.0).then(|| 1000.0 / ms_between)
}

#[derive(Default)]
struct AppFrames {
    app: String,
    samples: VecDeque<(u64, f64)>,
}

/// Ventana móvil de ~1 s por proceso; lógica pura y testeable con marcas de tiempo.
#[derive(Default)]
struct FpsTracker {
    apps: HashMap<u32, AppFrames>,
}

impl FpsTracker {
    fn prune(entry: &mut AppFrames, now_ms: u64) {
        while let Some(&(stamp, _)) = entry.samples.front() {
            if now_ms.saturating_sub(stamp) > WINDOW_MS {
                entry.samples.pop_front();
            } else {
                break;
            }
        }
    }

    fn average(entry: &AppFrames) -> Option<f64> {
        if entry.samples.is_empty() {
            return None;
        }
        let sum: f64 = entry.samples.iter().map(|(_, fps)| *fps).sum();
        Some(sum / entry.samples.len() as f64)
    }

    /// Registra un fotograma leído en `now_ms` y devuelve el FPS medio de su proceso.
    fn push(&mut self, record: &FrameRecord, now_ms: u64) -> Option<f64> {
        let fps = fps_from_ms(record.ms_between)?;
        let entry = self.apps.entry(record.pid).or_default();
        if !record.app.is_empty() {
            entry.app = record.app.clone();
        }
        entry.samples.push_back((now_ms, fps));
        Self::prune(entry, now_ms);
        Self::average(entry)
    }

    /// Proceso en primer plano si tiene fotogramas en la ventana; si no, el que más presenta.
    fn select(&mut self, now_ms: u64, foreground_pid: Option<u32>) -> Option<(u32, f64)> {
        let mut best: Option<(u32, usize, u64, f64)> = None;
        for (&pid, entry) in self.apps.iter_mut() {
            Self::prune(entry, now_ms);
            let Some(avg) = Self::average(entry) else {
                continue;
            };
            let count = entry.samples.len();
            let last = entry.samples.back().map_or(0, |(stamp, _)| *stamp);
            let better = match best {
                None => true,
                Some((_, best_count, best_last, _)) => {
                    count > best_count || (count == best_count && last > best_last)
                }
            };
            if better {
                best = Some((pid, count, last, avg));
            }
        }
        self.apps.retain(|_, entry| !entry.samples.is_empty());
        if let Some(pid) = foreground_pid.filter(|pid| *pid != 0)
            && let Some(entry) = self.apps.get(&pid)
            && let Some(avg) = Self::average(entry)
        {
            return Some((pid, avg));
        }
        best.map(|(pid, _, _, avg)| (pid, avg))
    }
}

fn reader_loop_presentmon(stdout: std::process::ChildStdout) {
    let mut reader = BufReader::new(stdout);
    let mut raw_line = Vec::new();
    let mut header: Option<CsvHeader> = None;
    let mut tracker = FpsTracker::default();
    let mut last_fg_poll: Option<u64> = None;
    let mut fg_pid: Option<u32> = None;
    loop {
        raw_line.clear();
        match reader.read_until(b'\n', &mut raw_line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&raw_line);
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            continue;
        }
        if header.is_none() {
            header = CsvHeader::parse(line);
            if header.is_none() {
                logging::warn("sensores: cabecera CSV de PresentMon no reconocida");
            }
            continue;
        }
        let Some(header) = header.as_ref() else {
            continue;
        };
        let Some(record) = parse_csv_row(line, header) else {
            continue;
        };
        let now = monotonic_ms();
        if last_fg_poll.is_none_or(|last| now.saturating_sub(last) >= FOREGROUND_POLL_MS) {
            fg_pid = foreground_pid();
            last_fg_poll = Some(now);
        }
        let _ = tracker.push(&record, now);
        if let Some((_pid, fps)) = tracker.select(now, fg_pid) {
            publish_fps(fps);
        }
    }
    reset_cache();
    RUNNING.store(false, Ordering::SeqCst);
    store_backend(None);
}

// ---------------------------------------------------------------------------------------
// Arranque y parada de la captura
// ---------------------------------------------------------------------------------------

/// Mensaje cuando no hay ninguna fuente de FPS disponible.
fn no_fps_source_error() -> String {
    "no hay fuente de FPS disponible: FrameView SDK no esta instalado (requiere NVIDIA App) y no se encontro PresentMon (vendor/bin/presentmon/PresentMon.exe); PresentMon sin permisos necesita administrador o pertenecer al grupo \"Performance Log Users\"".to_string()
}

/// Mensaje de error cuando un sidecar termina nada más arrancar (permisos/ETW/SDK, etc.).
fn format_startup_error(program: &str, stderr: &str, code: Option<i32>) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        match code {
            Some(code) => format!("{program} terminó al arrancar (código {code})"),
            None => format!("{program} terminó al arrancar"),
        }
    } else {
        format!("{program} no pudo iniciar la captura: {text}")
    }
}

fn spawn_stderr_reader(stderr: std::process::ChildStderr) -> Option<JoinHandle<String>> {
    thread::Builder::new()
        .name("dux-fps-err".to_string())
        .spawn(move || {
            let mut text = String::new();
            let _ = BufReader::new(stderr).read_to_string(&mut text);
            text
        })
        .ok()
}

/// Arranca el sidecar de FrameView SDK y espera a que emita `ready` o muera.
fn start_frameview() -> Result<Capture, String> {
    let exe = frameview_path().ok_or_else(|| {
        format!(
            "no se encontró el sidecar de FrameView ({FPS_FRAMEVIEW_DIR}/{FPS_FRAMEVIEW_EXE}); ejecuta scripts/build-fps-helper.ps1 o revisa la instalación"
        )
    })?;
    let pid = unsafe { GetCurrentProcessId() };
    reset_cache();
    FV_READY.store(false, Ordering::SeqCst);
    let mut child = Command::new(&exe)
        .arg(pid.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| {
            format!(
                "no se pudo ejecutar el sidecar de FrameView ({}): {error}",
                exe.display()
            )
        })?;
    let Some(stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("el sidecar de FrameView no expuso stdin".to_string());
    };
    let Some(stdout) = child.stdout.take() else {
        drop(stdin);
        let _ = child.kill();
        let _ = child.wait();
        return Err("el sidecar de FrameView no expuso stdout".to_string());
    };
    let Some(stderr) = child.stderr.take() else {
        drop(stdin);
        let _ = child.kill();
        let _ = child.wait();
        return Err("el sidecar de FrameView no expuso stderr".to_string());
    };
    let stderr_thread = spawn_stderr_reader(stderr);
    let reader = match thread::Builder::new()
        .name("dux-fps-fv".to_string())
        .spawn(move || reader_loop_frameview(stdout))
    {
        Ok(handle) => handle,
        Err(error) => {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            if let Some(handle) = stderr_thread {
                let _ = handle.join();
            }
            return Err(format!("no se pudo lanzar el lector de FrameView: {error}"));
        }
    };

    // El sidecar emite `ready` cuando ya está suscrito; si el SDK falla, termina antes.
    let deadline = Instant::now() + Duration::from_millis(FRAMEVIEW_STARTUP_TIMEOUT_MS);
    let mut exited = None;
    loop {
        if FV_READY.load(Ordering::SeqCst) {
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                exited = Some(status);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if exited.is_none() && !FV_READY.load(Ordering::SeqCst) {
        // Ni listo ni muerto: se pide al sidecar que pare y se espera un momento.
        drop(stdin);
        let grace = Instant::now() + Duration::from_millis(500);
        while Instant::now() < grace {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        let stderr_text = stderr_thread
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        reset_cache();
        let detalle = if stderr_text.trim().is_empty() {
            "sin respuesta del SDK".to_string()
        } else {
            stderr_text.trim().to_string()
        };
        return Err(format!(
            "el sidecar de FrameView no confirmó el arranque en {} ms ({detalle})",
            FRAMEVIEW_STARTUP_TIMEOUT_MS
        ));
    }
    if let Some(status) = exited {
        let _ = reader.join();
        let stderr_text = stderr_thread
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        reset_cache();
        let message = format_startup_error("FrameView", &stderr_text, status.code());
        return Err(message);
    }
    Ok(Capture {
        backend: FpsBackend::FrameView,
        child,
        stdin: Some(stdin),
        reader: Some(reader),
        stderr: stderr_thread,
    })
}

/// Arranca PresentMon y espera un momento a que muera si no puede abrir la sesión ETW.
fn start_presentmon() -> Result<Capture, String> {
    let exe = presentmon_path().ok_or_else(|| {
        format!(
            "no se encontró PresentMon ({FPS_SIDECAR_DIR}/{FPS_SIDECAR_EXE}); ejecuta scripts/fetch-presentmon.ps1 o revisa la instalación"
        )
    })?;
    reset_cache();
    let mut child = Command::new(&exe)
        .args(FPS_ARGS)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| {
            format!(
                "no se pudo ejecutar PresentMon ({}): {error}",
                exe.display()
            )
        })?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("PresentMon no expuso stdout".to_string());
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("PresentMon no expuso stderr".to_string());
    };
    let stderr_thread = spawn_stderr_reader(stderr);
    let reader = match thread::Builder::new()
        .name("dux-fps".to_string())
        .spawn(move || reader_loop_presentmon(stdout))
    {
        Ok(handle) => handle,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(handle) = stderr_thread {
                let _ = handle.join();
            }
            return Err(format!("no se pudo lanzar el lector de FPS: {error}"));
        }
    };

    // PresentMon falla en pocas decenas de milisegundos si no puede abrir la sesión ETW;
    // se sondea un momento para devolver su error real en vez de arrancar una captura vacía.
    let deadline = Instant::now() + Duration::from_millis(STARTUP_PROBE_MS);
    let mut exited = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exited = Some(status);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if let Some(status) = exited {
        let _ = reader.join();
        let stderr_text = stderr_thread
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        let message = format_startup_error("PresentMon", &stderr_text, status.code());
        logging::warn(&format!("sensores: {message}"));
        reset_cache();
        return Err(message);
    }
    Ok(Capture {
        backend: FpsBackend::PresentMon,
        child,
        stdin: None,
        reader: Some(reader),
        stderr: stderr_thread,
    })
}

/// Arranca la captura de FPS: FrameView SDK si está disponible; si falla o no está,
/// PresentMon como respaldo. Devuelve `Ok(())` si ya estaba activa.
///
/// Puede bloquear mientras comprueba el arranque (≈1,2 s con FrameView, hasta 6 s si el SDK
/// no responde; ≈0,7 s con PresentMon): llamar desde un hilo de trabajo, no desde la UI.
///
/// Errores: no hay ninguna fuente disponible, o FrameView falló y PresentMon tampoco pudo
/// iniciar su sesión ETW (por ejemplo, sin permisos: "failed to start trace session: access
/// denied"). Nunca pide elevación UAC.
pub fn start_fps_capture() -> Result<(), String> {
    let mut guard = CAPTURE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(capture) = guard.as_mut()
        && capture.child.try_wait().ok().flatten().is_none()
    {
        return Ok(());
    }
    if let Some(previous) = guard.take() {
        finish_capture(previous);
    }

    let frameview_available = frameview_sdk_available();
    let presentmon_present = presentmon_path().is_some();
    let Some(preferred) = select_backend(frameview_available, presentmon_present) else {
        return Err(no_fps_source_error());
    };

    let mut errores: Vec<String> = Vec::new();
    if preferred == FpsBackend::FrameView {
        match start_frameview() {
            Ok(capture) => {
                *guard = Some(capture);
                RUNNING.store(true, Ordering::SeqCst);
                store_backend(Some(FpsBackend::FrameView));
                return Ok(());
            }
            Err(error) => {
                logging::warn(&format!("sensores: FrameView no pudo iniciar: {error}"));
                errores.push(format!("FrameView: {error}"));
            }
        }
        if presentmon_present {
            match start_presentmon() {
                Ok(capture) => {
                    *guard = Some(capture);
                    RUNNING.store(true, Ordering::SeqCst);
                    store_backend(Some(FpsBackend::PresentMon));
                    return Ok(());
                }
                Err(error) => errores.push(format!("PresentMon: {error}")),
            }
        } else {
            errores.push(format!(
                "PresentMon: no instalado ({FPS_SIDECAR_DIR}/{FPS_SIDECAR_EXE})"
            ));
        }
        return Err(format!(
            "no se pudo iniciar la captura de FPS ({})",
            errores.join("; ")
        ));
    }

    match start_presentmon() {
        Ok(capture) => {
            *guard = Some(capture);
            RUNNING.store(true, Ordering::SeqCst);
            store_backend(Some(FpsBackend::PresentMon));
            Ok(())
        }
        Err(error) => Err(format!(
            "{error} (FrameView SDK no disponible: requiere NVIDIA App con FrameView SDK)"
        )),
    }
}

/// Detiene la captura si está activa, espera al proceso/lector y limpia la caché.
///
/// Con FrameView cierra primero stdin del sidecar para que cierre la sesión del SDK de forma
/// ordenada (dispara la parada de `FvSvc`); si no sale en ~2,5 s lo mata.
pub fn stop_fps_capture() {
    let capture = CAPTURE.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(capture) = capture {
        finish_capture(capture);
    }
    reset_cache();
    RUNNING.store(false, Ordering::SeqCst);
    store_backend(None);
}

fn finish_capture(mut capture: Capture) {
    match capture.backend {
        FpsBackend::FrameView => {
            // Soltar stdin: el sidecar ve EOF y ejecuta StopSession/DestroySession/Shutdown.
            drop(capture.stdin.take());
            let deadline = Instant::now() + Duration::from_millis(FRAMEVIEW_STOP_GRACE_MS);
            let mut exited = false;
            while Instant::now() < deadline {
                if let Ok(Some(_)) = capture.child.try_wait() {
                    exited = true;
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            if !exited {
                let _ = capture.child.kill();
                let _ = capture.child.wait();
            }
            if let Some(handle) = capture.reader.take() {
                let _ = handle.join();
            }
            let stderr_text = capture
                .stderr
                .take()
                .and_then(|handle| handle.join().ok())
                .unwrap_or_default();
            if !stderr_text.trim().is_empty() {
                logging::warn(&format!("sensores: FrameView: {}", stderr_text.trim()));
            }
        }
        FpsBackend::PresentMon => {
            let _ = capture.child.kill();
            let _ = capture.child.wait();
            if let Some(handle) = capture.reader.take() {
                let _ = handle.join();
            }
            let stderr_text = capture
                .stderr
                .take()
                .and_then(|handle| handle.join().ok())
                .unwrap_or_default();
            if !stderr_text.trim().is_empty() {
                logging::warn(&format!("sensores: PresentMon: {}", stderr_text.trim()));
            }
        }
    }
    reset_cache();
    RUNNING.store(false, Ordering::SeqCst);
    store_backend(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_v2() -> CsvHeader {
        CsvHeader::parse(
            "Application,ProcessID,SwapChainAddress,PresentRuntime,MsBetweenPresents,MsInPresentAPI",
        )
        .expect("cabecera v2")
    }

    #[test]
    fn cabeceras_v1_v2_y_bom() {
        let v2 = header_v2();
        assert_eq!(v2.app, Some(0));
        assert_eq!(v2.pid, Some(1));
        assert_eq!(v2.ms_between, 4);

        let v1 = CsvHeader::parse("Application,ProcessID,MsBetweenPresents").expect("v1");
        assert_eq!(v1.ms_between, 2);

        let con_bom =
            CsvHeader::parse("\u{feff}Application,ProcessID,MsBetweenPresents").expect("bom");
        assert_eq!(con_bom.app, Some(0));

        assert!(CsvHeader::parse("foo,bar,baz").is_none());
        // Sin columna de tiempo entre presents no hay FPS posible.
        assert!(CsvHeader::parse("Application,ProcessID").is_none());
    }

    #[test]
    fn filas_validas_comillas_y_descartes() {
        let header = header_v2();
        let row = parse_csv_row("\"Juego, S.A.\",4321,0x1,D3D11,16.6667,0.12", &header)
            .expect("fila valida");
        assert_eq!(row.app, "Juego, S.A.");
        assert_eq!(row.pid, 4321);
        assert!((row.ms_between - 16.6667).abs() < 1e-9);

        let row = parse_csv_row("app.exe,99,0x1,D3D11,\"8,33\",0.1", &header);
        assert!(
            row.is_none(),
            "coma decimal entrecomillada no es un numero valido"
        );
        assert!(parse_csv_row("app.exe,99,0x1,D3D11,0,0.1", &header).is_none());
        assert!(parse_csv_row("app.exe,99,0x1,D3D11,-5,0.1", &header).is_none());
        assert!(parse_csv_row("app.exe,99,0x1,D3D11,NA,0.1", &header).is_none());
        assert!(parse_csv_row("app.exe,99", &header).is_none());

        // Sin Application ni ProcessID usa valores por defecto.
        let minimo = CsvHeader::parse("MsBetweenPresents").unwrap();
        let row = parse_csv_row("10.0", &minimo).expect("fila minima");
        assert_eq!(row.app, "<unknown>");
        assert_eq!(row.pid, 0);
    }

    #[test]
    fn fps_instantaneo_desde_ms_between() {
        assert_eq!(fps_from_ms(16.0), Some(62.5));
        assert!((fps_from_ms(8.0).unwrap() - 125.0).abs() < 1e-9);
        assert_eq!(fps_from_ms(0.0), None);
        assert_eq!(fps_from_ms(-1.0), None);
        assert_eq!(fps_from_ms(f64::NAN), None);
        assert_eq!(fps_from_ms(f64::INFINITY), None);
    }

    #[test]
    fn tracker_suaviza_en_ventana_de_un_segundo() {
        let mut tracker = FpsTracker::default();
        let frame = |ms| FrameRecord {
            app: "juego.exe".to_string(),
            pid: 10,
            ms_between: ms,
        };
        // 4 fotogramas a 50 FPS (20 ms) en el mismo milisegundo: media 50.
        for _ in 0..4 {
            tracker.push(&frame(20.0), 100);
        }
        assert_eq!(tracker.select(100, None), Some((10, 50.0)));

        // Ventana nueva: un fotograma a 100 FPS (10 ms) 1500 ms después descarta lo viejo.
        tracker.push(&frame(10.0), 1600);
        assert_eq!(tracker.select(1600, None), Some((10, 100.0)));

        // Dos fotogramas más (100 FPS) mantienen la media en 100.
        tracker.push(&frame(10.0), 1610);
        tracker.push(&frame(10.0), 1620);
        let (_, fps) = tracker.select(1620, None).unwrap();
        assert!((fps - 100.0).abs() < 1e-9);

        // Sin fotogramas en más de 1 s la ventana queda vacía.
        assert_eq!(tracker.select(2700, None), None);
        assert_eq!(tracker.push(&frame(0.0), 2700), None);
    }

    #[test]
    fn tracker_prefiere_primer_plano_y_si_no_el_que_mas_presenta() {
        let mut tracker = FpsTracker::default();
        let frame = |pid, app: &str, ms| FrameRecord {
            app: app.to_string(),
            pid,
            ms_between: ms,
        };
        for _ in 0..3 {
            tracker.push(&frame(1, "poco.exe", 20.0), 100);
        }
        for _ in 0..10 {
            tracker.push(&frame(2, "mucho.exe", 10.0), 100);
        }
        // Sin primer plano gana el que más fotogramas tiene (pid 2, 100 FPS).
        assert_eq!(tracker.select(100, None), Some((2, 100.0)));
        // Con primer plano que sí presenta gana ese aunque presente menos.
        assert_eq!(tracker.select(100, Some(1)), Some((1, 50.0)));
        // Un primer plano sin fotogramas cae al que más presenta.
        assert_eq!(tracker.select(100, Some(999)), Some((2, 100.0)));
        // Pasada la ventana no queda ninguno.
        assert_eq!(tracker.select(2000, Some(1)), None);
    }

    #[test]
    fn frescura_de_la_cache() {
        assert_eq!(fresh_fps(-1, 1000, 1000), None);
        assert_eq!(fresh_fps(1234, u64::MAX, 1000), None);
        assert_eq!(fresh_fps(1234, 1000, 1000), Some(12.34));
        assert_eq!(fresh_fps(1234, 1000, 4000), Some(12.34));
        assert_eq!(fresh_fps(1234, 1000, 4001), None);
        // Un reloj que retrocede no invalida el dato.
        assert_eq!(fresh_fps(1234, 5000, 4000), Some(12.34));
    }

    #[test]
    fn argumentos_de_presentmon_sin_elevacion() {
        assert!(FPS_ARGS.contains(&"--output_stdout"));
        assert!(FPS_ARGS.contains(&"--no_console_stats"));
        assert!(FPS_ARGS.contains(&"--exclude_dropped"));
        assert!(FPS_ARGS.contains(&"--session_name"));
        assert!(FPS_ARGS.contains(&FPS_SESSION_NAME));
        assert!(FPS_ARGS.contains(&"--stop_existing_session"));
        // Nunca debe pedir UAC ni cerrarse por procesos ajenos.
        assert!(!FPS_ARGS.contains(&"--restart_as_admin"));
        assert!(!FPS_ARGS.contains(&"--terminate_on_proc_exit"));
        assert!(!FPS_ARGS.contains(&"--hotkey"));
    }

    #[test]
    fn error_de_arranque_conserva_el_mensaje() {
        let real =
            "warning: hace falta elevar\n\nerror: failed to start trace session: access denied.\n";
        let message = format_startup_error("PresentMon", real, Some(6));
        assert!(message.contains("failed to start trace session: access denied."));
        assert!(message.starts_with("PresentMon no pudo iniciar la captura:"));
        assert!(format_startup_error("PresentMon", "  \n", Some(6)).contains("6"));
        assert!(!format_startup_error("PresentMon", "", None).is_empty());
        let fv = format_startup_error("FrameView", "FvSDK_Initialize fallo (0x00000007)", Some(4));
        assert!(fv.starts_with("FrameView no pudo iniciar la captura:"));
        assert!(fv.contains("0x00000007"));
    }

    #[test]
    fn ruta_de_presentmon_en_vendor() {
        if let Some(path) = presentmon_path() {
            assert!(path.is_file());
            assert_eq!(
                path.file_name().and_then(|name| name.to_str()),
                Some(FPS_SIDECAR_EXE)
            );
            assert_eq!(
                path.parent()
                    .and_then(|parent| parent.file_name())
                    .and_then(|name| name.to_str()),
                Some(FPS_SIDECAR_DIR)
            );
        }
        assert!(!fps_capture_running());
    }

    #[test]
    fn ruta_del_sidecar_frameview_en_vendor() {
        if let Some(path) = frameview_path() {
            assert!(path.is_file());
            assert_eq!(
                path.file_name().and_then(|name| name.to_str()),
                Some(FPS_FRAMEVIEW_EXE)
            );
            assert_eq!(
                path.parent()
                    .and_then(|parent| parent.file_name())
                    .and_then(|name| name.to_str()),
                Some(FPS_FRAMEVIEW_DIR)
            );
        }
        assert!(!fps_capture_running());
    }

    #[test]
    fn parseo_de_lineas_de_frameview() {
        assert_eq!(parse_frameview_line("ready"), Some(FvLine::Ready));
        assert_eq!(parse_frameview_line("tick\r"), Some(FvLine::Tick));
        assert_eq!(parse_frameview_line(""), None);
        assert_eq!(parse_frameview_line("# comentario"), None);
        assert_eq!(parse_frameview_line("otra,casa"), None);
        assert_eq!(parse_frameview_line("tick,1"), None);

        let row = parse_frameview_line("fps,19088,opera.exe,144.010,48.000,47.990,0.580\r\n")
            .expect("fila válida");
        assert_eq!(
            row,
            FvLine::Row(FvSample {
                pid: 19088,
                name: "opera.exe".to_string(),
                fps: 144.010,
                low1_fps: 48.0,
                p99_fps: 47.99,
                latency_ms: 0.58,
            })
        );

        // Centinela 9999 del SDK, fps no positivos o no finitos y campos de más.
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,9999.000,0.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,0.000,0.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,-1.000,0.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,NaN,0.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,0,juego.exe,60.000,0.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,,60.000,0.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,60.000,0.000,0.000"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,60.000,0.000,0.000,0.000,extra"),
            None
        );
        assert_eq!(
            parse_frameview_line("fps,20560,juego.exe,60.000,abc,0.000,0.000"),
            None
        );
    }

    fn fv_sample(pid: u32, name: &str, fps: f64) -> FvSample {
        FvSample {
            pid,
            name: name.to_string(),
            fps,
            low1_fps: fps * 0.8,
            p99_fps: fps * 0.9,
            latency_ms: 0.5,
        }
    }

    #[test]
    fn frameview_prefiere_primer_plano_y_si_no_el_de_mas_fps() {
        let mut tracker = FvTracker::default();
        assert!(tracker.push(fv_sample(100, "opera.exe", 144.0), 1000, 999));
        assert!(tracker.push(fv_sample(200, "juego.exe", 60.0), 1000, 999));
        assert!(tracker.push(fv_sample(300, "fondo.exe", 30.0), 1000, 999));

        // Con primer plano con datos gana ese aunque no sea el de más FPS.
        let sel = tracker.select(1000, Some(200)).expect("selección");
        assert_eq!(sel.pid, 200);
        assert_eq!(sel.fps, 60.0);
        assert!((sel.low1_fps - 48.0).abs() < 1e-9);
        assert!((sel.p99_fps - 54.0).abs() < 1e-9);
        assert!((sel.latency_ms - 0.5).abs() < 1e-9);

        // Primer plano sin datos (p. ej. Bloc de notas): gana el de más FPS.
        let sel = tracker.select(1000, Some(404)).expect("selección");
        assert_eq!(sel.pid, 100);
        assert_eq!(sel.fps, 144.0);
        assert_eq!(tracker.select(1000, None).map(|s| s.pid), Some(100));
    }

    #[test]
    fn frameview_ignora_dwm_propio_dux_y_centinela() {
        let mut tracker = FvTracker::default();
        // Nombres excluidos y PID propio (DUX/sidecar): no entran.
        assert!(!tracker.push(fv_sample(10, "dwm.exe", 144.0), 1000, 999));
        assert!(!tracker.push(fv_sample(11, "DWM.EXE", 144.0), 1000, 999));
        assert!(!tracker.push(fv_sample(12, "DUX.exe", 60.0), 1000, 999));
        assert!(!tracker.push(fv_sample(13, "fv-fps.exe", 200.0), 1000, 999));
        assert!(!tracker.push(fv_sample(999, "dux.exe", 100.0), 1000, 999));
        // Valores fuera de rango: centinela 9999, cero, negativo, NaN/infinito.
        assert!(!tracker.push(fv_sample(20, "juego.exe", 9999.0), 1000, 999));
        assert!(!tracker.push(fv_sample(21, "juego.exe", 0.0), 1000, 999));
        assert!(!tracker.push(fv_sample(22, "juego.exe", -5.0), 1000, 999));
        assert!(!tracker.push(fv_sample(23, "juego.exe", f64::NAN), 1000, 999));
        assert!(!tracker.push(fv_sample(24, "juego.exe", f64::INFINITY), 1000, 999));
        assert!(tracker.select(1000, None).is_none());

        // Un candidato válido sí se elige.
        assert!(tracker.push(fv_sample(30, "juego.exe", 75.0), 1000, 999));
        let sel = tracker.select(1000, None).expect("selección");
        assert_eq!(sel.pid, 30);
        assert_eq!(sel.fps, 75.0);
    }

    #[test]
    fn frameview_caduca_candidatos_sin_filas_nuevas() {
        let mut tracker = FvTracker::default();
        assert!(tracker.push(fv_sample(100, "opera.exe", 144.0), 1000, 999));
        assert!(tracker.push(fv_sample(200, "juego.exe", 60.0), 1000, 999));
        // Dentro del TTL (1200 ms) siguen válidos: el primer plano con datos gana.
        assert_eq!(tracker.select(2100, Some(200)).map(|s| s.pid), Some(200));
        // Opera renueva su fila; el juego (primer plano) deja de emitir.
        assert!(tracker.push(fv_sample(100, "opera.exe", 144.0), 2100, 999));
        // Al pasar el TTL del juego, se cae y gana el de más FPS (Opera).
        assert_eq!(tracker.select(2201, Some(200)).map(|s| s.pid), Some(100));
        // El juego vuelve a emitir; Opera sigue fresca y con más FPS.
        assert!(tracker.push(fv_sample(200, "juego.exe", 61.0), 2300, 999));
        assert_eq!(tracker.select(2300, None).map(|s| s.pid), Some(100));
        // Opera caduca antes (3400 - 2100 = 1300 > 1200) y queda el juego, aún fresco (1100 ms).
        assert_eq!(tracker.select(3400, None).map(|s| s.pid), Some(200));
        // Sin nadie fresco (3501 - 2300 = 1201 > 1200), no hay selección.
        assert!(tracker.select(3501, None).is_none());
    }

    #[test]
    fn disponibilidad_frameview_y_seleccion_de_backend() {
        // Disponible: sidecar, servicio habilitado (auto=2, demand=3, etc.) y DLL.
        assert!(frameview_available_with(true, Some(3), true));
        assert!(frameview_available_with(true, Some(2), true));
        // Falta sidecar, DLL o servicio; o servicio deshabilitado (Start=4).
        assert!(!frameview_available_with(false, Some(3), true));
        assert!(!frameview_available_with(true, None, true));
        assert!(!frameview_available_with(true, Some(3), false));
        assert!(!frameview_available_with(true, Some(4), true));

        // FrameView es primario; PresentMon es respaldo; sin ninguno no hay backend.
        assert_eq!(select_backend(true, true), Some(FpsBackend::FrameView));
        assert_eq!(select_backend(false, true), Some(FpsBackend::PresentMon));
        assert_eq!(select_backend(true, false), Some(FpsBackend::FrameView));
        assert_eq!(select_backend(false, false), None);

        assert_eq!(FpsBackend::FrameView.as_str(), "frameview");
        assert_eq!(FpsBackend::PresentMon.as_str(), "presentmon");
        // Sin captura activa no hay backend.
        assert_eq!(fps_backend(), None);
    }

    #[test]
    #[ignore = "ejecuta el sidecar FrameView real y arranca FvSvc; sin NVIDIA App falla"]
    fn frameview_real_sin_elevar() {
        use dux_contracts::metrics::{MetricKind, MetricsProvider};

        match start_fps_capture() {
            Ok(()) => {
                let backend = fps_backend();
                println!("backend activo: {backend:?}");
                let deadline = Instant::now() + Duration::from_secs(12);
                while Instant::now() < deadline && cached_fps().is_none() {
                    thread::sleep(Duration::from_millis(100));
                }
                let observed = cached_fps();
                let sensors = crate::WindowsSensors::new().ok();
                let sampled_fps = sensors.as_ref().and_then(|sensors| {
                    sensors
                        .sample()
                        .into_iter()
                        .find(|sample| sample.kind == MetricKind::Fps)
                        .and_then(|sample| sample.value)
                });
                println!(
                    "captura activa={} fps={:?} sample(Fps)={:?} backend={:?}",
                    fps_capture_running(),
                    observed,
                    sampled_fps,
                    fps_backend()
                );
                stop_fps_capture();
                assert!(!fps_capture_running());
                assert_eq!(fps_backend(), None);
                assert_eq!(cached_fps(), None);
                if backend == Some(FpsBackend::FrameView) {
                    // Si había algún proceso presentando, el FPS debe estar en rango razonable.
                    if let Some(fps) = observed {
                        assert!(fps.is_finite() && fps > 0.0);
                        if let Some(sampled) = sampled_fps {
                            // El sidecar publica cada ~400 ms: entre ambas lecturas puede caer un tick.
                            assert!(sampled.is_finite() && sampled > 0.0);
                        }
                    }
                }
            }
            Err(error) => {
                println!("FrameView no disponible: {error}");
                assert!(!fps_capture_running());
                assert_eq!(fps_backend(), None);
            }
        }
    }

    #[test]
    #[ignore = "ejecuta PresentMon real; sin administrador se espera el error de acceso denegado"]
    fn presentmon_real_sin_elevar() {
        // Se prueba el arranque de PresentMon directamente, sin pasar por FrameView.
        match start_presentmon() {
            Ok(capture) => {
                RUNNING.store(true, Ordering::SeqCst);
                store_backend(Some(FpsBackend::PresentMon));
                println!("PresentMon arranco; esperando 2.5 s...");
                thread::sleep(Duration::from_millis(2500));
                println!(
                    "captura activa={} fps={:?} backend={:?}",
                    fps_capture_running(),
                    cached_fps(),
                    fps_backend()
                );
                finish_capture(capture);
                RUNNING.store(false, Ordering::SeqCst);
                store_backend(None);
                assert!(!fps_capture_running());
                assert_eq!(cached_fps(), None);
            }
            Err(error) => {
                println!("PresentMon sin elevar devolvio error: {error}");
                assert!(!fps_capture_running());
                assert_eq!(cached_fps(), None);
            }
        }
    }
}

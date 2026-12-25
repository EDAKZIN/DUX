//! Captura opcional de FPS mediante el sidecar portable PresentMon (`vendor/bin/presentmon`).
//!
//! PresentMon inicia una sesión ETW y escribe un CSV por stdout con una fila por fotograma
//! presentado; un hilo lector (`dux-fps`) calcula el FPS suavizado en una ventana de ~1 s del
//! proceso en primer plano (o del que más presenta) y lo guarda en una caché atómica.
//! `sample()` solo lee la caché: devuelve N/D si no hay captura o si no llegan datos frescos
//! en 3 s. La captura nunca se lanza sola: la app debe llamar a [`start_fps_capture`] tras
//! una acción explícita. Iniciar la sesión ETW suele requerir administrador o pertenecer al
//! grupo "Usuarios de registro de rendimiento"; si PresentMon falla por permisos, se
//! devuelve su mensaje de error.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dux_core::logging;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Subcarpeta de sidecars que contiene PresentMon.
pub const FPS_SIDECAR_DIR: &str = "presentmon";
/// Nombre del ejecutable portable de PresentMon.
pub const FPS_SIDECAR_EXE: &str = "PresentMon.exe";
/// Nombre de la sesión ETW propia para no chocar con una captura de PresentMon abierta.
pub const FPS_SESSION_NAME: &str = "DuxFpsCapture";
/// Ventana de suavizado del FPS en milisegundos.
const WINDOW_MS: u64 = 1000;
/// Antigüedad máxima de un dato para considerarlo fresco.
const STALE_MS: u64 = 3000;
/// Espera máxima para detectar que PresentMon murió al arrancar.
const STARTUP_PROBE_MS: u64 = 700;
/// No crea ventana de consola visible.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Cadencia de consulta del proceso en primer plano.
const FOREGROUND_POLL_MS: u64 = 100;
/// Argumentos con los que se lanza PresentMon: CSV por stdout, sin estadísticas de consola,
/// solo fotogramas mostrados y sesión ETW propia (sin pedir elevación).
const FPS_ARGS: [&str; 6] = [
    "--output_stdout",
    "--no_console_stats",
    "--exclude_dropped",
    "--session_name",
    FPS_SESSION_NAME,
    "--stop_existing_session",
];

static FPS_CENTI: AtomicI32 = AtomicI32::new(-1);
static FPS_STAMP_MS: AtomicU64 = AtomicU64::new(u64::MAX);
static RUNNING: AtomicBool = AtomicBool::new(false);
static CLOCK: OnceLock<Instant> = OnceLock::new();

struct Capture {
    child: Child,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<String>>,
}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

fn monotonic_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Ruta de `vendor/bin/presentmon/PresentMon.exe` (o `bin/presentmon` instalado), si existe.
pub fn presentmon_path() -> Option<PathBuf> {
    let dir = dux_core::sidecars::sidecar_dir()?;
    let path = dir.join(FPS_SIDECAR_DIR).join(FPS_SIDECAR_EXE);
    path.is_file().then_some(path)
}

/// `true` si la captura de FPS está activa.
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
    if !fps.is_finite() || fps < 0.0 {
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

/// FPS instantáneo de un intervalo entre presents; `None` si no es positivo.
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

fn foreground_pid() -> Option<u32> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// Mensaje de error cuando PresentMon termina nada más arrancar (permisos/ETW, etc.).
fn format_startup_error(stderr: &str, code: Option<i32>) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        match code {
            Some(code) => format!("PresentMon terminó al arrancar (código {code})"),
            None => "PresentMon terminó al arrancar".to_string(),
        }
    } else {
        format!("PresentMon no pudo iniciar la captura: {text}")
    }
}

fn reader_loop(stdout: std::process::ChildStdout) {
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
}

fn finish_capture(mut capture: Capture) {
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
    reset_cache();
    RUNNING.store(false, Ordering::SeqCst);
}

/// Arranca la captura de FPS con PresentMon. Devuelve `Ok(())` si ya estaba activa.
///
/// Errores: falta `vendor/bin/presentmon/PresentMon.exe` o PresentMon termina al arrancar
/// (por ejemplo, sin permisos para iniciar la sesión ETW); en ese caso se devuelve el
/// mensaje que escribió PresentMon. Nunca pide elevación UAC.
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
    let exe = presentmon_path().ok_or_else(|| {
        format!(
            "no se encontró PresentMon ({FPS_SIDECAR_DIR}/{FPS_SIDECAR_EXE}); ejecuta scripts/fetch-presentmon.ps1 o revisa la instalación"
        )
    })?;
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
    let stderr_thread = thread::Builder::new()
        .name("dux-fps-err".to_string())
        .spawn(move || {
            let mut text = String::new();
            let _ = BufReader::new(stderr).read_to_string(&mut text);
            text
        })
        .ok();
    let reader = match thread::Builder::new()
        .name("dux-fps".to_string())
        .spawn(move || reader_loop(stdout))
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
        let message = format_startup_error(&stderr_text, status.code());
        logging::warn(&format!("sensores: {message}"));
        reset_cache();
        return Err(message);
    }

    reset_cache();
    RUNNING.store(true, Ordering::SeqCst);
    *guard = Some(Capture {
        child,
        reader: Some(reader),
        stderr: stderr_thread,
    });
    Ok(())
}

/// Detiene la captura de FPS si está activa, espera al proceso y limpia la caché.
pub fn stop_fps_capture() {
    let capture = CAPTURE.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(capture) = capture {
        finish_capture(capture);
    }
    reset_cache();
    RUNNING.store(false, Ordering::SeqCst);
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
    fn error_de_arranque_conserva_el_mensaje_de_presentmon() {
        let real =
            "warning: hace falta elevar\n\nerror: failed to start trace session: access denied.\n";
        let message = format_startup_error(real, Some(6));
        assert!(message.contains("failed to start trace session: access denied."));
        assert!(message.starts_with("PresentMon no pudo iniciar la captura:"));
        assert!(format_startup_error("  \n", Some(6)).contains("6"));
        assert!(!format_startup_error("", None).is_empty());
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
    #[ignore = "ejecuta PresentMon real; sin administrador se espera el error de acceso denegado"]
    fn presentmon_real_sin_elevar() {
        match start_fps_capture() {
            Ok(()) => {
                println!("PresentMon arranco; esperando 2.5 s...");
                thread::sleep(Duration::from_millis(2500));
                println!(
                    "captura activa={} fps={:?}",
                    fps_capture_running(),
                    cached_fps()
                );
                stop_fps_capture();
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

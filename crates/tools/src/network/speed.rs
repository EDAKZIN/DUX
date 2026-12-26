//! Test de velocidad de Internet contra servidores públicos de speedtest.net (Ookla)
//! sin usar su aplicación:
//!
//! - Descubrimiento: `GET https://www.speedtest.net/api/js/servers?engine=js&limit=10&https_functional=true`
//!   devuelve una lista JSON de servidores cercanos con `url` (`.../speedtest/upload.php`),
//!   `host`, `name`, `country` y `sponsor`. Se sondean los primeros candidatos válidos con
//!   `latency.txt` y se elige el de menor latencia media.
//! - Latencia: `GET <base>/speedtest/latency.txt` (varias muestras; se informa la media).
//! - Descarga: `GET <base>/speedtest/random{SIZE}x{SIZE}.jpg` en bucle desde varios flujos
//!   en paralelo. Cada flujo usa su propia conexión; tras un calentamiento que no se cuenta,
//!   se suman los bytes recibidos durante una ventana fija y se dividen entre el tiempo real.
//! - Subida: `POST <base>/speedtest/upload.php` (`application/octet-stream`) en paralelo,
//!   enviando bloques de 256 KiB con un patrón pseudoaleatorio determinista (poco comprimible)
//!   durante una ventana fija; solo cuentan los bloques confirmados dentro de la ventana.
//!
//! La configuración de producción (`SpeedConfig::default`) usa 6 flujos, 1,5 s de
//! calentamiento y 10 s de bajada y 10 s de subida: la prueba completa tarda unos 22-25 s
//! más la latencia inicial. El cálculo es `bytes * 8 / 1_000_000 / segundos` (Mbps).
//!
//! Cabeceras necesarias para que speedtest.net no rechace las peticiones (403/406):
//! `User-Agent` de navegador (Chrome de escritorio), `Referer: https://www.speedtest.net/`
//! y `Accept: application/json, text/plain, */*` en el descubrimiento (`*/*` en el resto).
//! El cliente es bloqueante (`ureq` con rustls), informa del progreso por fases con la
//! velocidad en vivo y cancela cooperativamente; en la subida el corte es entre bloques.

use std::io::{ErrorKind, Read};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use dux_contracts::result::{ResultView, SpeedTestView};
use dux_contracts::tool::{
    Category, RunMode, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;

/// Lista pública de servidores de speedtest.net (el cliente web usa esta API).
const DISCOVERY_URL: &str =
    "https://www.speedtest.net/api/js/servers?engine=js&limit=10&https_functional=true";

/// Cabeceras que imitan al cliente web de speedtest.net.
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SPEEDTEST_REFERER: &str = "https://www.speedtest.net/";
const DISCOVERY_ACCEPT: &str = "application/json, text/plain, */*";

const UPLOAD_SUFFIX: &str = "/speedtest/upload.php";
const READ_CHUNK: usize = 32 * 1024;
const UPLOAD_CHUNK: usize = 256 * 1024;
const UPLOAD_SEED: u32 = 0x9E37_79B9;
const REPORT_EVERY: Duration = Duration::from_millis(100);
const POLL_EVERY: Duration = Duration::from_millis(20);

/// Tamaños de imagen disponibles en los servidores de speedtest.net (8000 y 16000 dan 404).
const DOWNLOAD_SIZES: &[&str] = &["1000x1000", "2000x2000", "3000x3000", "4000x4000"];

const CATEGORIES: &[Category] = &[Category::Network];

/// Tramo del progreso ocupado por cada fase.
const PHASE_LATENCY_START: f32 = 0.05;
const PHASE_LATENCY_END: f32 = 0.15;
const PHASE_DOWNLOAD_START: f32 = 0.15;
const PHASE_DOWNLOAD_END: f32 = 0.60;
const PHASE_UPLOAD_START: f32 = 0.60;
const PHASE_UPLOAD_END: f32 = 1.0;

const KEY_SERVER: &str = "tools.network.speed_test.progress.server";
const KEY_LATENCY: &str = "tools.network.speed_test.progress.latency";
const KEY_DOWNLOAD: &str = "tools.network.speed_test.progress.download";
const KEY_UPLOAD: &str = "tools.network.speed_test.progress.upload";
const KEY_DONE: &str = "tools.network.speed_test.progress.done";

/// Parámetros de la medición: muestras, calentamiento, duraciones y flujos paralelos.
/// Los tests inyectan una variante reducida contra un servidor local.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SpeedConfig {
    /// Muestras a `latency.txt` para la latencia final.
    latency_samples: usize,
    /// Descarga previa en paralelo que no se cuenta (calienta conexiones y búferes).
    warmup: Duration,
    /// Ventana medida de descarga.
    download_duration: Duration,
    /// Ventana medida de subida.
    upload_duration: Duration,
    /// Conexiones simultáneas en bajada y en subida (cada hilo con su propio agente).
    streams: usize,
    /// Servidores candidatos que se sondean al elegir.
    candidate_servers: usize,
    /// Muestras de latencia por candidato; se compara la media.
    candidate_samples: usize,
}

impl Default for SpeedConfig {
    /// Producción: ~10 s de bajada + ~10 s de subida + 1,5 s de calentamiento + latencia
    /// y elección de servidor ≈ 22-25 s en total.
    fn default() -> Self {
        Self {
            latency_samples: 6,
            warmup: Duration::from_millis(1500),
            download_duration: Duration::from_secs(10),
            upload_duration: Duration::from_secs(10),
            streams: 6,
            candidate_servers: 3,
            candidate_samples: 2,
        }
    }
}

/// Servidor de speedtest.net tal como lo devuelve la API de descubrimiento.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub url: String,
    pub host: String,
    pub name: String,
    pub country: String,
    pub sponsor: String,
}

impl Server {
    /// URL base sin `/speedtest/upload.php`; si `url` no sirve, se usa `host`.
    pub fn base_url(&self) -> Option<String> {
        let url = self.url.trim().trim_end_matches('/');
        let stripped = url.strip_suffix(UPLOAD_SUFFIX).unwrap_or(url);
        if let Some(base) = valid_base(stripped) {
            return Some(base);
        }
        let host = self.host.trim();
        if host.is_empty() {
            return None;
        }
        let lower = host.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            valid_base(host)
        } else {
            valid_base(&format!("http://{host}"))
        }
    }
}

/// Etiquetas traducidas del resumen final.
pub struct SummaryLabels<'a> {
    pub download: &'a str,
    pub upload: &'a str,
    pub latency: &'a str,
}

/// Resultado numérico y servidor usado en una prueba.
#[derive(Debug)]
struct SpeedResult {
    download_mbps: f64,
    upload_mbps: f64,
    latency_ms: f64,
    server: Server,
}

/// Velocidad en megabits por segundo a partir de bytes y segundos.
pub fn mbps(bytes: u64, seconds: f64) -> f64 {
    if bytes == 0 || !seconds.is_finite() || seconds <= 0.0 {
        return 0.0;
    }
    (bytes as f64 * 8.0) / seconds / 1_000_000.0
}

/// Media aritmética; una lista vacía da 0.
pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

/// URL base `http(s)://host[:puerto][/ruta]` sin espacios ni host vacío.
fn valid_base(candidate: &str) -> Option<String> {
    let trimmed = candidate.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || trimmed.chars().any(char::is_whitespace) || trimmed.contains(":// ") {
        return None;
    }
    Some(trimmed.to_string())
}

/// Convierte el JSON de descubrimiento en servidores; ignora entradas inválidas o sin URL/host.
pub fn parse_servers(json: &str) -> Vec<Server> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let object = item.as_object()?;
            let text = |key: &str| {
                object
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            let server = Server {
                url: text("url"),
                host: text("host"),
                name: text("name"),
                country: text("country"),
                sponsor: text("sponsor"),
            };
            (!server.url.is_empty() || !server.host.is_empty()).then_some(server)
        })
        .collect()
}

/// Primer servidor con una URL base http(s) válida.
pub fn pick_server(servers: &[Server]) -> Option<&Server> {
    servers.iter().find(|server| server.base_url().is_some())
}

fn sanitize(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Resumen legible: `Bajada: X Mbps · Subida: Y Mbps · Latencia: Z ms` (con las etiquetas dadas).
pub fn format_summary(
    download_mbps: f64,
    upload_mbps: f64,
    latency_ms: f64,
    labels: &SummaryLabels<'_>,
) -> String {
    format!(
        "{}: {:.1} Mbps · {}: {:.1} Mbps · {}: {:.1} ms",
        labels.download,
        sanitize(download_mbps),
        labels.upload,
        sanitize(upload_mbps),
        labels.latency,
        sanitize(latency_ms)
    )
}

/// Texto del servidor: `Patrocinador (Nombre, País)` con las partes disponibles.
pub fn format_server(server: &Server) -> String {
    let mut place = Vec::new();
    if !server.name.is_empty() {
        place.push(server.name.trim());
    }
    if !server.country.is_empty() {
        place.push(server.country.trim());
    }
    let place = place.join(", ");
    let sponsor = server.sponsor.trim();
    match (sponsor.is_empty(), place.is_empty()) {
        (false, false) => format!("{sponsor} ({place})"),
        (false, true) => sponsor.to_string(),
        (true, false) => place,
        (true, true) => server.host.trim().to_string(),
    }
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .user_agent(BROWSER_USER_AGENT)
        .build()
        .into()
}

/// Tiempo transcurrido desde `origin` sin pánico si el reloj aún no lo alcanzó.
fn elapsed_since(origin: Instant) -> Duration {
    Instant::now().saturating_duration_since(origin)
}

/// Fracción lineal dentro del tramo `[start, end]` según el avance de `elapsed/total`.
fn phase_fraction(start: f32, end: f32, elapsed: Duration, total: Duration) -> f32 {
    let ratio = (elapsed.as_secs_f64() / total.as_secs_f64().max(1e-9)).clamp(0.0, 1.0);
    start + (end - start) * ratio as f32
}

/// Mensaje de progreso con la velocidad en vivo: `<fase> · <X.X> Mbps`.
fn live_message(key: &str, speed_mbps: f64) -> String {
    format!("{} · {:.1} Mbps", t(key), sanitize(speed_mbps))
}

/// Marca el fin de un hilo de medición aunque salga por error.
struct FinishedGuard<'a>(&'a AtomicUsize);

impl Drop for FinishedGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

/// Registra un error de flujo salvo si la parada vino de una cancelación.
fn push_error(
    errors: &Mutex<Vec<String>>,
    ctx: &dyn ToolRunContext,
    stop: &AtomicBool,
    message: String,
) {
    if !ctx.is_cancelled() && !stop.load(Ordering::Relaxed) {
        errors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(message);
    }
}

/// Error claro cuando ningún flujo completó datos; incluye el último fallo si lo hubo.
fn no_stream_error(errors: &Mutex<Vec<String>>, empty_message: &str, prefix: &str) -> ToolError {
    let detail = errors
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .last()
        .cloned();
    ToolError::failed(match detail {
        Some(message) => format!("{prefix}: {message}"),
        None => empty_message.to_string(),
    })
}

/// Pide la lista de servidores a `discovery_url` y la parsea.
fn fetch_servers(
    agent: &ureq::Agent,
    discovery_url: &str,
    ctx: &dyn ToolRunContext,
) -> Result<Vec<Server>, ToolError> {
    let mut response = agent
        .get(discovery_url)
        .header("Accept", DISCOVERY_ACCEPT)
        .header("Referer", SPEEDTEST_REFERER)
        .call()
        .map_err(|error| {
            if ctx.is_cancelled() {
                ToolError::Cancelled
            } else {
                ToolError::failed(format!(
                    "no se pudo consultar la lista de servidores de speedtest.net: {error}"
                ))
            }
        })?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(ToolError::failed(format!(
            "speedtest.net respondió {status} al pedir la lista de servidores"
        )));
    }
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .read_to_string(&mut body)
        .map_err(|error| {
            ToolError::failed(format!("se cortó la respuesta de speedtest.net: {error}"))
        })?;
    let servers = parse_servers(&body);
    if servers.is_empty() {
        return Err(ToolError::failed(
            "speedtest.net no devolvió servidores utilizables",
        ));
    }
    Ok(servers)
}

/// Una petición a `latency.txt`; devuelve la latencia en milisegundos.
fn probe_latency(agent: &ureq::Agent, base: &str) -> Result<f64, ToolError> {
    let url = format!("{base}/speedtest/latency.txt");
    let started = Instant::now();
    let mut response = agent
        .get(&url)
        .header("Referer", SPEEDTEST_REFERER)
        .header("Accept", "*/*")
        .call()
        .map_err(|error| {
            ToolError::failed(format!(
                "no se pudo conectar con el servidor de speedtest.net: {error}"
            ))
        })?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(ToolError::failed(format!(
            "el servidor de speedtest.net respondió {status} en {url}"
        )));
    }
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .read_to_string(&mut body)
        .map_err(|error| {
            ToolError::failed(format!(
                "se cortó la respuesta del servidor de speedtest.net: {error}"
            ))
        })?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

/// Elige el servidor de menor latencia media entre los primeros candidatos válidos.
fn pick_fastest_server(
    agent: &ureq::Agent,
    servers: &[Server],
    config: &SpeedConfig,
    ctx: &dyn ToolRunContext,
) -> Result<Server, ToolError> {
    let candidates: Vec<&Server> = servers
        .iter()
        .filter(|server| server.base_url().is_some())
        .take(config.candidate_servers.max(1))
        .collect();
    if candidates.is_empty() {
        return Err(ToolError::failed(
            "speedtest.net no devolvió servidores utilizables",
        ));
    }
    let samples = config.candidate_samples.max(1);
    let mut best: Option<(Server, f64)> = None;
    let mut last_error: Option<String> = None;
    for server in candidates {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let Some(base) = server.base_url() else {
            continue;
        };
        let mut times = Vec::with_capacity(samples);
        for _ in 0..samples {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            match probe_latency(agent, &base) {
                Ok(latency) => times.push(latency),
                Err(ToolError::Failed(message)) => {
                    last_error = Some(message);
                    break;
                }
                Err(other) => return Err(other),
            }
        }
        if times.is_empty() {
            continue;
        }
        let latency = mean(&times);
        if best.as_ref().is_none_or(|(_, best_ms)| latency < *best_ms) {
            best = Some((server.clone(), latency));
        }
    }
    match best {
        Some((server, _)) => Ok(server),
        None => Err(ToolError::failed(format!(
            "ningún servidor de speedtest.net respondió: {}",
            last_error.unwrap_or_default()
        ))),
    }
}

/// Latencia media (ms) de `samples` peticiones a `/speedtest/latency.txt`.
fn measure_latency(
    agent: &ureq::Agent,
    base: &str,
    samples: usize,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    let samples = samples.max(1);
    let mut times = Vec::with_capacity(samples);
    for index in 0..samples {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let latency = probe_latency(agent, base).map_err(|error| {
            if ctx.is_cancelled() {
                ToolError::Cancelled
            } else {
                error
            }
        })?;
        times.push(latency);
        let fraction = PHASE_LATENCY_START
            + (PHASE_LATENCY_END - PHASE_LATENCY_START) * (index + 1) as f32 / samples as f32;
        ctx.progress(fraction, &t(KEY_LATENCY));
    }
    Ok(mean(&times))
}

/// Progreso de la fase de bajada: calentamiento sin cifra y luego velocidad en vivo.
fn report_download_phase(
    ctx: &dyn ToolRunContext,
    config: &SpeedConfig,
    origin: Instant,
    measure_start: Instant,
    bytes: u64,
) {
    let total = config.warmup + config.download_duration;
    let fraction = phase_fraction(
        PHASE_DOWNLOAD_START,
        PHASE_DOWNLOAD_END,
        elapsed_since(origin),
        total,
    );
    let now = Instant::now();
    if now >= measure_start {
        let speed = mbps(
            bytes,
            now.saturating_duration_since(measure_start).as_secs_f64(),
        );
        ctx.progress(fraction, &live_message(KEY_DOWNLOAD, speed));
    } else {
        ctx.progress(fraction, &t(KEY_DOWNLOAD));
    }
}

/// Descarga en paralelo durante una ventana fija; devuelve Mbps.
fn measure_download(
    base: &str,
    config: &SpeedConfig,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let streams = config.streams.max(1);
    let origin = Instant::now();
    let measure_start = origin + config.warmup;
    let measure_end = measure_start + config.download_duration;
    let total_bytes = AtomicU64::new(0);
    let finished = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());

    ctx.progress(PHASE_DOWNLOAD_START, &t(KEY_DOWNLOAD));

    thread::scope(|scope| {
        for index in 0..streams {
            let total_bytes = &total_bytes;
            let finished = &finished;
            let stop = &stop;
            let errors = &errors;
            scope.spawn(move || {
                let _done = FinishedGuard(finished);
                let agent = http_agent();
                let mut buffer = [0u8; READ_CHUNK];
                let mut image_index = index;
                'stream: while !stop.load(Ordering::Relaxed) && !ctx.is_cancelled() {
                    if Instant::now() >= measure_end {
                        break;
                    }
                    let size = DOWNLOAD_SIZES[image_index % DOWNLOAD_SIZES.len()];
                    image_index += 1;
                    let url = format!("{base}/speedtest/random{size}.jpg");
                    let mut response = match agent
                        .get(&url)
                        .header("Referer", SPEEDTEST_REFERER)
                        .header("Accept", "*/*")
                        .call()
                    {
                        Ok(response) => response,
                        Err(error) => {
                            push_error(
                                errors,
                                ctx,
                                stop,
                                format!("no se pudo iniciar la descarga de prueba: {error}"),
                            );
                            break;
                        }
                    };
                    let status = response.status().as_u16();
                    if status != 200 {
                        push_error(
                            errors,
                            ctx,
                            stop,
                            format!("el servidor de speedtest.net respondió {status} en {url}"),
                        );
                        break;
                    }
                    let mut reader = response.body_mut().as_reader();
                    loop {
                        if stop.load(Ordering::Relaxed)
                            || ctx.is_cancelled()
                            || Instant::now() >= measure_end
                        {
                            break 'stream;
                        }
                        match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(read) => {
                                // Lo recibido durante el calentamiento no se cuenta.
                                if Instant::now() >= measure_start {
                                    total_bytes.fetch_add(read as u64, Ordering::Relaxed);
                                }
                            }
                            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                            Err(error) => {
                                push_error(
                                    errors,
                                    ctx,
                                    stop,
                                    format!("se cortó la descarga de prueba: {error}"),
                                );
                                break 'stream;
                            }
                        }
                    }
                }
            });
        }

        // Hilo principal: velocidad en vivo y parada cooperativa de los flujos.
        let mut last_report = Instant::now();
        while finished.load(Ordering::Acquire) < streams {
            if ctx.is_cancelled() {
                stop.store(true, Ordering::Relaxed);
            }
            if last_report.elapsed() >= REPORT_EVERY {
                last_report = Instant::now();
                report_download_phase(
                    ctx,
                    config,
                    origin,
                    measure_start,
                    total_bytes.load(Ordering::Relaxed),
                );
            }
            thread::sleep(POLL_EVERY);
        }
    });

    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let bytes = total_bytes.load(Ordering::Relaxed);
    if bytes == 0 {
        return Err(no_stream_error(
            &errors,
            "el servidor de speedtest.net no devolvió datos en la descarga",
            "ningún flujo de descarga funcionó",
        ));
    }
    let elapsed = elapsed_since(measure_start).as_secs_f64();
    let speed = mbps(bytes, elapsed);
    ctx.progress(PHASE_DOWNLOAD_END, &live_message(KEY_DOWNLOAD, speed));
    Ok(speed)
}

/// Rellena un bloque con xorshift32 determinista para que ningún intermediario lo comprima.
fn upload_payload(len: usize, seed: u32) -> Vec<u8> {
    let mut state = if seed == 0 { UPLOAD_SEED } else { seed };
    let mut payload = Vec::with_capacity(len);
    for _ in 0..len {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        payload.push((state >> 24) as u8);
    }
    payload
}

/// Sube bloques en paralelo durante una ventana fija; devuelve Mbps confirmados.
fn measure_upload(
    base: &str,
    config: &SpeedConfig,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let streams = config.streams.max(1);
    let duration = config.upload_duration;
    let url = format!("{base}{UPLOAD_SUFFIX}");
    let payload = upload_payload(UPLOAD_CHUNK, UPLOAD_SEED);
    let origin = Instant::now();
    let deadline = origin + duration;
    let total_bytes = AtomicU64::new(0);
    let finished = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());

    ctx.progress(PHASE_UPLOAD_START, &t(KEY_UPLOAD));

    thread::scope(|scope| {
        for _ in 0..streams {
            let payload = &payload;
            let url = &url;
            let total_bytes = &total_bytes;
            let finished = &finished;
            let stop = &stop;
            let errors = &errors;
            scope.spawn(move || {
                let _done = FinishedGuard(finished);
                let agent = http_agent();
                while !stop.load(Ordering::Relaxed) && !ctx.is_cancelled() {
                    if Instant::now() >= deadline {
                        break;
                    }
                    let mut response = match agent
                        .post(url)
                        .header("Content-Type", "application/octet-stream")
                        .header("Referer", SPEEDTEST_REFERER)
                        .header("Accept", "*/*")
                        .send(&payload[..])
                    {
                        Ok(response) => response,
                        Err(error) => {
                            push_error(
                                errors,
                                ctx,
                                stop,
                                format!("no se pudo completar la subida de prueba: {error}"),
                            );
                            break;
                        }
                    };
                    let status = response.status().as_u16();
                    if status != 200 {
                        push_error(
                            errors,
                            ctx,
                            stop,
                            format!("el servidor de speedtest.net respondió {status} en {url}"),
                        );
                        break;
                    }
                    // Drenar la respuesta confirma que el servidor recibió el bloque.
                    let mut sink = Vec::new();
                    if let Err(error) = response.body_mut().as_reader().read_to_end(&mut sink) {
                        push_error(
                            errors,
                            ctx,
                            stop,
                            format!("se cortó la respuesta de la subida: {error}"),
                        );
                        break;
                    }
                    // Solo cuentan los bloques terminados dentro de la ventana medida; el
                    // último en curso puede acabar después y su tiempo extra no se computa.
                    if Instant::now() <= deadline {
                        total_bytes.fetch_add(payload.len() as u64, Ordering::Relaxed);
                    } else {
                        break;
                    }
                }
            });
        }

        let mut last_report = Instant::now();
        while finished.load(Ordering::Acquire) < streams {
            if ctx.is_cancelled() {
                stop.store(true, Ordering::Relaxed);
            }
            if last_report.elapsed() >= REPORT_EVERY {
                last_report = Instant::now();
                let elapsed = elapsed_since(origin);
                let fraction =
                    phase_fraction(PHASE_UPLOAD_START, PHASE_UPLOAD_END, elapsed, duration);
                let measured = elapsed.min(duration).as_secs_f64();
                let speed = mbps(total_bytes.load(Ordering::Relaxed), measured);
                ctx.progress(fraction, &live_message(KEY_UPLOAD, speed));
            }
            thread::sleep(POLL_EVERY);
        }
    });

    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let bytes = total_bytes.load(Ordering::Relaxed);
    if bytes == 0 {
        return Err(no_stream_error(
            &errors,
            "no se pudo completar ningún bloque de subida de prueba",
            "ningún flujo de subida funcionó",
        ));
    }
    let elapsed = elapsed_since(origin).min(duration).as_secs_f64();
    let speed = mbps(bytes, elapsed);
    ctx.progress(PHASE_UPLOAD_END, &live_message(KEY_UPLOAD, speed));
    Ok(speed)
}

/// Flujo completo contra la URL de descubrimiento indicada (la tool usa `DISCOVERY_URL`).
fn run_with_discovery(
    discovery_url: &str,
    config: &SpeedConfig,
    ctx: &dyn ToolRunContext,
) -> Result<SpeedResult, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let agent = http_agent();
    ctx.progress(0.0, &t(KEY_SERVER));
    let servers = fetch_servers(&agent, discovery_url, ctx)?;
    let server = pick_fastest_server(&agent, &servers, config, ctx)?;
    let Some(base) = server.base_url() else {
        return Err(ToolError::failed(
            "el servidor elegido no tiene una URL válida",
        ));
    };
    ctx.progress(PHASE_LATENCY_START, &t(KEY_LATENCY));
    let latency_ms = measure_latency(&agent, &base, config.latency_samples, ctx)?;
    let download_mbps = measure_download(&base, config, ctx)?;
    let upload_mbps = measure_upload(&base, config, ctx)?;
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    ctx.progress(1.0, &t(KEY_DONE));
    Ok(SpeedResult {
        download_mbps,
        upload_mbps,
        latency_ms,
        server,
    })
}

/// Salida de una prueba: resumen de texto (idéntico al de siempre) y vista tipada con
/// las cifras medidas y el servidor formateado (`None` si no hay datos de servidor).
fn speed_output(result: &SpeedResult) -> ToolOutput {
    let download_label = t("tools.network.speed_test.out.download");
    let upload_label = t("tools.network.speed_test.out.upload");
    let latency_label = t("tools.network.speed_test.out.latency");
    let summary = format_summary(
        result.download_mbps,
        result.upload_mbps,
        result.latency_ms,
        &SummaryLabels {
            download: &download_label,
            upload: &upload_label,
            latency: &latency_label,
        },
    );
    let server_text = format_server(&result.server);
    let text = if server_text.is_empty() {
        summary
    } else {
        format!(
            "{summary}\n{}: {server_text}",
            t("tools.network.speed_test.out.server")
        )
    };
    let view = SpeedTestView {
        download_mbps: sanitize(result.download_mbps) as f32,
        upload_mbps: sanitize(result.upload_mbps) as f32,
        latency_ms: sanitize(result.latency_ms) as f32,
        server: (!server_text.is_empty()).then_some(server_text),
    };
    ToolOutput::text(&text).with_view(ResultView::SpeedTest(view))
}

struct SpeedTest;

impl Tool for SpeedTest {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "network.speed_test",
            name_key: "tools.network.speed_test.title",
            description_key: "tools.network.speed_test.description",
            categories: CATEGORIES,
            fields: &[],
            custom_view: false,
            run_mode: RunMode::Manual,
        }
    }

    fn run(&self, _input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let config = SpeedConfig::default();
        let result = run_with_discovery(DISCOVERY_URL, &config, ctx)?;
        Ok(speed_output(&result))
    }
}

/// Herramienta `network.speed_test`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(SpeedTest)]
}

#[cfg(test)]
#[path = "../../tests/unit/network_speed_tests.rs"]
mod tests;

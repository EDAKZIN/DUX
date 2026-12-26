//! Test de velocidad de Internet contra servidores públicos de speedtest.net (Ookla)
//! sin usar su aplicación:
//!
//! - Descubrimiento: `GET https://www.speedtest.net/api/js/servers?engine=js&limit=10&https_functional=true`
//!   devuelve una lista JSON de servidores cercanos con `url` (`.../speedtest/upload.php`),
//!   `host`, `name`, `country` y `sponsor`. Se prueban los 3 primeros servidores válidos
//!   con `latency.txt` y se elige el de menor latencia.
//! - Latencia: `GET <base>/speedtest/latency.txt` (3 o 5 muestras).
//! - Descarga: `GET <base>/speedtest/random{SIZE}x{SIZE}.jpg` con tamaños de 1000 a 4000
//!   en bucle hasta alcanzar el tiempo o el tope de bytes del modo.
//! - Subida: `POST <base>/speedtest/upload.php` con `Content-Type: application/octet-stream`
//!   en bloques hasta el tiempo o el tope del modo.
//!
//! Cabeceras necesarias para que speedtest.net no rechace las peticiones (403/406):
//! `User-Agent` de navegador (Chrome de escritorio), `Referer: https://www.speedtest.net/`
//! y `Accept: application/json, text/plain, */*` en el descubrimiento (`*/*` en el resto).
//! El cliente es bloqueante (`ureq` con rustls), informa del progreso por fases y respeta
//! la cancelación entre fases y durante la descarga; en la subida solo puede cortar entre
//! bloques porque `ureq` no permite interrumpir un envío en curso sin soltar el hilo.

use std::io::Read;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use dux_contracts::result::{ResultView, SpeedTestView};
use dux_contracts::tool::{
    Category, Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::format::human_bytes;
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
const CANDIDATE_SERVERS: usize = 3;
const READ_CHUNK: usize = 64 * 1024;
const UPLOAD_CHUNK: usize = 256 * 1024;
const REPORT_EVERY: Duration = Duration::from_millis(100);

/// Tamaños de imagen disponibles en los servidores de speedtest.net (8000 y 16000 dan 404).
const DOWNLOAD_SIZES: &[&str] = &["1000x1000", "2000x2000", "3000x3000", "4000x4000"];

const CATEGORIES: &[Category] = &[Category::Network];

const MODE_CHOICES: &[Choice] = &[
    Choice {
        value: "fast",
        label_key: "tools.network.speed_test.opt.fast",
    },
    Choice {
        value: "normal",
        label_key: "tools.network.speed_test.opt.normal",
    },
];

/// Plan de medición de un modo: muestras de latencia, topes y tiempos de descarga/subida.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModePlan {
    pub latency_samples: usize,
    pub download_bytes: u64,
    pub download_secs: f64,
    pub upload_bytes: usize,
    pub upload_secs: f64,
}

/// Modo rápido (~8 s): pocos datos y tres muestras de latencia.
pub const FAST: ModePlan = ModePlan {
    latency_samples: 3,
    download_bytes: 25 * 1024 * 1024,
    download_secs: 3.0,
    upload_bytes: 8 * 1024 * 1024,
    upload_secs: 3.0,
};

/// Modo normal (~16 s): más datos y cinco muestras de latencia.
pub const NORMAL: ModePlan = ModePlan {
    latency_samples: 5,
    download_bytes: 100 * 1024 * 1024,
    download_secs: 7.0,
    upload_bytes: 24 * 1024 * 1024,
    upload_secs: 6.0,
};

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

fn mode_for(input: &ToolInput) -> Result<ModePlan, ToolError> {
    match input
        .choice("mode")
        .unwrap_or("fast")
        .to_ascii_lowercase()
        .as_str()
    {
        "fast" => Ok(FAST),
        "normal" => Ok(NORMAL),
        other => Err(ToolError::invalid(format!(
            "modo de prueba no válido: {other}"
        ))),
    }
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

/// Elige el servidor de menor latencia entre los primeros candidatos válidos.
fn pick_fastest_server(
    agent: &ureq::Agent,
    servers: &[Server],
    ctx: &dyn ToolRunContext,
) -> Result<Server, ToolError> {
    let candidates: Vec<&Server> = servers
        .iter()
        .filter(|server| server.base_url().is_some())
        .take(CANDIDATE_SERVERS)
        .collect();
    if candidates.is_empty() {
        return Err(ToolError::failed(
            "speedtest.net no devolvió servidores utilizables",
        ));
    }
    let mut best: Option<(Server, f64)> = None;
    let mut last_error: Option<String> = None;
    for server in candidates {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let Some(base) = server.base_url() else {
            continue;
        };
        match probe_latency(agent, &base) {
            Ok(latency) => {
                if best.as_ref().is_none_or(|(_, best_ms)| latency < *best_ms) {
                    best = Some((server.clone(), latency));
                }
            }
            Err(ToolError::Failed(message)) => last_error = Some(message),
            Err(other) => return Err(other),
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
        let fraction = 0.05 + 0.10 * (index + 1) as f32 / samples as f32;
        ctx.progress(fraction, &t("tools.network.speed_test.progress.latency"));
    }
    Ok(mean(&times))
}

fn report_download(ctx: &dyn ToolRunContext, read: u64, total: u64) {
    let done = read.min(total);
    let fraction = 0.15 + 0.50 * (done as f32 / total.max(1) as f32);
    let message = format!(
        "{} {} / {}",
        t("tools.network.speed_test.progress.download"),
        human_bytes(done),
        human_bytes(total)
    );
    ctx.progress(fraction, &message);
}

fn report_upload(ctx: &dyn ToolRunContext, sent: u64, total: u64) {
    let done = sent.min(total);
    let fraction = 0.65 + 0.35 * (done as f32 / total.max(1) as f32);
    let message = format!(
        "{} {} / {}",
        t("tools.network.speed_test.progress.upload"),
        human_bytes(done),
        human_bytes(total)
    );
    ctx.progress(fraction, &message);
}

/// Descarga imágenes `randomNxN.jpg` hasta agotar el tiempo o el tope de bytes; devuelve Mbps.
fn measure_download(
    agent: &ureq::Agent,
    base: &str,
    mode: ModePlan,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let max_bytes = mode.download_bytes;
    report_download(ctx, 0, max_bytes);
    let started = Instant::now();
    let mut total = 0u64;
    let mut index = 0usize;
    let mut last_report = Instant::now();
    while total < max_bytes && started.elapsed().as_secs_f64() < mode.download_secs {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let size = DOWNLOAD_SIZES[index % DOWNLOAD_SIZES.len()];
        index += 1;
        let url = format!("{base}/speedtest/random{size}.jpg");
        let mut response = agent
            .get(&url)
            .header("Referer", SPEEDTEST_REFERER)
            .header("Accept", "*/*")
            .call()
            .map_err(|error| {
                if ctx.is_cancelled() {
                    ToolError::Cancelled
                } else {
                    ToolError::failed(format!("no se pudo iniciar la descarga de prueba: {error}"))
                }
            })?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(ToolError::failed(format!(
                "el servidor de speedtest.net respondió {status} en {url}"
            )));
        }
        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0u8; READ_CHUNK];
        loop {
            if ctx.is_cancelled() {
                // Al salir se suelta el lector y se cierra la conexión.
                return Err(ToolError::Cancelled);
            }
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    total += read as u64;
                    if last_report.elapsed() >= REPORT_EVERY {
                        last_report = Instant::now();
                        report_download(ctx, total, max_bytes);
                    }
                    if total >= max_bytes || started.elapsed().as_secs_f64() >= mode.download_secs {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return Err(ToolError::failed(format!(
                        "se cortó la descarga de prueba: {error}"
                    )));
                }
            }
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    if total == 0 {
        return Err(ToolError::failed(
            "el servidor de speedtest.net no devolvió datos en la descarga",
        ));
    }
    report_download(ctx, total, max_bytes);
    Ok(mbps(total, elapsed))
}

/// Sube bloques a `/speedtest/upload.php` hasta agotar el tiempo o el tope; devuelve Mbps.
fn measure_upload(
    agent: &ureq::Agent,
    base: &str,
    mode: ModePlan,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let url = format!("{base}/speedtest/upload.php");
    let max_bytes = mode.upload_bytes as u64;
    // Patrón determinista para que el cuerpo no sea compresible por intermediarios.
    let payload: Vec<u8> = (0..UPLOAD_CHUNK).map(|i| (i % 251) as u8).collect();
    let started = Instant::now();
    let mut sent = 0u64;
    let mut last_report = Instant::now();
    report_upload(ctx, 0, max_bytes);
    while sent < max_bytes && started.elapsed().as_secs_f64() < mode.upload_secs {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let chunk = (max_bytes - sent).min(UPLOAD_CHUNK as u64) as usize;
        let mut response = agent
            .post(&url)
            .header("Content-Type", "application/octet-stream")
            .header("Referer", SPEEDTEST_REFERER)
            .header("Accept", "*/*")
            .send(&payload[..chunk])
            .map_err(|error| {
                if ctx.is_cancelled() {
                    ToolError::Cancelled
                } else {
                    ToolError::failed(format!("no se pudo completar la subida de prueba: {error}"))
                }
            })?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(ToolError::failed(format!(
                "el servidor de speedtest.net respondió {status} en {url}"
            )));
        }
        let mut sink = Vec::new();
        response
            .body_mut()
            .as_reader()
            .read_to_end(&mut sink)
            .map_err(|error| {
                ToolError::failed(format!("se cortó la respuesta de la subida: {error}"))
            })?;
        sent += chunk as u64;
        if last_report.elapsed() >= REPORT_EVERY {
            last_report = Instant::now();
            report_upload(ctx, sent, max_bytes);
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    report_upload(ctx, sent, max_bytes);
    Ok(mbps(sent, elapsed))
}

/// Flujo completo contra la URL de descubrimiento indicada (la tool usa `DISCOVERY_URL`).
fn run_with_discovery(
    discovery_url: &str,
    mode: ModePlan,
    ctx: &dyn ToolRunContext,
) -> Result<SpeedResult, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let agent = http_agent();
    ctx.progress(0.0, &t("tools.network.speed_test.progress.server"));
    let servers = fetch_servers(&agent, discovery_url, ctx)?;
    let server = pick_fastest_server(&agent, &servers, ctx)?;
    let Some(base) = server.base_url() else {
        return Err(ToolError::failed(
            "el servidor elegido no tiene una URL válida",
        ));
    };
    ctx.progress(0.05, &t("tools.network.speed_test.progress.latency"));
    let latency_ms = measure_latency(&agent, &base, mode.latency_samples, ctx)?;
    let download_mbps = measure_download(&agent, &base, mode, ctx)?;
    let upload_mbps = measure_upload(&agent, &base, mode, ctx)?;
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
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
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "network.speed_test",
            name_key: "tools.network.speed_test.title",
            description_key: "tools.network.speed_test.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "mode",
                        FieldKind::Choice(MODE_CHOICES),
                        "tools.network.speed_test.field.mode",
                    )
                    .default_value("fast")
                    .hint("tools.network.speed_test.field.mode.hint"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let mode = mode_for(input)?;
        let result = run_with_discovery(DISCOVERY_URL, mode, ctx)?;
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

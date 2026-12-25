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
        Ok(ToolOutput::text(&text))
    }
}

/// Herramienta `network.speed_test`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(SpeedTest)]
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};

    use dux_contracts::tool::FieldKind;

    use super::*;
    use crate::SimpleContext;

    const MOCK_IMAGE_BYTES: usize = 4 * 1024 * 1024;

    #[test]
    fn catalogacion_de_la_herramienta() {
        let tool = tools().remove(0);
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.id, "network.speed_test");
        assert_eq!(descriptor.categories, &[Category::Network]);
        assert!(!descriptor.custom_view);
        assert_eq!(descriptor.fields.len(), 1);
        assert_eq!(descriptor.fields[0].key, "mode");
        assert_eq!(descriptor.fields[0].default, Some("fast"));
        assert!(matches!(
            descriptor.fields[0].kind,
            FieldKind::Choice(choices) if choices.len() == 2
        ));
        assert!(
            descriptor
                .fields
                .iter()
                .all(|field| field.key != "base_url")
        );
    }

    #[test]
    fn conversiones_parseo_y_resumen() {
        assert_eq!(mbps(0, 1.0), 0.0);
        assert_eq!(mbps(1_000_000, 0.0), 0.0);
        assert_eq!(mbps(1_000_000, f64::NAN), 0.0);
        assert!((mbps(12_500_000, 1.0) - 100.0).abs() < 1e-9);
        assert!((mbps(1_250_000, 0.1) - 100.0).abs() < 1e-6);

        assert_eq!(mean(&[]), 0.0);
        assert_eq!(mean(&[10.0, 20.0, 30.0]), 20.0);

        let labels = SummaryLabels {
            download: "Bajada",
            upload: "Subida",
            latency: "Latencia",
        };
        assert_eq!(
            format_summary(123.456, 45.678, 12.345, &labels),
            "Bajada: 123.5 Mbps · Subida: 45.7 Mbps · Latencia: 12.3 ms"
        );
        assert_eq!(
            format_summary(f64::NAN, -1.0, 0.0, &labels),
            "Bajada: 0.0 Mbps · Subida: 0.0 Mbps · Latencia: 0.0 ms"
        );

        let server = Server {
            url: "http://speedtest.uno:8080/speedtest/upload.php".into(),
            host: "speedtest.uno:8080".into(),
            name: "Piura".into(),
            country: "Peru".into(),
            sponsor: "Mi Fibra ISP".into(),
        };
        assert_eq!(
            server.base_url().as_deref(),
            Some("http://speedtest.uno:8080")
        );
        assert_eq!(format_server(&server), "Mi Fibra ISP (Piura, Peru)");
        let only_host = Server {
            url: String::new(),
            host: "speedtest.dos:8080".into(),
            name: String::new(),
            country: String::new(),
            sponsor: String::new(),
        };
        assert_eq!(
            only_host.base_url().as_deref(),
            Some("http://speedtest.dos:8080")
        );
        assert_eq!(format_server(&only_host), "speedtest.dos:8080");
    }

    #[test]
    fn parseo_de_servidores_y_seleccion() {
        let sample = r#"[
            {"url":"http:\/\/speedtest.uno:8080\/speedtest\/upload.php","host":"speedtest.uno:8080",
             "name":"Piura","country":"Peru","sponsor":"Mi Fibra ISP","distance":29},
            {"url":"https:\/\/speedtest.dos\/speedtest\/upload.php","host":"speedtest.dos:8080",
             "name":"Lima","country":"Peru","sponsor":"Claro"},
            {"url":"ftp:\/\/invalido\/speedtest\/upload.php","host":"","name":"Malo","country":"","sponsor":""},
            {"name":"Sin direccion"},
            "no es objeto",
            {"host":"solo.host:8080"}
        ]"#;
        let servers = parse_servers(sample);
        assert_eq!(servers.len(), 4);
        assert_eq!(servers[0].sponsor, "Mi Fibra ISP");
        assert_eq!(
            servers[0].base_url().as_deref(),
            Some("http://speedtest.uno:8080")
        );
        assert_eq!(
            servers[1].base_url().as_deref(),
            Some("https://speedtest.dos")
        );
        assert_eq!(servers[2].base_url(), None);
        assert_eq!(
            servers[3].base_url().as_deref(),
            Some("http://solo.host:8080")
        );
        assert_eq!(pick_server(&servers), Some(&servers[0]));

        // El primero con URL inválida se salta.
        let skip_first = vec![
            Server {
                url: "ftp://malo".into(),
                host: String::new(),
                name: "Malo".into(),
                country: String::new(),
                sponsor: String::new(),
            },
            servers[1].clone(),
        ];
        assert_eq!(pick_server(&skip_first), Some(&servers[1]));
        assert!(pick_server(&[]).is_none());
        assert!(parse_servers("no es json").is_empty());
        assert!(parse_servers(r#"{"url":"http://uno"}"#).is_empty());
    }

    #[test]
    fn valida_modo() {
        let ctx = SimpleContext::new(std::env::temp_dir());
        let result = tools()
            .remove(0)
            .run(&ToolInput::new().with("mode", "turbo"), &ctx);
        assert!(matches!(result, Err(ToolError::Invalid(_))));
    }

    #[test]
    fn mide_velocidad_contra_servidor_local() {
        let server = TestServer::with_config(Config::default());
        let ctx = SimpleContext::new(std::env::temp_dir());
        let discovery = format!("http://{}/api/js/servers?engine=js&limit=10", server.addr);
        let result =
            run_with_discovery(&discovery, FAST, &ctx).expect("prueba de velocidad simulada");
        assert!(
            result.download_mbps > 0.0,
            "bajada: {}",
            result.download_mbps
        );
        assert!(result.upload_mbps > 0.0, "subida: {}", result.upload_mbps);
        assert!(result.latency_ms >= 0.0, "latencia: {}", result.latency_ms);
        assert_eq!(result.server.sponsor, "Mi Fibra ISP");
        assert_eq!(result.server.name, "Piura");
        assert_eq!(result.server.country, "Peru");

        let text = format!(
            "{}\nServidor: {}",
            format_summary(
                result.download_mbps,
                result.upload_mbps,
                result.latency_ms,
                &SummaryLabels {
                    download: "Bajada",
                    upload: "Subida",
                    latency: "Latencia",
                },
            ),
            format_server(&result.server)
        );
        assert_eq!(text.matches(" Mbps").count(), 2, "resumen: {text}");
        assert!(text.contains("Bajada: "), "resumen: {text}");
        assert!(text.contains("Subida: "), "resumen: {text}");
        assert!(text.contains("Latencia: "), "resumen: {text}");
        assert!(
            text.ends_with("Servidor: Mi Fibra ISP (Piura, Peru)"),
            "resumen: {text}"
        );

        let events = ctx.events();
        assert!(events.len() >= 6, "eventos de progreso: {}", events.len());
        assert!(
            events
                .iter()
                .all(|event| event.fraction.is_some_and(|f| (0.0..=1.0).contains(&f))),
            "fracciones fuera de rango"
        );
        assert_eq!(events.first().unwrap().fraction, Some(0.0));
        assert_eq!(events.last().unwrap().fraction, Some(1.0));
    }

    #[test]
    fn errores_de_descubrimiento_y_servidor() {
        let ctx = SimpleContext::new(std::env::temp_dir());

        let empty = TestServer::with_config(Config {
            empty_servers: true,
            ..Config::default()
        });
        let discovery = format!("http://{}/api/js/servers?engine=js&limit=10", empty.addr);
        let error = run_with_discovery(&discovery, FAST, &ctx).unwrap_err();
        assert!(
            matches!(&error, ToolError::Failed(message) if message.contains("no devolvió servidores")),
            "error: {error}"
        );

        let broken = TestServer::with_config(Config {
            discovery_status: 503,
            ..Config::default()
        });
        let discovery = format!("http://{}/api/js/servers?engine=js&limit=10", broken.addr);
        let error = run_with_discovery(&discovery, FAST, &ctx).unwrap_err();
        assert!(
            matches!(&error, ToolError::Failed(message) if message.contains("503")),
            "error: {error}"
        );

        let failing = TestServer::with_config(Config {
            server_status: 406,
            ..Config::default()
        });
        let discovery = format!("http://{}/api/js/servers?engine=js&limit=10", failing.addr);
        let error = run_with_discovery(&discovery, FAST, &ctx).unwrap_err();
        assert!(
            matches!(&error, ToolError::Failed(message) if message.contains("406")),
            "error: {error}"
        );

        let unreachable = run_with_discovery("http://127.0.0.1:9/api/js/servers", FAST, &ctx);
        assert!(matches!(unreachable, Err(ToolError::Failed(_))));
    }

    #[test]
    fn cancelacion_previa_y_durante_la_descarga() {
        // Cancelación antes de empezar: no toca la red.
        let ctx = SimpleContext::new(std::env::temp_dir());
        ctx.cancel_token().cancel();
        let result = tools().remove(0).run(&ToolInput::new(), &ctx);
        assert!(matches!(result, Err(ToolError::Cancelled)));

        // Cancelación a mitad de una descarga lenta: corta en menos de un segundo.
        let server = TestServer::with_config(Config {
            slow_download: true,
            ..Config::default()
        });
        let ctx = SimpleContext::new(std::env::temp_dir());
        let token = ctx.cancel_token();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            token.cancel();
        });
        let discovery = format!("http://{}/api/js/servers?engine=js&limit=10", server.addr);
        let started = Instant::now();
        let result = run_with_discovery(&discovery, FAST, &ctx);
        assert!(matches!(result, Err(ToolError::Cancelled)));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "tardó {:?}",
            started.elapsed()
        );
        canceller.join().unwrap();
    }

    #[test]
    #[ignore = "prueba real contra speedtest.net; requiere red"]
    fn prueba_real_contra_speedtest_net() {
        let ctx = SimpleContext::new(std::env::temp_dir());
        let result = tools()
            .remove(0)
            .run(&ToolInput::new().with("mode", "fast"), &ctx)
            .expect("prueba real contra speedtest.net");
        println!("{}", result.text.expect("resumen"));
    }

    /// Comportamiento configurable del servidor HTTP mínimo de pruebas.
    #[derive(Clone, Copy)]
    struct Config {
        slow_download: bool,
        empty_servers: bool,
        discovery_status: u16,
        server_status: u16,
    }

    impl Default for Config {
        fn default() -> Self {
            Self {
                slow_download: false,
                empty_servers: false,
                discovery_status: 200,
                server_status: 200,
            }
        }
    }

    /// Servidor HTTP mínimo en loopback: descubrimiento, latencia, imagen y subida.
    struct TestServer {
        addr: SocketAddr,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn with_config(config: Config) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("puerto libre");
            let addr = listener.local_addr().unwrap();
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = serve(stream, addr, config);
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                addr,
                stop,
                handle: Some(handle),
            }
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn serve(mut stream: TcpStream, addr: SocketAddr, config: Config) -> std::io::Result<()> {
        // En Windows el socket aceptado puede heredar el modo no bloqueante del listener.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut head = Vec::new();
        let mut buffer = [0u8; 1024];
        let end = loop {
            if let Some(position) = head.windows(4).position(|window| window == b"\r\n\r\n") {
                break position + 4;
            }
            let read = stream.read(&mut buffer)?;
            if read == 0 {
                return Ok(());
            }
            head.extend_from_slice(&buffer[..read]);
            if head.len() > 64 * 1024 {
                return Ok(());
            }
        };
        let text = String::from_utf8_lossy(&head[..end]).into_owned();
        let first = text.lines().next().unwrap_or("");
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        let content_length = text
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);

        if method == "POST" {
            // Drena el cuerpo; parte pudo venir ya leída junto a las cabeceras.
            let mut remaining = content_length.saturating_sub(head.len() - end);
            while remaining > 0 {
                let want = remaining.min(buffer.len());
                let read = stream.read(&mut buffer[..want])?;
                if read == 0 {
                    break;
                }
                remaining -= read;
            }
            if target.starts_with("/speedtest/upload.php") {
                if config.server_status != 200 {
                    write_status(&mut stream, config.server_status)?;
                    return Ok(());
                }
                let body = format!("size={content_length}\n");
                write_response(&mut stream, "text/plain", body.as_bytes())?;
            } else {
                write_status(&mut stream, 404)?;
            }
        } else if target.starts_with("/api/js/servers") {
            if config.discovery_status != 200 {
                write_status(&mut stream, config.discovery_status)?;
                return Ok(());
            }
            let body = if config.empty_servers {
                "[]".to_string()
            } else {
                format!(
                    r#"[{{"url":"http:\/\/{addr}\/speedtest\/upload.php","host":"{addr}","name":"Piura","country":"Peru","sponsor":"Mi Fibra ISP","distance":1}},{{"url":"ftp:\/\/invalido\/speedtest\/upload.php","host":"","name":"Malo","country":"","sponsor":""}}]"#
                )
            };
            write_response(&mut stream, "application/json", body.as_bytes())?;
        } else if target.starts_with("/speedtest/latency.txt") {
            if config.server_status != 200 {
                write_status(&mut stream, config.server_status)?;
                return Ok(());
            }
            write_response(&mut stream, "text/plain", b"test=test\n")?;
        } else if target.starts_with("/speedtest/random") {
            if config.server_status != 200 {
                write_status(&mut stream, config.server_status)?;
                return Ok(());
            }
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {MOCK_IMAGE_BYTES}\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(header.as_bytes())?;
            let chunk = vec![0u8; READ_CHUNK];
            let mut left = MOCK_IMAGE_BYTES;
            while left > 0 {
                let piece = if config.slow_download {
                    left.min(4096)
                } else {
                    left.min(chunk.len())
                };
                stream.write_all(&chunk[..piece])?;
                left -= piece;
                if config.slow_download {
                    thread::sleep(Duration::from_millis(25));
                }
            }
        } else if target.starts_with("/cdn-cgi/trace") || target == "/" {
            write_response(&mut stream, "text/plain", b"ok\n")?;
        } else {
            write_status(&mut stream, 404)?;
        }
        Ok(())
    }

    fn write_response(
        stream: &mut TcpStream,
        content_type: &str,
        body: &[u8],
    ) -> std::io::Result<()> {
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(header.as_bytes())?;
        stream.write_all(body)
    }

    fn write_status(stream: &mut TcpStream, status: u16) -> std::io::Result<()> {
        let reason = match status {
            404 => "Not Found",
            406 => "Not Acceptable",
            503 => "Service Unavailable",
            _ => "Error",
        };
        stream.write_all(
            format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
    }
}

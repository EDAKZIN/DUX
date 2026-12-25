//! Test de velocidad de Internet contra un servidor compatible con los endpoints públicos
//! de `speed.cloudflare.com`: `/cdn-cgi/trace` (latencia), `/__down?bytes=N` (descarga) y
//! `/__up` (subida).
//!
//! El cliente es bloqueante (`ureq` con rustls), lee la descarga por trozos, informa del
//! progreso y respeta la cancelación soltando el lector para cerrar la conexión.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use dux_contracts::tool::{
    Category, Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;

/// URL base pública por defecto.
pub const DEFAULT_BASE_URL: &str = "https://speed.cloudflare.com";

const READ_CHUNK: usize = 64 * 1024;
const REPORT_EVERY: Duration = Duration::from_millis(100);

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

/// Plan de medición de un modo: muestras de latencia, tope de bytes y tiempo objetivo de descarga.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModePlan {
    pub latency_samples: usize,
    pub download_bytes: u64,
    pub download_secs: f64,
    pub upload_bytes: usize,
}

/// Modo rápido (~10 s): pocos datos y tres muestras de latencia.
pub const FAST: ModePlan = ModePlan {
    latency_samples: 3,
    download_bytes: 25 * 1024 * 1024,
    download_secs: 3.0,
    upload_bytes: 8 * 1024 * 1024,
};

/// Modo normal (~20 s): más datos y cinco muestras de latencia.
pub const NORMAL: ModePlan = ModePlan {
    latency_samples: 5,
    download_bytes: 100 * 1024 * 1024,
    download_secs: 7.0,
    upload_bytes: 25 * 1024 * 1024,
};

/// Etiquetas traducidas del resumen final.
pub struct SummaryLabels<'a> {
    pub download: &'a str,
    pub upload: &'a str,
    pub latency: &'a str,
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

/// Convierte el cuerpo `clave=valor` de `/cdn-cgi/trace` en un mapa, ignorando líneas inválidas.
pub fn parse_trace(body: &str) -> BTreeMap<String, String> {
    body.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            (!key.is_empty()).then(|| (key.to_string(), value.trim().to_string()))
        })
        .collect()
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

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .user_agent(concat!("DUX/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn base_url(input: &ToolInput) -> Result<String, ToolError> {
    let raw = input.text("base_url").trim().trim_end_matches('/');
    let base = if raw.is_empty() {
        DEFAULT_BASE_URL
    } else {
        raw
    };
    let lower = base.to_ascii_lowercase();
    let host = base.split_once("://").map(|(_, rest)| rest).unwrap_or("");
    if !(lower.starts_with("http://") || lower.starts_with("https://")) || host.is_empty() {
        return Err(ToolError::invalid(
            "la URL base debe empezar por http:// o https://",
        ));
    }
    Ok(base.to_string())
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

/// Latencia media (ms) de `samples` peticiones a `/cdn-cgi/trace`.
fn measure_latency(
    agent: &ureq::Agent,
    base: &str,
    samples: usize,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    let url = format!("{base}/cdn-cgi/trace");
    let samples = samples.max(1);
    let mut times = Vec::with_capacity(samples);
    for index in 0..samples {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let started = Instant::now();
        let mut response = agent.get(&url).call().map_err(|error| {
            ToolError::failed(format!(
                "no se pudo conectar con el servidor de velocidad: {error}"
            ))
        })?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(ToolError::failed(format!(
                "el servidor de velocidad respondió {status} en {url}"
            )));
        }
        let mut body = String::new();
        response
            .body_mut()
            .as_reader()
            .read_to_string(&mut body)
            .map_err(|error| {
                ToolError::failed(format!(
                    "se cortó la respuesta del servidor de velocidad: {error}"
                ))
            })?;
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        let fraction = 0.15 * (index + 1) as f32 / samples as f32;
        ctx.progress(fraction, &t("tools.network.speed_test.progress.latency"));
    }
    Ok(mean(&times))
}

fn report_download(ctx: &dyn ToolRunContext, read: u64, total: u64) {
    let done = read.min(total);
    let fraction = 0.15 + 0.5 * (done as f32 / total.max(1) as f32);
    let message = format!(
        "{} {} / {}",
        t("tools.network.speed_test.progress.download"),
        human_bytes(done),
        human_bytes(total)
    );
    ctx.progress(fraction, &message);
}

/// Descarga hasta `download_bytes` o hasta agotar `download_secs`; devuelve Mbps.
fn measure_download(
    agent: &ureq::Agent,
    base: &str,
    mode: ModePlan,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    report_download(ctx, 0, mode.download_bytes);
    let url = format!("{base}/__down?bytes={}", mode.download_bytes);
    let mut response = agent.get(&url).call().map_err(|error| {
        ToolError::failed(format!("no se pudo iniciar la descarga de prueba: {error}"))
    })?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(ToolError::failed(format!(
            "el servidor de velocidad respondió {status} en la descarga de prueba"
        )));
    }
    let mut reader = response.body_mut().as_reader();
    let mut buffer = vec![0u8; READ_CHUNK];
    let mut total = 0u64;
    let started = Instant::now();
    let mut last_report = Instant::now();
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
                    report_download(ctx, total, mode.download_bytes);
                }
                if started.elapsed().as_secs_f64() >= mode.download_secs {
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
    let elapsed = started.elapsed().as_secs_f64();
    report_download(ctx, total, mode.download_bytes);
    Ok(mbps(total, elapsed))
}

/// Sube `upload_bytes` a `/__up`; devuelve Mbps.
fn measure_upload(
    agent: &ureq::Agent,
    base: &str,
    mode: ModePlan,
    ctx: &dyn ToolRunContext,
) -> Result<f64, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let url = format!("{base}/__up");
    let payload = vec![0u8; mode.upload_bytes];
    let started = Instant::now();
    let response = agent.post(&url).send(&payload[..]).map_err(|error| {
        if ctx.is_cancelled() {
            ToolError::Cancelled
        } else {
            ToolError::failed(format!("no se pudo completar la subida de prueba: {error}"))
        }
    })?;
    let elapsed = started.elapsed().as_secs_f64();
    let status = response.status().as_u16();
    if status != 200 {
        return Err(ToolError::failed(format!(
            "el servidor de velocidad respondió {status} en la subida de prueba"
        )));
    }
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    Ok(mbps(payload.len() as u64, elapsed))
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
                        "base_url",
                        FieldKind::Text,
                        "tools.network.speed_test.field.base_url",
                    )
                    .default_value(DEFAULT_BASE_URL)
                    .placeholder("tools.network.speed_test.field.base_url.placeholder")
                    .hint("tools.network.speed_test.field.base_url.hint"),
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
        let base = base_url(input)?;
        let mode = mode_for(input)?;
        let agent = http_agent();
        ctx.progress(0.0, &t("tools.network.speed_test.progress.latency"));
        let latency_ms = measure_latency(&agent, &base, mode.latency_samples, ctx)?;
        let download_mbps = measure_download(&agent, &base, mode, ctx)?;
        ctx.progress(0.67, &t("tools.network.speed_test.progress.upload"));
        let upload_mbps = measure_upload(&agent, &base, mode, ctx)?;
        let download_label = t("tools.network.speed_test.out.download");
        let upload_label = t("tools.network.speed_test.out.upload");
        let latency_label = t("tools.network.speed_test.out.latency");
        let summary = format_summary(
            download_mbps,
            upload_mbps,
            latency_ms,
            &SummaryLabels {
                download: &download_label,
                upload: &upload_label,
                latency: &latency_label,
            },
        );
        ctx.progress(1.0, &t("tools.network.speed_test.progress.done"));
        Ok(ToolOutput::text(&summary))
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

    #[test]
    fn catalogacion_de_la_herramienta() {
        let tool = tools().remove(0);
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.id, "network.speed_test");
        assert_eq!(descriptor.categories, &[Category::Network]);
        assert!(!descriptor.custom_view);
        assert_eq!(descriptor.fields.len(), 2);
        assert_eq!(descriptor.fields[0].default, Some(DEFAULT_BASE_URL));
        assert_eq!(descriptor.fields[1].default, Some("fast"));
        assert!(matches!(
            descriptor.fields[1].kind,
            FieldKind::Choice(choices) if choices.len() == 2
        ));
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

        let trace = parse_trace("fl=abc\nh=1.2.3.4\n\ncolo=MAD\nsin_igual\n=roto\nhttp=http/3\n");
        assert_eq!(trace.len(), 4);
        assert_eq!(trace.get("colo").map(String::as_str), Some("MAD"));
        assert_eq!(trace.get("h").map(String::as_str), Some("1.2.3.4"));
        assert_eq!(trace.get("fl").map(String::as_str), Some("abc"));
        assert_eq!(trace.get("http").map(String::as_str), Some("http/3"));
        assert!(!trace.contains_key("sin_igual"));
        assert!(!trace.contains_key(""));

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
    }

    #[test]
    fn valida_url_base_y_modo() {
        for invalid in [
            "ftp://servidor",
            "servidor.local",
            "https://",
            "  http://  ",
        ] {
            let ctx = SimpleContext::new(std::env::temp_dir());
            let result = tools()
                .remove(0)
                .run(&ToolInput::new().with("base_url", invalid), &ctx);
            assert!(
                matches!(result, Err(ToolError::Invalid(_))),
                "debía fallar: {invalid}"
            );
        }
        let ctx = SimpleContext::new(std::env::temp_dir());
        let result = tools()
            .remove(0)
            .run(&ToolInput::new().with("mode", "turbo"), &ctx);
        assert!(matches!(result, Err(ToolError::Invalid(_))));
    }

    #[test]
    fn mide_velocidad_contra_servidor_local() {
        let server = TestServer::start(false);
        let ctx = SimpleContext::new(std::env::temp_dir());
        let base = format!("http://{}", server.addr);
        let result = tools()
            .remove(0)
            .run(
                &ToolInput::new().with("base_url", base).with("mode", "fast"),
                &ctx,
            )
            .expect("prueba de velocidad local");
        let text = result.text.expect("resumen");
        assert_eq!(text.matches(" Mbps").count(), 2, "resumen: {text}");
        assert!(text.contains(" ms"), "resumen: {text}");
        let numbers: Vec<f64> = text
            .split_whitespace()
            .filter_map(|word| word.parse::<f64>().ok())
            .collect();
        assert_eq!(numbers.len(), 3, "resumen: {text}");
        assert!(numbers[0] > 0.0, "bajada: {text}");
        assert!(numbers[1] > 0.0, "subida: {text}");
        assert!(numbers[2] >= 0.0, "latencia: {text}");

        let events = ctx.events();
        assert!(events.len() >= 6, "eventos de progreso: {}", events.len());
        assert!(
            events
                .iter()
                .all(|event| event.fraction.is_some_and(|f| (0.0..=1.0).contains(&f))),
            "fracciones fuera de rango"
        );
        let last = events.last().unwrap();
        assert_eq!(last.fraction, Some(1.0));
    }

    #[test]
    fn cancelacion_prevía_y_durante_la_descarga() {
        // Cancelación antes de empezar: no toca la red.
        let ctx = SimpleContext::new(std::env::temp_dir());
        ctx.cancel_token().cancel();
        let result = tools().remove(0).run(
            &ToolInput::new().with("base_url", "http://127.0.0.1:9"),
            &ctx,
        );
        assert!(matches!(result, Err(ToolError::Cancelled)));

        // Cancelación a mitad de una descarga lenta: corta en menos de un segundo.
        let server = TestServer::start(true);
        let ctx = SimpleContext::new(std::env::temp_dir());
        let token = ctx.cancel_token();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            token.cancel();
        });
        let base = format!("http://{}", server.addr);
        let started = Instant::now();
        let result = tools().remove(0).run(
            &ToolInput::new().with("base_url", base).with("mode", "fast"),
            &ctx,
        );
        assert!(matches!(result, Err(ToolError::Cancelled)));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "tardó {:?}",
            started.elapsed()
        );
        canceller.join().unwrap();
    }

    /// Servidor HTTP mínimo en loopback: traza, descarga de N bytes y subida drenada.
    struct TestServer {
        addr: SocketAddr,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn start(slow_download: bool) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("puerto libre");
            let addr = listener.local_addr().unwrap();
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = serve(stream, slow_download);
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

    fn serve(mut stream: TcpStream, slow_download: bool) -> std::io::Result<()> {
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
            stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            )?;
        } else if target.starts_with("/cdn-cgi/trace") {
            let body = "fl=test\nh=127.0.0.1\ncolo=LOC\n";
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes())?;
            stream.write_all(body.as_bytes())?;
        } else if let Some(raw) = target.strip_prefix("/__down?bytes=") {
            let bytes: usize = raw.trim().parse().unwrap_or(0);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {bytes}\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(header.as_bytes())?;
            let chunk = vec![0u8; 64 * 1024];
            let mut left = bytes;
            while left > 0 {
                let piece = if slow_download {
                    left.min(4096)
                } else {
                    left.min(chunk.len())
                };
                stream.write_all(&chunk[..piece])?;
                left -= piece;
                if slow_download {
                    thread::sleep(Duration::from_millis(25));
                }
            }
        } else {
            stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )?;
        }
        Ok(())
    }
}

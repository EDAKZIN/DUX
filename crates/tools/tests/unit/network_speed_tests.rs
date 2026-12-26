use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dux_contracts::result::{ResultView, SpeedTestView};

use super::*;
use crate::SimpleContext;

const MOCK_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const FAST_CHUNK: usize = 64 * 1024;
const PACED_CHUNK: usize = 4 * 1024;
const SERVER_BUFFER: usize = 16 * 1024;

/// Configuración reducida para tests: latencia mínima y ventanas de 250 ms.
fn short_config(streams: usize) -> SpeedConfig {
    SpeedConfig {
        latency_samples: 2,
        warmup: Duration::from_millis(40),
        download_duration: Duration::from_millis(250),
        upload_duration: Duration::from_millis(250),
        streams,
        candidate_servers: 1,
        candidate_samples: 1,
    }
}

fn run_local(
    server: &TestServer,
    config: &SpeedConfig,
    ctx: &SimpleContext,
) -> Result<SpeedResult, ToolError> {
    let discovery = format!("http://{}/api/js/servers?engine=js&limit=10", server.addr);
    run_with_discovery(&discovery, config, ctx)
}

#[test]
fn catalogacion_de_la_herramienta() {
    let tool = tools().remove(0);
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.id, "network.speed_test");
    assert_eq!(descriptor.categories, &[Category::Network]);
    assert!(!descriptor.custom_view);
    // Sin opciones: la prueba se ejecuta directamente y no hay campo de modo ni servidor.
    assert!(descriptor.fields.is_empty());
    assert!(
        descriptor
            .fields
            .iter()
            .all(|field| field.key != "mode" && field.key != "base_url")
    );
}

#[test]
fn configuracion_de_produccion_mide_con_varios_flujos() {
    let config = SpeedConfig::default();
    assert!((5..=8).contains(&config.latency_samples));
    assert!((4..=6).contains(&config.streams));
    assert_eq!(config.download_duration, Duration::from_secs(10));
    assert_eq!(config.upload_duration, Duration::from_secs(10));
    assert!(config.warmup >= Duration::from_secs(1));
    assert!(config.warmup <= Duration::from_secs(2));
    assert!((3..=5).contains(&config.candidate_servers));
    let total = config.warmup + config.download_duration + config.upload_duration;
    assert!(total >= Duration::from_secs(20) && total <= Duration::from_secs(25));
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

    let payload = upload_payload(64 * 1024, 12345);
    assert_eq!(payload, upload_payload(64 * 1024, 12345));
    assert_eq!(payload.len(), 64 * 1024);
    // El patrón pseudoaleatorio no es un bloque uniforme de ceros ni un ciclo corto.
    let zeros = payload.iter().filter(|byte| **byte == 0).count();
    assert!(zeros < 1024, "demasiados ceros: {zeros}");
    assert_eq!(payload[0], upload_payload(64 * 1024, 12345)[0]);
    // Saltos de 251 en 251 ya no se usan: bytes consecutivos no son una progresión simple.
    assert!(
        payload
            .windows(2)
            .any(|pair| pair[0].wrapping_add(1) != pair[1])
    );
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
fn mide_velocidad_contra_servidor_local() {
    let server = TestServer::with_config(Config::default());
    let ctx = SimpleContext::new(std::env::temp_dir());
    let result = run_local(&server, &short_config(4), &ctx).expect("prueba de velocidad simulada");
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

    let output = speed_output(&result);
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
    assert_eq!(output.text.as_deref(), Some(text.as_str()));
    match output.view {
        Some(ResultView::SpeedTest(view)) => {
            assert!(
                (view.download_mbps - result.download_mbps as f32).abs() < 1e-3,
                "bajada: {} vs {}",
                view.download_mbps,
                result.download_mbps
            );
            assert!((view.upload_mbps - result.upload_mbps as f32).abs() < 1e-3);
            assert!((view.latency_ms - result.latency_ms as f32).abs() < 1e-3);
            assert_eq!(view.server.as_deref(), Some("Mi Fibra ISP (Piura, Peru)"));
        }
        other => panic!("vista inesperada: {other:?}"),
    }
    assert_eq!(text.matches(" Mbps").count(), 2, "resumen: {text}");
    assert!(text.contains("Bajada: "), "resumen: {text}");
    assert!(text.contains("Subida: "), "resumen: {text}");
    assert!(text.contains("Latencia: "), "resumen: {text}");
    assert!(
        text.ends_with("Servidor: Mi Fibra ISP (Piura, Peru)"),
        "resumen: {text}"
    );

    // Fases y velocidad en vivo por el progreso.
    let events = ctx.events();
    assert!(events.len() >= 8, "eventos de progreso: {}", events.len());
    assert!(
        events
            .iter()
            .all(|event| event.fraction.is_some_and(|f| (0.0..=1.0).contains(&f))),
        "fracciones fuera de rango"
    );
    assert!(
        events
            .windows(2)
            .all(|pair| pair[0].fraction <= pair[1].fraction),
        "el progreso debe ser monótono"
    );
    assert_eq!(events.first().unwrap().fraction, Some(0.0));
    assert_eq!(events.first().unwrap().message, "Buscando servidor");
    assert_eq!(events.last().unwrap().fraction, Some(1.0));
    assert_eq!(events.last().unwrap().message, "Prueba completada");
    assert!(
        events
            .iter()
            .any(|event| event.message == "Midiendo latencia"),
        "falta la fase de latencia"
    );
    assert!(
        events.iter().any(|event| {
            event.message.starts_with("Descargando · ") && event.message.ends_with(" Mbps")
        }),
        "falta velocidad en vivo en bajada: {:?}",
        events.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
    assert!(
        events.iter().any(|event| {
            event.message.starts_with("Subiendo · ") && event.message.ends_with(" Mbps")
        }),
        "falta velocidad en vivo en subida: {:?}",
        events.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn flujos_paralelos_en_bajada_y_subida() {
    let server = TestServer::with_config(Config::default());
    let ctx = SimpleContext::new(std::env::temp_dir());
    let base = format!("http://{}", server.addr);
    let config = SpeedConfig {
        streams: 4,
        warmup: Duration::from_millis(40),
        download_duration: Duration::from_millis(200),
        upload_duration: Duration::from_millis(200),
        ..short_config(4)
    };
    let download = measure_download(&base, &config, &ctx).expect("bajada en paralelo");
    assert!(download > 0.0);
    assert!(
        server.max_download() >= 2,
        "la bajada debe abrir varias conexiones a la vez: {}",
        server.max_download()
    );
    let upload = measure_upload(&base, &config, &ctx).expect("subida en paralelo");
    assert!(upload > 0.0);
    assert!(
        server.max_upload() >= 2,
        "la subida debe abrir varias conexiones a la vez: {}",
        server.max_upload()
    );
}

#[test]
fn calcula_mbps_con_servidor_limitado() {
    // Cada conexión recibe 4 KiB cada 40 ms = 102 400 B/s = 0,8192 Mbps.
    let server = TestServer::with_config(Config {
        download_pace: Some(Duration::from_millis(40)),
        ..Config::default()
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let base = format!("http://{}", server.addr);
    let base_config = SpeedConfig {
        latency_samples: 1,
        warmup: Duration::from_millis(80),
        download_duration: Duration::from_millis(500),
        upload_duration: Duration::from_millis(500),
        streams: 1,
        candidate_servers: 1,
        candidate_samples: 1,
    };
    let single = measure_download(&base, &base_config, &ctx).expect("un flujo");
    let four = measure_download(
        &base,
        &SpeedConfig {
            streams: 4,
            ..base_config
        },
        &ctx,
    )
    .expect("cuatro flujos");
    // Tolerancia amplia: el ritmo real depende del sistema y de los tiempos de lectura.
    assert!(
        (0.45..=1.3).contains(&single),
        "un flujo debería rondar 0.82 Mbps: {single}"
    );
    assert!(
        (2.0..=4.8).contains(&four),
        "cuatro flujos deberían rondar 3.28 Mbps: {four}"
    );
    assert!(
        four > single * 2.0,
        "los flujos paralelos deben multiplicar el caudal: uno={single}, cuatro={four}"
    );
}

#[test]
fn salida_de_velocidad_exporta_vista_y_sanea_valores() {
    let server = Server {
        url: "http://speedtest.uno:8080/speedtest/upload.php".into(),
        host: "speedtest.uno:8080".into(),
        name: "Piura".into(),
        country: "Peru".into(),
        sponsor: "Mi Fibra ISP".into(),
    };
    let result = SpeedResult {
        download_mbps: 123.456,
        upload_mbps: 45.678,
        latency_ms: 12.345,
        server,
    };
    let output = speed_output(&result);
    assert_eq!(
        output.text.as_deref(),
        Some(
            "Bajada: 123.5 Mbps · Subida: 45.7 Mbps · Latencia: 12.3 ms\nServidor: Mi Fibra ISP (Piura, Peru)"
        )
    );
    assert_eq!(
        output.view,
        Some(ResultView::SpeedTest(SpeedTestView {
            download_mbps: 123.456,
            upload_mbps: 45.678,
            latency_ms: 12.345,
            server: Some("Mi Fibra ISP (Piura, Peru)".into()),
        }))
    );

    // Valores no finitos/negativos se sanean igual que en el resumen; sin servidor no hay fila.
    let empty_server = Server {
        url: String::new(),
        host: String::new(),
        name: String::new(),
        country: String::new(),
        sponsor: String::new(),
    };
    let sanitized = speed_output(&SpeedResult {
        download_mbps: f64::NAN,
        upload_mbps: -2.0,
        latency_ms: 0.0,
        server: empty_server,
    });
    assert_eq!(
        sanitized.text.as_deref(),
        Some("Bajada: 0.0 Mbps · Subida: 0.0 Mbps · Latencia: 0.0 ms")
    );
    assert_eq!(
        sanitized.view,
        Some(ResultView::SpeedTest(SpeedTestView {
            download_mbps: 0.0,
            upload_mbps: 0.0,
            latency_ms: 0.0,
            server: None,
        }))
    );
}

#[test]
fn errores_de_descubrimiento_y_servidor() {
    let ctx = SimpleContext::new(std::env::temp_dir());
    let config = SpeedConfig {
        latency_samples: 1,
        warmup: Duration::from_millis(10),
        download_duration: Duration::from_millis(120),
        upload_duration: Duration::from_millis(120),
        streams: 2,
        candidate_servers: 1,
        candidate_samples: 1,
    };

    let empty = TestServer::with_config(Config {
        empty_servers: true,
        ..Config::default()
    });
    let error = run_local(&empty, &config, &ctx).unwrap_err();
    assert!(
        matches!(&error, ToolError::Failed(message) if message.contains("no devolvió servidores")),
        "error: {error}"
    );

    let broken = TestServer::with_config(Config {
        discovery_status: 503,
        ..Config::default()
    });
    let error = run_local(&broken, &config, &ctx).unwrap_err();
    assert!(
        matches!(&error, ToolError::Failed(message) if message.contains("503")),
        "error: {error}"
    );

    let failing = TestServer::with_config(Config {
        server_status: 406,
        ..Config::default()
    });
    let error = run_local(&failing, &config, &ctx).unwrap_err();
    assert!(
        matches!(&error, ToolError::Failed(message) if message.contains("406")),
        "error: {error}"
    );

    // Todos los flujos de bajada fallan con 503: error claro y sin quedarse esperando.
    let no_download = TestServer::with_config(Config {
        download_status: 503,
        ..Config::default()
    });
    let started = Instant::now();
    let error = run_local(&no_download, &config, &ctx).unwrap_err();
    assert!(
        matches!(&error, ToolError::Failed(message) if message.contains("503") && message.contains("flujo de descarga")),
        "error: {error}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "tardó {:?}",
        started.elapsed()
    );

    // Todos los flujos de subida fallan con 503: error claro.
    let no_upload = TestServer::with_config(Config {
        upload_status: 503,
        ..Config::default()
    });
    let started = Instant::now();
    let error = run_local(&no_upload, &config, &ctx).unwrap_err();
    assert!(
        matches!(&error, ToolError::Failed(message) if message.contains("503") && message.contains("flujo de subida")),
        "error: {error}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "tardó {:?}",
        started.elapsed()
    );

    let unreachable = run_with_discovery("http://127.0.0.1:9/api/js/servers", &config, &ctx);
    assert!(matches!(unreachable, Err(ToolError::Failed(_))));
}

#[test]
fn cancelacion_previa_y_durante_la_descarga() {
    // Cancelación antes de empezar: no toca la red.
    let ctx = SimpleContext::new(std::env::temp_dir());
    ctx.cancel_token().cancel();
    let result = tools().remove(0).run(&ToolInput::new(), &ctx);
    assert!(matches!(result, Err(ToolError::Cancelled)));

    // Cancelación a mitad de la bajada lenta con varios flujos: corta en menos de un segundo.
    let server = TestServer::with_config(Config {
        download_pace: Some(Duration::from_millis(25)),
        ..Config::default()
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let token = ctx.cancel_token();
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        token.cancel();
    });
    let config = SpeedConfig {
        latency_samples: 2,
        warmup: Duration::from_millis(40),
        download_duration: Duration::from_secs(5),
        upload_duration: Duration::from_secs(5),
        streams: 4,
        candidate_servers: 1,
        candidate_samples: 1,
    };
    let started = Instant::now();
    let result = run_local(&server, &config, &ctx);
    assert!(matches!(result, Err(ToolError::Cancelled)));
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "tardó {:?}",
        started.elapsed()
    );
    canceller.join().unwrap();
}

#[test]
fn cancelacion_durante_la_subida() {
    let server = TestServer::with_config(Config::default());
    let ctx = SimpleContext::new(std::env::temp_dir());
    let token = ctx.cancel_token();
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(80));
        token.cancel();
    });
    let config = SpeedConfig {
        upload_duration: Duration::from_secs(5),
        streams: 4,
        ..short_config(4)
    };
    let base = format!("http://{}", server.addr);
    let started = Instant::now();
    let result = measure_upload(&base, &config, &ctx);
    assert!(
        matches!(result, Err(ToolError::Cancelled)),
        "resultado: {result:?}"
    );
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
    let started = Instant::now();
    let result = tools()
        .remove(0)
        .run(&ToolInput::new(), &ctx)
        .expect("prueba real contra speedtest.net");
    let elapsed = started.elapsed().as_secs_f64();
    println!("duración: {elapsed:.1} s");
    println!("{}", result.text.expect("resumen"));
}

/// Comportamiento configurable del servidor HTTP mínimo de pruebas.
#[derive(Clone, Copy)]
struct Config {
    /// Retardo por cada trozo de 4 KiB de una imagen: limita el ritmo por conexión.
    download_pace: Option<Duration>,
    empty_servers: bool,
    discovery_status: u16,
    /// Estado HTTP de `latency.txt`.
    server_status: u16,
    /// Estado HTTP de `random*.jpg`.
    download_status: u16,
    /// Estado HTTP de `upload.php`.
    upload_status: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            download_pace: None,
            empty_servers: false,
            discovery_status: 200,
            server_status: 200,
            download_status: 200,
            upload_status: 200,
        }
    }
}

/// Estado compartido entre el hilo aceptador, los hilos de conexión y los tests.
struct Shared {
    addr: SocketAddr,
    config: Config,
    stop: AtomicBool,
    active_download: AtomicUsize,
    max_download: AtomicUsize,
    active_upload: AtomicUsize,
    max_upload: AtomicUsize,
}

/// Cuenta una conexión activa y actualiza el máximo observado mientras viva.
struct ActiveGuard<'a> {
    counter: &'a AtomicUsize,
}

impl<'a> ActiveGuard<'a> {
    fn enter(counter: &'a AtomicUsize, max: &AtomicUsize) -> Self {
        let current = counter.fetch_add(1, Ordering::AcqRel) + 1;
        max.fetch_max(current, Ordering::AcqRel);
        Self { counter }
    }
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Servidor HTTP mínimo en loopback: descubrimiento, latencia, imagen y subida.
/// Acepta y atiende conexiones concurrentes, cada una en su propio hilo.
struct TestServer {
    addr: SocketAddr,
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

impl TestServer {
    fn with_config(config: Config) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("puerto libre");
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let shared = Arc::new(Shared {
            addr,
            config,
            stop: AtomicBool::new(false),
            active_download: AtomicUsize::new(0),
            max_download: AtomicUsize::new(0),
            active_upload: AtomicUsize::new(0),
            max_upload: AtomicUsize::new(0),
        });
        let accept_shared = Arc::clone(&shared);
        let handle = thread::spawn(move || {
            while !accept_shared.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let conn_shared = Arc::clone(&accept_shared);
                        thread::spawn(move || {
                            let _ = serve(stream, conn_shared);
                        });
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
            shared,
            handle: Some(handle),
        }
    }

    fn max_download(&self) -> usize {
        self.shared.max_download.load(Ordering::Acquire)
    }

    fn max_upload(&self) -> usize {
        self.shared.max_upload.load(Ordering::Acquire)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(mut stream: TcpStream, shared: Arc<Shared>) -> std::io::Result<()> {
    // En Windows el socket aceptado puede heredar el modo no bloqueante del listener.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let config = shared.config;
    let mut head = Vec::new();
    let mut buffer = [0u8; SERVER_BUFFER];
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
    // Parte del cuerpo pudo venir ya leída junto a las cabeceras.
    let already_read = head.len().saturating_sub(end);

    if method == "POST" {
        if target.starts_with("/speedtest/upload.php") {
            let _active = ActiveGuard::enter(&shared.active_upload, &shared.max_upload);
            let mut remaining = content_length.saturating_sub(already_read);
            while remaining > 0 && !shared.stop.load(Ordering::Relaxed) {
                let want = remaining.min(buffer.len());
                let read = stream.read(&mut buffer[..want])?;
                if read == 0 {
                    return Ok(());
                }
                remaining -= read;
            }
            if remaining > 0 || shared.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if config.upload_status != 200 {
                write_status(&mut stream, config.upload_status)?;
                return Ok(());
            }
            let body = format!("size={content_length}\n");
            write_response(&mut stream, "text/plain", body.as_bytes())?;
        } else {
            let mut remaining = content_length.saturating_sub(already_read);
            while remaining > 0 {
                let want = remaining.min(buffer.len());
                let read = stream.read(&mut buffer[..want])?;
                if read == 0 {
                    break;
                }
                remaining -= read;
            }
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
                r#"[{{"url":"http:\/\/{addr}\/speedtest\/upload.php","host":"{addr}","name":"Piura","country":"Peru","sponsor":"Mi Fibra ISP","distance":1}},{{"url":"ftp:\/\/invalido\/speedtest\/upload.php","host":"","name":"Malo","country":"","sponsor":""}}]"#,
                addr = shared.addr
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
        if config.download_status != 200 {
            write_status(&mut stream, config.download_status)?;
            return Ok(());
        }
        let _active = ActiveGuard::enter(&shared.active_download, &shared.max_download);
        serve_download(&mut stream, &shared)?;
    } else if target.starts_with("/cdn-cgi/trace") || target == "/" {
        write_response(&mut stream, "text/plain", b"ok\n")?;
    } else {
        write_status(&mut stream, 404)?;
    }
    Ok(())
}

/// Envía una imagen de `MOCK_IMAGE_BYTES`, a ritmo libre o limitado por conexión.
fn serve_download(stream: &mut TcpStream, shared: &Shared) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {MOCK_IMAGE_BYTES}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes())?;
    let pause = shared.config.download_pace;
    let chunk = if pause.is_some() {
        PACED_CHUNK
    } else {
        FAST_CHUNK
    };
    let zeros = vec![0u8; chunk];
    let started = Instant::now();
    let mut sent = 0usize;
    let mut index = 0u64;
    while sent < MOCK_IMAGE_BYTES && !shared.stop.load(Ordering::Relaxed) {
        if let Some(pace) = pause {
            let due = pace * index as u32;
            loop {
                if shared.stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let elapsed = started.elapsed();
                if elapsed >= due {
                    break;
                }
                thread::sleep((due - elapsed).min(Duration::from_millis(10)));
            }
        }
        let piece = chunk.min(MOCK_IMAGE_BYTES - sent);
        if stream.write_all(&zeros[..piece]).is_err() {
            return Ok(());
        }
        sent += piece;
        index += 1;
    }
    Ok(())
}

fn write_response(stream: &mut TcpStream, content_type: &str, body: &[u8]) -> std::io::Result<()> {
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

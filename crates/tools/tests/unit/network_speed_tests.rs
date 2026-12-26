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
    let result = run_with_discovery(&discovery, FAST, &ctx).expect("prueba de velocidad simulada");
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

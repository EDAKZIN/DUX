//! Servidor HTTP local de pruebas y utilidades compartidas por los tests de integración.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dux_contracts::task::{CancelToken, Progress};

/// Petición HTTP recibida por el servidor de pruebas.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// Respuesta que devuelve el manejador del servidor de pruebas.
#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub throttle: Option<(usize, Duration)>,
}

impl Response {
    pub fn new(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".to_string(), content_type.to_string())],
            body,
            throttle: None,
        }
    }

    pub fn ok(content_type: &str, body: Vec<u8>) -> Self {
        Self::new(200, content_type, body)
    }

    pub fn text(content_type: &str, body: &str) -> Self {
        Self::new(200, content_type, body.as_bytes().to_vec())
    }

    pub fn status(status: u16, body: &str) -> Self {
        Self::new(
            status,
            "text/plain; charset=utf-8",
            body.as_bytes().to_vec(),
        )
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Envía el cuerpo en trozos con una pausa entre cada uno (para simular lentitud).
    pub fn throttled(mut self, chunk: usize, delay: Duration) -> Self {
        self.throttle = Some((chunk, delay));
        self
    }
}

type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync + 'static>;

/// Servidor HTTP/1.1 mínimo en 127.0.0.1 con un puerto efímero; atiende cada conexión en un hilo.
pub struct TestServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<Request>>>,
    accept_thread: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler: Handler = Arc::new(handler);
        let stop = Arc::new(AtomicBool::new(false));
        let log: Arc<Mutex<Vec<Request>>> = Arc::new(Mutex::new(Vec::new()));
        let stop_bg = Arc::clone(&stop);
        let log_bg = Arc::clone(&log);
        let accept_thread = thread::spawn(move || {
            // Aceptación bloqueante: en Windows el socket aceptado hereda el modo no bloqueante
            // del listener, así que no se pone el listener en no bloqueante.
            while let Ok((stream, _)) = listener.accept() {
                if stop_bg.load(Ordering::SeqCst) {
                    break;
                }
                let _ = stream.set_nonblocking(false);
                let handler = Arc::clone(&handler);
                let log = Arc::clone(&log_bg);
                thread::spawn(move || handle_connection(stream, &handler, &log));
            }
        });
        Self {
            addr,
            stop,
            log,
            accept_thread: Some(accept_thread),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    pub fn requests(&self) -> Vec<Request> {
        self.log.lock().unwrap().clone()
    }

    pub fn clear_requests(&self) {
        self.log.lock().unwrap().clear();
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 2048];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&buffer[..n]);
                if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
                if bytes.len() > 64 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.split("\r\n");
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    Some(Request {
        method,
        path,
        headers,
    })
}

fn handle_connection(mut stream: TcpStream, handler: &Handler, log: &Mutex<Vec<Request>>) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    log.lock().unwrap().push(request.clone());
    let response = handler(&request);
    let reason = match response.status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        500 => "Internal Server Error",
        _ => "Status",
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nConnection: close\r\n",
        response.status, reason
    );
    let mut has_length = false;
    for (name, value) in &response.headers {
        if name.eq_ignore_ascii_case("content-length") {
            has_length = true;
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if !has_length {
        head.push_str(&format!("Content-Length: {}\r\n", response.body.len()));
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if request.method != "HEAD" {
        match response.throttle {
            Some((chunk, delay)) => {
                let chunk = chunk.max(1);
                for part in response.body.chunks(chunk) {
                    if stream.write_all(part).is_err() {
                        break;
                    }
                    let _ = stream.flush();
                    thread::sleep(delay);
                }
            }
            None => {
                let _ = stream.write_all(&response.body);
            }
        }
    }
    let _ = stream.flush();
}

/// Respuesta de archivo con soporte de `Range: bytes=N-` (206 + Content-Range) y 416.
pub fn file_response(request: &Request, body: &[u8], content_type: &str) -> Response {
    if let Some(range) = request.header("range")
        && let Some(spec) = range.trim().strip_prefix("bytes=")
        && let Some((start_text, end_text)) = spec.split_once('-')
    {
        let start: usize = start_text.trim().parse().unwrap_or(usize::MAX);
        if start >= body.len() {
            return Response::status(416, "rango fuera de tamaño");
        }
        let end = if end_text.trim().is_empty() {
            body.len() - 1
        } else {
            end_text
                .trim()
                .parse::<usize>()
                .unwrap_or(body.len() - 1)
                .min(body.len() - 1)
        };
        let slice = body[start..=end].to_vec();
        return Response::new(206, content_type, slice).header(
            "Content-Range",
            &format!("bytes {start}-{end}/{}", body.len()),
        );
    }
    Response::new(200, content_type, body.to_vec())
}

/// Directorio temporal que se borra al salir del ámbito.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "dux-downloads-it-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &PathBuf {
        &self.0
    }

    pub fn join(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Contexto de progreso de pruebas con token de cancelación controlable.
pub struct TestCtx {
    pub token: CancelToken,
}

impl TestCtx {
    pub fn new() -> Self {
        Self {
            token: CancelToken::new(),
        }
    }
}

impl Progress for TestCtx {
    fn report(&self, _fraction: Option<f32>, _message: &str) {}

    fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }
}

/// Datos deterministas de `len` bytes con una cabecera `prefix` para pruebas de sniffing.
pub fn payload(prefix: &[u8], len: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(len);
    data.extend_from_slice(prefix);
    let mut state: u32 = 0x1234_5678;
    while data.len() < len {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        data.push((state >> 24) as u8);
    }
    data.truncate(len);
    data
}

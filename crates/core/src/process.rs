//! Lanzamiento controlado de procesos externos con captura de salida y cancelación.

use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use dux_contracts::task::CancelToken;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Sin ventana de consola para los procesos hijos (ffmpeg, yt-dlp, gallery-dl...).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Flujo de salida de un proceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stream {
    Stdout,
    Stderr,
}

/// Descripción de un proceso a lanzar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
}

impl CommandSpec {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }
}

/// Resultado de un proceso terminado. La salida conserva los saltos de línea originales.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessOutput {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Error al lanzar o esperar un proceso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessError {
    Spawn(String),
    Io(String),
    Cancelled,
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProcessError::Spawn(message) => write!(f, "no se pudo iniciar el proceso: {message}"),
            ProcessError::Io(message) => write!(f, "error de E/S del proceso: {message}"),
            ProcessError::Cancelled => f.write_str("proceso cancelado"),
        }
    }
}

impl std::error::Error for ProcessError {}

/// Lee líneas del flujo, las envía al hilo llamante y devuelve el texto completo al terminar.
fn spawn_reader<R: Read + Send + 'static>(
    reader: R,
    stream: Stream,
    sender: mpsc::Sender<(Stream, String)>,
) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut raw = Vec::new();
        let mut full = String::new();
        loop {
            raw.clear();
            match reader.read_until(b'\n', &mut raw) {
                Ok(0) => break,
                Ok(_) => {
                    let chunk = String::from_utf8_lossy(&raw);
                    full.push_str(&chunk);
                    let line = chunk.trim_end_matches(['\r', '\n']);
                    if !line.is_empty() && sender.send((stream, line.to_string())).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        full
    })
}

/// Ejecuta un proceso sin ventana, con stdin nulo y stdout/stderr capturados.
/// Las líneas se entregan a `on_line` en el hilo llamante; si `token` se cancela, se mata el
/// proceso y se devuelve `ProcessError::Cancelled`. Los procesos hijos no se esperan al cancelar.
pub fn run(
    spec: &CommandSpec,
    token: &CancelToken,
    on_line: &mut dyn FnMut(Stream, &str),
) -> Result<ProcessOutput, ProcessError> {
    let mut command = Command::new(&spec.program);
    command.args(&spec.args);
    if let Some(cwd) = &spec.cwd {
        command.current_dir(cwd);
    }
    for (key, value) in &spec.env {
        command.env(key, value);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    let mut child = command
        .spawn()
        .map_err(|error| ProcessError::Spawn(format!("{}: {error}", spec.program.display())))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ProcessError::Io("stdout no disponible".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| ProcessError::Io("stderr no disponible".into()))?;

    let (sender, receiver) = mpsc::channel::<(Stream, String)>();
    let stdout_handle = spawn_reader(stdout, Stream::Stdout, sender.clone());
    let stderr_handle = spawn_reader(stderr, Stream::Stderr, sender.clone());
    drop(sender);

    loop {
        match receiver.recv_timeout(POLL_INTERVAL) {
            Ok((stream, line)) => on_line(stream, &line),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if token.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            // No se unen los lectores: un nieto puede seguir vivo y mantener el pipe abierto.
            return Err(ProcessError::Cancelled);
        }
    }

    let status = child
        .wait()
        .map_err(|error| ProcessError::Io(format!("esperando al proceso: {error}")))?;
    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    Ok(ProcessOutput {
        success: status.success(),
        code: status.code(),
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn spec(args: &[&str]) -> CommandSpec {
        CommandSpec::new("cmd.exe").args(args.iter().copied())
    }

    #[test]
    fn captura_stdout_y_lineas() {
        let token = CancelToken::new();
        let mut lines = Vec::new();
        let output = run(
            &spec(&["/C", "echo", "hola"]),
            &token,
            &mut |stream, line| {
                lines.push((stream, line.to_string()));
            },
        )
        .unwrap();
        assert!(output.success);
        assert_eq!(output.code, Some(0));
        assert_eq!(output.stdout.trim(), "hola");
        assert!(output.stderr.is_empty());
        assert_eq!(lines, vec![(Stream::Stdout, "hola".to_string())]);
    }

    #[test]
    fn captura_stderr_y_codigo_de_error() {
        let token = CancelToken::new();
        let mut errors = Vec::new();
        let output = run(
            &spec(&["/C", "echo fallo 1>&2"]),
            &token,
            &mut |stream, line| {
                if stream == Stream::Stderr {
                    errors.push(line.to_string());
                }
            },
        )
        .unwrap();
        assert!(output.success);
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr.trim(), "fallo");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].trim(), "fallo");

        let output = run(&spec(&["/C", "exit", "3"]), &token, &mut |_, _| {}).unwrap();
        assert!(!output.success);
        assert_eq!(output.code, Some(3));
    }

    #[test]
    fn programa_inexistente_es_error_de_lanzamiento() {
        let token = CancelToken::new();
        let spec = CommandSpec::new(r"C:\ruta\dux-que-no-existe\programa.exe");
        let error = run(&spec, &token, &mut |_, _| {}).unwrap_err();
        assert!(matches!(error, ProcessError::Spawn(_)), "{error:?}");
        assert!(error.to_string().contains("no se pudo iniciar"));
    }

    #[test]
    fn cancelacion_mata_al_proceso_y_devuelve_cancelled() {
        let token = CancelToken::new();
        let canceller = token.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            canceller.cancel();
        });
        let started = Instant::now();
        let result = run(
            &spec(&["/C", "ping -n 10 127.0.0.1 > nul"]),
            &token,
            &mut |_, _| {},
        );
        assert_eq!(result, Err(ProcessError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn cancelacion_previa_no_bloquea() {
        let token = CancelToken::new();
        token.cancel();
        let result = run(
            &spec(&["/C", "ping -n 10 127.0.0.1 > nul"]),
            &token,
            &mut |_, _| {},
        );
        assert_eq!(result, Err(ProcessError::Cancelled));
    }

    #[test]
    fn error_muestra_mensajes() {
        assert_eq!(ProcessError::Cancelled.to_string(), "proceso cancelado");
        assert!(ProcessError::Spawn("x".into()).to_string().contains('x'));
        assert!(ProcessError::Io("y".into()).to_string().contains('y'));
    }
}

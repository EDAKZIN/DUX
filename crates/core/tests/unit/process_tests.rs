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

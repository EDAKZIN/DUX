use super::*;
use std::sync::Mutex;

/// Ejecutor falso que registra los argumentos y simula éxito o error.
struct FakeRunner {
    calls: Mutex<Vec<Vec<String>>>,
    fail: bool,
}

impl FakeRunner {
    fn new(fail: bool) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            fail,
        })
    }

    fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().unwrap().clone()
    }
}

impl ShutdownRunner for FakeRunner {
    fn run(&self, args: &[&str]) -> Result<(), String> {
        self.calls
            .lock()
            .unwrap()
            .push(args.iter().map(|arg| arg.to_string()).collect());
        if self.fail {
            Err("shutdown respondió con código 5".into())
        } else {
            Ok(())
        }
    }
}

fn temp_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir()
        .join(format!("dux-shutdown-{name}-{nanos}"))
        .join("shutdown.json")
}

#[test]
fn limites_y_presets() {
    assert_eq!(MIN_SECS, 60);
    assert_eq!(MAX_SECS, 86_400);
    assert_eq!(DEFAULT_SECS, 1800);
    assert_eq!(PRESETS_MIN, [15, 30, 60, 120]);
    assert_eq!(clamp_duration(0), 60);
    assert_eq!(clamp_duration(30), 60);
    assert_eq!(clamp_duration(90_000), 86_400);
    assert_eq!(clamp_duration(1800), 1800);
    assert_eq!(format_duration_short(900), "15 min");
    assert_eq!(format_duration_short(1800), "30 min");
    assert_eq!(format_duration_short(3600), "1 h");
    assert_eq!(format_duration_short(5400), "1 h 30 min");
    assert_eq!(format_duration_short(86_400), "24 h");
}

#[test]
fn cuenta_atras_y_hora_local() {
    assert_eq!(format_countdown(0), "00:00:00");
    assert_eq!(format_countdown(59), "00:00:59");
    assert_eq!(format_countdown(61), "00:01:01");
    assert_eq!(format_countdown(3661), "01:01:01");
    assert_eq!(format_countdown(86_400), "24:00:00");
    let hms = format_deadline_hms(0);
    assert_eq!(hms.len(), 5);
    assert!(hms.contains(':'));
}

#[test]
fn presets_y_ajuste_respetan_limites() {
    let runner = FakeRunner::new(false);
    let path = temp_path("adjust");
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner.clone());
    assert_eq!(timer.selected_secs(), DEFAULT_SECS);
    timer.set_selected(15 * 60);
    assert_eq!(timer.selected_secs(), 900);
    timer.set_selected(10);
    assert_eq!(timer.selected_secs(), MIN_SECS);
    timer.set_selected(MAX_SECS * 2);
    assert_eq!(timer.selected_secs(), MAX_SECS);
    timer.set_selected(MIN_SECS);
    timer.adjust(-300);
    assert_eq!(timer.selected_secs(), MIN_SECS);
    timer.set_selected(MAX_SECS);
    timer.adjust(300);
    assert_eq!(timer.selected_secs(), MAX_SECS);
    timer.set_selected(1800);
    timer.adjust(ADJUST_STEP_SECS as i64);
    assert_eq!(timer.selected_secs(), 2100);
    timer.adjust(-(ADJUST_STEP_SECS as i64));
    assert_eq!(timer.selected_secs(), 1800);
}

#[test]
fn programar_llama_a_shutdown_y_guarda_vencimiento() {
    let runner = FakeRunner::new(false);
    let path = temp_path("arm");
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner.clone());
    assert!(!timer.is_active());
    assert!(!timer.wants_ticks());
    timer.arm(900, 10_000).unwrap();
    assert_eq!(
        runner.calls(),
        vec![vec![
            "/s".to_string(),
            "/t".to_string(),
            "900".to_string(),
            "/c".to_string(),
            SHUTDOWN_COMMENT.to_string()
        ]]
    );
    assert!(timer.is_active());
    assert!(timer.wants_ticks());
    let active = timer.active().unwrap();
    assert_eq!(active.deadline_unix, 10_900);
    assert_eq!(active.total_secs, 900);
    assert_eq!(timer.remaining_secs(10_000), 900);
    assert_eq!(timer.remaining_secs(10_450), 450);
    assert_eq!(timer.remaining_secs(11_000), 0);
    assert!((timer.progress(10_000) - 0.0).abs() < 1e-6);
    assert!((timer.progress(10_450) - 0.5).abs() < 1e-6);
    assert!((timer.progress(10_900) - 1.0).abs() < 1e-6);
    assert!(path.exists());

    // Ya hay apagado: un segundo arm falla sin llamar a shutdown.
    assert!(timer.arm(600, 10_100).is_err());
    assert_eq!(runner.calls().len(), 1);
    // La persistencia contiene el vencimiento.
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("\"deadline_unix\": 10900"));
    assert!(saved.contains("\"total_secs\": 900"));
}

#[test]
fn arm_rechaza_duraciones_fuera_de_rango_sin_ejecutar() {
    let runner = FakeRunner::new(false);
    let path = temp_path("range");
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner.clone());
    assert!(timer.arm(0, 100).is_err());
    assert!(timer.arm(59, 100).is_err());
    assert!(timer.arm(MAX_SECS + 1, 100).is_err());
    assert!(runner.calls().is_empty());
    assert!(!timer.is_active());
    assert!(!path.exists());
    assert!(matches!(
        timer.last_error(),
        Some(ShutdownError::Schedule(_))
    ));
}

#[test]
fn si_shutdown_falla_no_guarda_vencimiento() {
    let runner = FakeRunner::new(true);
    let path = temp_path("fail");
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner.clone());
    let error = timer.arm(600, 500).unwrap_err();
    assert!(matches!(error, ShutdownError::Schedule(_)));
    assert_eq!(error.key(), "extras.shutdown.error");
    assert!(error.detail().contains("código 5"));
    assert!(!timer.is_active());
    assert!(!path.exists());
    assert!(timer.last_error().is_some());
    // Un arm posterior correcto limpia el error (con otro ejecutor).
    timer.set_runner(FakeRunner::new(false));
    timer.arm(600, 500).unwrap();
    assert!(timer.last_error().is_none());
    assert!(path.exists());
}

#[test]
fn cancelar_ejecuta_slash_a_y_limpia() {
    let runner = FakeRunner::new(false);
    let path = temp_path("cancel");
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner.clone());
    // Cancelar sin nada activo no llama a shutdown.
    timer.cancel().unwrap();
    assert!(runner.calls().is_empty());

    timer.arm(300, 100).unwrap();
    timer.cancel().unwrap();
    assert_eq!(runner.calls().len(), 2);
    assert_eq!(runner.calls()[1], vec!["/a".to_string()]);
    assert!(!timer.is_active());
    assert!(!timer.wants_ticks());
    assert!(!path.exists());

    // Si /a falla, se conserva el apagado y se expone el error.
    let failing = FakeRunner::new(true);
    let path2 = temp_path("cancel-fail");
    let mut timer2 = ShutdownTimer::with_runner(path2.clone(), FakeRunner::new(false));
    timer2.arm(300, 100).unwrap();
    timer2.set_runner(failing);
    let error = timer2.cancel().unwrap_err();
    assert!(matches!(error, ShutdownError::Cancel(_)));
    assert_eq!(error.key(), "extras.shutdown.cancel_error");
    assert!(timer2.is_active());
    assert!(path2.exists());
}

#[test]
fn restaura_apagado_vigente_y_limpia_vencido() {
    let path = temp_path("restore");
    let runner = FakeRunner::new(false);
    let base = unix_now();
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner.clone());
    timer.arm(1800, base).unwrap();
    // Reabrir: se restaura si aún no vence.
    let reopened = ShutdownTimer::with_runner(path.clone(), runner.clone());
    assert!(reopened.is_active());
    assert_eq!(reopened.remaining_secs(base + 500), 1300);
    assert_eq!(reopened.active().unwrap().deadline_unix, base + 1800);
    assert_eq!(reopened.selected_secs(), 1800);
    assert!(reopened.wants_ticks());

    // Reabrir cuando ya venció: se limpia el archivo y queda inactivo.
    let mut expired = ShutdownTimer::with_runner(path.clone(), runner.clone());
    expired.restore(base + 5000);
    assert!(!expired.is_active());
    assert!(!path.exists());

    // Archivo corrupto: se ignora sin pánico.
    std::fs::write(&path, "{ roto").unwrap();
    let broken = ShutdownTimer::with_runner(path.clone(), runner);
    assert!(!broken.is_active());
    std::fs::write(&path, r#"{"deadline_unix":0,"total_secs":0}"#).unwrap();
    let zero = ShutdownTimer::with_runner(path, FakeRunner::new(false));
    assert!(!zero.is_active());
}

#[test]
fn tick_al_vencer_pasa_a_apagando_y_limpia_archivo() {
    let path = temp_path("tick");
    let runner = FakeRunner::new(false);
    let mut timer = ShutdownTimer::with_runner(path.clone(), runner);
    timer.arm(600, 1000).unwrap();
    timer.tick(1300);
    assert!(!timer.is_firing());
    assert_eq!(timer.remaining_secs(1300), 300);
    assert!(timer.wants_ticks());
    timer.tick(1600);
    assert!(timer.is_firing());
    assert_eq!(timer.remaining_secs(1600), 0);
    assert!(!timer.wants_ticks());
    assert!(timer.is_active());
    assert!(!path.exists());
    // No se ejecuta nada adicional al vencer.
    timer.tick(5000);
    assert!(timer.is_firing());
}

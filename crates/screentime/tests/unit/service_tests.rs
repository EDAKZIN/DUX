use super::*;
use crate::sampler::Sample;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{SystemTime, UNIX_EPOCH};

struct FakeSampler {
    app: Arc<Mutex<Option<String>>>,
    background: Arc<Mutex<Vec<String>>>,
    idle_secs: Arc<AtomicU64>,
    display_required: Arc<AtomicBool>,
}

type SharedApp = Arc<Mutex<Option<String>>>;
type SharedBackground = Arc<Mutex<Vec<String>>>;
type SharedIdle = Arc<AtomicU64>;
type SharedDisplay = Arc<AtomicBool>;

impl FakeSampler {
    fn new(app: &str) -> (Self, SharedApp, SharedBackground, SharedIdle) {
        let (sampler, app, background, idle, _display) = Self::new_full(app);
        (sampler, app, background, idle)
    }

    fn new_full(app: &str) -> (Self, SharedApp, SharedBackground, SharedIdle, SharedDisplay) {
        let app = Arc::new(Mutex::new(Some(app.to_string())));
        let background = Arc::new(Mutex::new(Vec::new()));
        let idle_secs = Arc::new(AtomicU64::new(0));
        let display_required = Arc::new(AtomicBool::new(false));
        (
            Self {
                app: Arc::clone(&app),
                background: Arc::clone(&background),
                idle_secs: Arc::clone(&idle_secs),
                display_required: Arc::clone(&display_required),
            },
            app,
            background,
            idle_secs,
            display_required,
        )
    }
}

impl Sampler for FakeSampler {
    fn sample(&self) -> Sample {
        Sample {
            app: self
                .app
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            idle_secs: self.idle_secs.load(Ordering::SeqCst),
            background: self
                .background
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            display_required: self.display_required.load(Ordering::SeqCst),
        }
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-screentime-{name}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wait_for(mut condition: impl FnMut() -> bool, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if condition() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    condition()
}

#[test]
fn muestrea_con_sampler_falso_y_persiste_al_parar() {
    let dir = temp_dir("servicio");
    let path = dir.join("screentime.json");
    let (sampler, _app, _background, idle) = FakeSampler::new("Chrome.exe");
    let service = ScreenTimeService::with_sampler(
        &path,
        true,
        Box::new(sampler),
        Duration::from_millis(20),
        Duration::from_millis(60),
    );
    assert!(service.is_enabled());
    service.start();
    assert!(service.is_running());
    // El servicio solo lanza un hilo.
    service.start();

    let reached = wait_for(
        || service.today().usage.get("chrome").copied().unwrap_or(0) >= 1,
        Duration::from_secs(4),
    );
    assert!(reached, "deberia acumular al menos un segundo de uso");
    assert!(wait_for(|| path.exists(), Duration::from_secs(2)));

    // Mientras el usuario está inactivo no suma a la aplicación.
    idle.store(120, Ordering::SeqCst);
    let before_idle = service.today();
    let idle_reached = wait_for(|| service.today().idle_secs >= 1, Duration::from_secs(4));
    assert!(idle_reached, "deberia acumular tiempo inactivo");
    let after_idle = service.today();
    assert_eq!(
        after_idle.usage.get("chrome"),
        before_idle.usage.get("chrome")
    );

    service.stop();
    assert!(!service.is_running());
    // Idempotente y sin dejar archivo temporal.
    service.stop();
    assert!(!dir.join("screentime.json.tmp").exists());

    let saved: Tracker = storage::load(&path).unwrap().expect("json guardado");
    let today = chrono::Local::now().date_naive();
    let summary = saved.summary(today).expect("resumen de hoy");
    assert!(summary.usage.get("chrome").copied().unwrap_or(0) >= 1);
    assert!(summary.idle_secs >= 1);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pantalla_encendida_no_cuenta_como_inactivo() {
    let dir = temp_dir("pantalla-encendida");
    let path = dir.join("screentime.json");
    let (sampler, _app, _background, idle, display) = FakeSampler::new_full("Chrome.exe");
    let service = ScreenTimeService::with_sampler(
        &path,
        true,
        Box::new(sampler),
        Duration::from_millis(20),
        Duration::from_millis(50),
    );
    // Sin teclado ni raton (120 s), pero algo mantiene la pantalla encendida (video,
    // juego o llamada): sigue sumando a la app y no a inactivo.
    idle.store(120, Ordering::SeqCst);
    display.store(true, Ordering::SeqCst);
    service.start();
    let counted = wait_for(
        || service.today().usage.get("chrome").copied().unwrap_or(0) >= 1,
        Duration::from_secs(4),
    );
    assert!(
        counted,
        "con la pantalla en uso debe seguir sumando a la app"
    );
    assert_eq!(
        service.today().idle_secs,
        0,
        "no debe marcar inactivo mientras se ve algo"
    );

    // Al dejar de haber algo que mantenga la pantalla, el mismo idle pasa a inactivo y
    // deja de sumar a la app.
    display.store(false, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(80));
    let idle_start = service.today();
    let went_idle = wait_for(
        || service.today().idle_secs > idle_start.idle_secs,
        Duration::from_secs(4),
    );
    assert!(
        went_idle,
        "sin pantalla encendida debe volver a contar inactivo"
    );
    let after = service.today();
    assert_eq!(
        after.usage.get("chrome"),
        idle_start.usage.get("chrome"),
        "una vez inactivo no debe sumar a la app"
    );
    service.stop();
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn app_icons_devuelve_png_de_apps_conocidas_y_vacio_sin_datos() {
    use std::collections::BTreeMap;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    // Sin historial ni caché no hay iconos.
    let empty_dir = temp_dir("iconos-vacio");
    let empty_path = empty_dir.join("screentime.json");
    let (empty_sampler, _, _, _) = FakeSampler::new("Chrome.exe");
    let empty = ScreenTimeService::with_sampler(
        &empty_path,
        false,
        Box::new(empty_sampler),
        Duration::from_millis(50),
        Duration::from_millis(50),
    );
    assert!(empty.app_icons().is_empty());
    drop(empty);
    let _ = std::fs::remove_dir_all(&empty_dir);

    // Historial con notepad y caché de rutas apuntando al ejecutable real (sin lanzarlo).
    let dir = temp_dir("iconos");
    let path = dir.join("screentime.json");
    let today = chrono::Local::now().date_naive();
    let mut tracker = Tracker::new(today, true);
    tracker.record(
        today.and_hms_opt(12, 0, 0).expect("hora valida"),
        Some("Notepad.exe"),
        &[],
        120,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    storage::save(&path, &tracker).expect("guardar historial");
    let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
    if notepad.is_file() {
        let mut paths = BTreeMap::new();
        paths.insert("notepad".to_string(), notepad.display().to_string());
        storage::save(&icons_cache_path(&path), &paths).expect("guardar cache de rutas");
        let (sampler, _, _, _) = FakeSampler::new("Notepad.exe");
        let service = ScreenTimeService::with_sampler(
            &path,
            false,
            Box::new(sampler),
            Duration::from_millis(50),
            Duration::from_millis(50),
        );
        let icons = service.app_icons();
        let png = icons
            .iter()
            .find(|(app, _)| app == "notepad")
            .map(|(_, png)| png.as_slice())
            .expect("icono de notepad");
        assert!(
            png.starts_with(b"\x89PNG\r\n\x1a\n"),
            "el icono debe ser un PNG valido"
        );
        // La segunda consulta sale de la caché en memoria y coincide.
        assert_eq!(service.app_icons(), icons);
        // Una app oculta sin historial no inventa icono, pero no rompe la consulta.
        service.set_hidden_apps(vec!["app_inexistente".to_string()]);
        let with_hidden = service.app_icons();
        assert!(with_hidden.iter().any(|(app, _)| app == "notepad"));
        assert!(!with_hidden.iter().any(|(app, _)| app == "app_inexistente"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desactivado_no_muestrea_y_set_enabled_lo_activa() {
    let dir = temp_dir("desactivado");
    let path = dir.join("screentime.json");
    let (sampler, _app, _background, _idle) = FakeSampler::new("Notepad.exe");
    let service = ScreenTimeService::with_sampler(
        &path,
        false,
        Box::new(sampler),
        Duration::from_millis(20),
        Duration::from_millis(50),
    );
    assert!(!service.is_enabled());
    service.start();
    // Un rato desactivado (varios segundos) no debe acumular nada.
    thread::sleep(Duration::from_millis(3200));
    assert!(service.today().usage.is_empty());

    service.set_enabled(true);
    assert!(service.is_enabled());
    let reached = wait_for(
        || service.today().usage.get("notepad").copied().unwrap_or(0) >= 1,
        Duration::from_secs(4),
    );
    assert!(reached);
    // El tiempo desactivado no se acredita al reactivar.
    let after_enable = service.today().usage.get("notepad").copied().unwrap_or(0);
    assert!(
        after_enable <= 2,
        "uso inesperado tras reactivar: {after_enable} s"
    );

    service.set_enabled(false);
    assert!(!service.is_enabled());
    thread::sleep(Duration::from_millis(120));
    let saved = service.today();
    assert!(saved.usage.get("notepad").copied().unwrap_or(0) >= 1);
    service.stop();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn archivo_corrupto_se_envia_a_cuarentena_y_se_recupera_vacio() {
    let dir = temp_dir("corrupto");
    let path = dir.join("screentime.json");
    std::fs::write(&path, "{ esto no es json").unwrap();
    let (sampler, _app, _background, _idle) = FakeSampler::new("Chrome.exe");
    let service = ScreenTimeService::with_sampler(
        &path,
        true,
        Box::new(sampler),
        Duration::from_millis(20),
        Duration::from_millis(50),
    );
    assert!(dir.join("screentime.json.bad").exists());
    assert!(service.today().usage.is_empty());
    service.stop();
    assert!(path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn app_de_fondo_suma_sin_duplicar_y_respeta_inactividad() {
    let dir = temp_dir("fondo");
    let path = dir.join("screentime.json");
    let (sampler, _app, background, idle) = FakeSampler::new("Chrome.exe");
    background.lock().unwrap().push("Spotify.exe".to_string());
    let service = ScreenTimeService::with_sampler(
        &path,
        true,
        Box::new(sampler),
        Duration::from_millis(20),
        Duration::from_millis(40),
    );
    service.start();

    let both = wait_for(
        || {
            let today = service.today();
            today.usage.get("chrome").copied().unwrap_or(0) >= 1
                && today.usage.get("spotify").copied().unwrap_or(0) >= 1
        },
        Duration::from_secs(4),
    );
    assert!(both, "deberia acumular primer plano y app de fondo");
    let concurrent = service.today();
    // Cada intervalo activo suma a las dos apps, pero el reloj activo solo una vez.
    assert_eq!(
        concurrent.usage_total_secs(),
        concurrent.total_secs() * 2,
        "con dos apps activas la suma por app duplica al reloj activo"
    );
    // Spotify (fondo) queda separado de Chrome (primer plano).
    assert!(
        concurrent.background.get("spotify").copied().unwrap_or(0) >= 1,
        "spotify debe registrar su tiempo en segundo plano"
    );
    assert_eq!(
        concurrent.front_secs("spotify"),
        0,
        "spotify no esta en primer plano"
    );
    assert!(!concurrent.background.contains_key("chrome"));
    assert_eq!(
        concurrent.front_secs("chrome"),
        concurrent.usage.get("chrome").copied().unwrap_or(0),
        "todo el tiempo de chrome es primer plano"
    );

    // Si el fondo coincide con el primer plano, no se duplica.
    background.lock().unwrap().clear();
    background.lock().unwrap().push("Chrome.exe".to_string());
    thread::sleep(Duration::from_millis(160));
    let settled = service.today();
    let chrome_before = settled.usage.get("chrome").copied().unwrap_or(0);
    let spotify_before = settled.usage.get("spotify").copied().unwrap_or(0);
    let grew = wait_for(
        || service.today().usage.get("chrome").copied().unwrap_or(0) > chrome_before,
        Duration::from_secs(4),
    );
    assert!(grew);
    let after = service.today();
    assert_eq!(
        after.usage.get("spotify").copied().unwrap_or(0),
        spotify_before,
        "el fondo duplicado del primer plano no debe sumar aparte"
    );

    // Inactivo: ni el primer plano ni el fondo suman.
    background.lock().unwrap().push("Spotify.exe".to_string());
    idle.store(120, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(160));
    let before_idle = service.today();
    let idle_target = before_idle.idle_secs + 1;
    let idle_reached = wait_for(
        || service.today().idle_secs >= idle_target,
        Duration::from_secs(4),
    );
    assert!(idle_reached, "deberia acumular tiempo inactivo");
    let after_idle = service.today();
    assert_eq!(
        after_idle.usage.get("chrome").copied().unwrap_or(0),
        before_idle.usage.get("chrome").copied().unwrap_or(0)
    );
    assert_eq!(
        after_idle.usage.get("spotify").copied().unwrap_or(0),
        before_idle.usage.get("spotify").copied().unwrap_or(0)
    );
    assert_eq!(
        after_idle.background.get("spotify").copied().unwrap_or(0),
        before_idle.background.get("spotify").copied().unwrap_or(0),
        "inactivo tampoco suma al segundo plano"
    );

    service.stop();
    let saved: Tracker = storage::load(&path).unwrap().expect("json guardado");
    let today = chrono::Local::now().date_naive();
    let summary = saved.summary(today).expect("resumen de hoy");
    assert!(summary.active_secs.is_some());
    assert!(summary.usage.contains_key("spotify"));
    assert!(summary.background.get("spotify").copied().unwrap_or(0) >= 1);
    assert_eq!(summary.front_secs("spotify"), 0);
    assert!(summary.front_secs("chrome") >= 1);
    assert!(summary.idle_secs >= 1);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn apps_ocultas_filtran_resumenes_y_persisten() {
    let dir = temp_dir("ocultas");
    let path = dir.join("screentime.json");
    let (sampler, _app, background, _idle) = FakeSampler::new("Chrome.exe");
    background.lock().unwrap().push("Spotify.exe".to_string());
    let service = ScreenTimeService::with_sampler(
        &path,
        true,
        Box::new(sampler),
        Duration::from_millis(20),
        Duration::from_millis(40),
    );
    service.start();
    let both = wait_for(
        || {
            let today = service.today();
            today.usage.get("chrome").copied().unwrap_or(0) >= 1
                && today.usage.get("spotify").copied().unwrap_or(0) >= 1
        },
        Duration::from_secs(4),
    );
    assert!(
        both,
        "deberia registrar primer plano y fondo antes de ocultar"
    );
    assert!(service.known_apps().contains(&"chrome".to_string()));
    assert!(service.known_apps().contains(&"spotify".to_string()));
    assert!(
        service
            .app_totals()
            .iter()
            .any(|(app, secs)| app == "spotify" && *secs >= 1)
    );

    // Nombres sin normalizar, duplicados y vacíos: se guardan normalizados y ordenados.
    service.set_hidden_apps(vec![
        " Spotify.EXE ".to_string(),
        "spotify".to_string(),
        r"C:\Program Files\Google\Chrome.exe".to_string(),
        String::new(),
    ]);
    assert_eq!(
        service.hidden_apps(),
        vec!["chrome".to_string(), "spotify".to_string()]
    );
    // Todo lo activo está oculto: el resumen queda vacío y deja de sumar.
    thread::sleep(Duration::from_millis(160));
    let hidden_now = service.today();
    assert!(hidden_now.usage.is_empty());
    assert_eq!(hidden_now.total_secs(), 0);
    thread::sleep(Duration::from_millis(220));
    let hidden_later = service.today();
    assert!(hidden_later.usage.is_empty());
    assert_eq!(hidden_later.total_secs(), 0);
    // Las apps ocultas siguen en known_apps para poder volver a mostrarlas.
    assert_eq!(service.known_apps().len(), 2);
    service.stop();

    // La lista de ocultas y el historial en bruto sobreviven al reinicio.
    let saved: Tracker = storage::load(&path).unwrap().expect("json guardado");
    assert_eq!(
        saved.hidden_apps(),
        &["chrome".to_string(), "spotify".to_string()]
    );
    let today = chrono::Local::now().date_naive();
    assert!(
        saved
            .summary(today)
            .expect("resumen de hoy")
            .usage
            .is_empty()
    );

    // Nuevo servicio: mantiene las ocultas al arrancar y no suma; al volver a
    // mostrarlas reaparece su historial y se reanuda el registro.
    let (sampler2, _app2, background2, _idle2) = FakeSampler::new("Chrome.exe");
    background2.lock().unwrap().push("Spotify.exe".to_string());
    let service2 = ScreenTimeService::with_sampler(
        &path,
        true,
        Box::new(sampler2),
        Duration::from_millis(20),
        Duration::from_millis(40),
    );
    assert_eq!(
        service2.hidden_apps(),
        vec!["chrome".to_string(), "spotify".to_string()]
    );
    service2.start();
    thread::sleep(Duration::from_millis(200));
    assert!(service2.today().usage.is_empty());
    let totals_before = service2.app_totals();
    let total_of = |totals: &[(String, u64)], app: &str| {
        totals
            .iter()
            .find(|(name, _)| name == app)
            .map(|(_, secs)| *secs)
            .unwrap_or(0)
    };
    let chrome_before = total_of(&totals_before, "chrome");
    let spotify_before = total_of(&totals_before, "spotify");
    assert!(chrome_before >= 1 && spotify_before >= 1);

    service2.set_hidden_apps(Vec::new());
    assert!(service2.hidden_apps().is_empty());
    let resumed = wait_for(
        || {
            let totals = service2.app_totals();
            total_of(&totals, "chrome") > chrome_before
                && total_of(&totals, "spotify") > spotify_before
        },
        Duration::from_secs(4),
    );
    assert!(resumed, "al volver a mostrar debe reanudar el registro");
    let shown = service2.today();
    assert!(shown.usage.get("chrome").copied().unwrap_or(0) >= 1);
    assert!(shown.usage.get("spotify").copied().unwrap_or(0) >= 1);
    assert!(shown.total_secs() >= 1);
    service2.stop();

    drop(service2);
    drop(service);
    std::fs::remove_dir_all(&dir).unwrap();
}

use super::*;
use chrono::{Duration as ChronoDuration, NaiveDate};

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, day).unwrap()
}

fn at(day: u32, hour: u32) -> NaiveDateTime {
    date(day).and_hms_opt(hour, 0, 0).unwrap()
}

#[test]
fn normaliza_la_clave_de_aplicacion() {
    assert_eq!(app_key(r"C:\Program Files\Google\Chrome.exe"), "chrome");
    assert_eq!(app_key("Spotify.EXE"), "spotify");
    assert_eq!(app_key("  Code  "), "code");
    assert_eq!(app_key("   "), "");
}

#[test]
fn suma_por_aplicacion_y_separa_inactividad() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.record(
        at(10, 9),
        Some("Chrome.exe"),
        &[],
        5,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.record(
        at(10, 9),
        Some(r"C:\Apps\Code.EXE"),
        &[],
        3,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.record(
        at(10, 9),
        Some("chrome"),
        &[],
        2,
        59,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // Inactivo por encima del umbral: no suma a la app.
    tracker.record(
        at(10, 10),
        Some("chrome"),
        &[],
        7,
        61,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // Sin aplicación en primer plano: no suma a ninguna app, pero sí al tiempo activo.
    tracker.record(at(10, 10), None, &[], 4, 0, DEFAULT_IDLE_THRESHOLD_SECS);
    // Intervalo cero: no hace nada.
    tracker.record(
        at(10, 10),
        Some("chrome"),
        &[],
        0,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );

    let today = tracker.today(at(10, 11));
    assert_eq!(today.usage.get("chrome"), Some(&7));
    assert_eq!(today.usage.get("code"), Some(&3));
    assert_eq!(today.usage.len(), 2);
    assert_eq!(today.idle_secs, 7);
    assert_eq!(today.active_secs, Some(14));
    assert_eq!(today.total_secs(), 14);
    assert_eq!(today.usage_total_secs(), 10);
    assert_eq!(tracker.summary(date(10)), Some(today));
    assert_eq!(tracker.summary(date(9)), None);
}

#[test]
fn app_de_fondo_suma_sin_duplicar_el_primer_plano() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.record(
        at(10, 9),
        Some("chrome"),
        &["Spotify.exe".to_string(), "chrome.exe".to_string()],
        10,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // El fondo repetido con otras mayúsculas o extensión cuenta una sola vez.
    tracker.record(
        at(10, 9),
        Some("Code"),
        &[
            "SPOTIFY".to_string(),
            "spotify.exe".to_string(),
            "discord.exe".to_string(),
        ],
        5,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    let today = tracker.today(at(10, 10));
    assert_eq!(today.usage.get("chrome"), Some(&10));
    assert_eq!(today.usage.get("code"), Some(&5));
    assert_eq!(today.usage.get("spotify"), Some(&15));
    assert_eq!(today.usage.get("discord"), Some(&5));
    // El reloj activo solo suma una vez por intervalo: 10 + 5.
    assert_eq!(today.active_secs, Some(15));
    assert_eq!(today.total_secs(), 15);
    // La suma por app incluye el solapamiento: (10+10) + (5+5+5) = 35.
    assert_eq!(today.usage_total_secs(), 35);
    assert_eq!(today.idle_secs, 0);
    // Solo la parte que sonó en segundo plano va a `background`.
    assert_eq!(today.background.get("spotify"), Some(&15));
    assert_eq!(today.background.get("discord"), Some(&5));
    assert!(!today.background.contains_key("chrome"));
    assert!(!today.background.contains_key("code"));
    assert_eq!(today.front_secs("spotify"), 0);
    assert_eq!(today.background_secs("spotify"), 15);
    assert_eq!(today.front_secs("chrome"), 10);
    assert_eq!(today.front_secs("code"), 5);
    assert_eq!(today.background_total_secs(), 20);
}

#[test]
fn separa_primer_plano_y_segundo_plano_y_ordena() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.record(
        at(10, 9),
        Some("chrome"),
        &["Spotify".to_string(), "Discord".to_string()],
        10,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // Spotify pasa a primer plano y el sampler lo repite como fondo: el primer plano manda
    // y no se duplica; Spotify mantiene sus 10 s de fondo y suma 5 s de primer plano.
    tracker.record(
        at(10, 9),
        Some("Spotify"),
        &["spotify.exe".to_string()],
        5,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    // Sin ventana en primer plano: el audio de Discord sigue sumando en segundo plano.
    tracker.record(
        at(10, 9),
        None,
        &["Discord".to_string(), "DISCORD.exe".to_string()],
        7,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    let today = tracker.today(at(10, 10));
    assert_eq!(today.usage.get("chrome"), Some(&10));
    assert_eq!(today.usage.get("spotify"), Some(&15));
    assert_eq!(today.usage.get("discord"), Some(&17));
    assert_eq!(today.background.get("spotify"), Some(&10));
    assert_eq!(today.background.get("discord"), Some(&17));
    assert!(!today.background.contains_key("chrome"));
    assert_eq!(
        today.active_secs,
        Some(22),
        "el reloj suma una vez por intervalo"
    );
    assert_eq!(today.total_secs(), 22);
    assert_eq!(
        today.apps_breakdown(),
        vec![
            AppUsage {
                app: "chrome".to_string(),
                front_secs: 10,
                background_secs: 0,
            },
            AppUsage {
                app: "spotify".to_string(),
                front_secs: 5,
                background_secs: 10,
            },
            AppUsage {
                app: "discord".to_string(),
                front_secs: 0,
                background_secs: 17,
            },
        ]
    );
    let front: u64 = today
        .apps_breakdown()
        .iter()
        .map(|item| item.front_secs)
        .sum();
    let background: u64 = today
        .apps_breakdown()
        .iter()
        .map(|item| item.background_secs)
        .sum();
    assert_eq!(front, 15);
    assert_eq!(background, 27);
    assert_eq!(today.background_total_secs(), 27);
}

#[test]
fn segundo_plano_persiste_y_sobrevive_a_la_rotacion() {
    let mut tracker = Tracker::new(date(10), true);
    let bg = vec!["Spotify.exe".to_string()];
    tracker.record(at(10, 9), Some("chrome"), &bg, 10, 0, 60);
    tracker.record(at(11, 9), Some("code"), &[], 5, 0, 60);
    let archived = tracker.summary(date(10)).expect("dia archivado");
    assert_eq!(archived.background.get("spotify"), Some(&10));
    assert_eq!(archived.front_secs("chrome"), 10);
    assert_eq!(archived.front_secs("spotify"), 0);
    let next = tracker.today(at(11, 10));
    assert!(next.background.is_empty(), "el dia nuevo arranca sin fondo");
    assert_eq!(next.front_secs("code"), 5);

    let json = serde_json::to_string(&tracker).expect("serializar");
    assert!(
        json.contains("\"background\""),
        "se guarda el mapa de fondo"
    );
    let reloaded: Tracker = serde_json::from_str(&json).expect("recargar");
    let restored = reloaded.summary(date(10)).expect("archivado tras recargar");
    assert_eq!(restored.background.get("spotify"), Some(&10));
    assert_eq!(restored.front_secs("spotify"), 0);
}

#[test]
fn segundo_plano_nunca_supera_al_total() {
    let mut usage = BTreeMap::new();
    usage.insert("spotify".to_string(), 5u64);
    let mut background = BTreeMap::new();
    background.insert("spotify".to_string(), 10u64);
    background.insert("fantasma".to_string(), 3u64);
    let day = DayUsage {
        usage,
        background,
        idle_secs: 0,
        active_secs: Some(5),
    };
    assert_eq!(day.background_secs("spotify"), 5);
    assert_eq!(day.front_secs("spotify"), 0);
    assert_eq!(day.background_secs("fantasma"), 0);
    assert_eq!(day.background_secs("inexistente"), 0);
    assert_eq!(day.background_total_secs(), 5);
    assert_eq!(
        day.apps_breakdown(),
        vec![AppUsage {
            app: "spotify".to_string(),
            front_secs: 0,
            background_secs: 5,
        }]
    );
}

#[test]
fn inactivo_no_suma_apps_de_fondo() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.record(
        at(10, 9),
        Some("chrome"),
        &[],
        20,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.record(
        at(10, 9),
        Some("chrome"),
        &["Spotify.exe".to_string()],
        30,
        120,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    let today = tracker.today(at(10, 10));
    assert_eq!(today.usage.get("chrome"), Some(&20));
    assert!(!today.usage.contains_key("spotify"));
    assert!(today.background.is_empty());
    assert_eq!(today.idle_secs, 30);
    assert_eq!(today.total_secs(), 20);
    assert_eq!(today.usage_total_secs(), 20);
}

#[test]
fn desactivado_no_suma_nada() {
    let mut tracker = Tracker::new(date(10), false);
    tracker.record(
        at(10, 9),
        Some("chrome.exe"),
        &["spotify.exe".to_string()],
        30,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    tracker.record(
        at(10, 9),
        Some("chrome.exe"),
        &[],
        30,
        120,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    let today = tracker.today(at(10, 10));
    assert!(today.usage.is_empty());
    assert_eq!(today.idle_secs, 0);
    assert_eq!(today.total_secs(), 0);

    tracker.set_enabled(true);
    assert!(tracker.enabled());
    tracker.record(
        at(10, 10),
        Some("chrome.exe"),
        &[],
        30,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    assert_eq!(tracker.today(at(10, 10)).usage.get("chrome"), Some(&30));
}

#[test]
fn rota_el_dia_y_ordena_el_top() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.record(at(10, 23), Some("chrome"), &[], 100, 0, 60);
    tracker.record(at(10, 23), Some("code"), &[], 250, 0, 60);
    tracker.record(at(10, 23), Some("spotify"), &[], 100, 0, 60);
    tracker.record(at(10, 23), Some("code"), &[], 10, 90, 60);

    // Al día siguiente se archiva el día anterior y el actual empieza limpio.
    tracker.record(at(11, 8), Some("explorer"), &[], 45, 0, 60);
    let day10 = tracker.summary(date(10)).expect("dia archivado");
    assert_eq!(day10.usage.get("code"), Some(&250));
    assert_eq!(day10.idle_secs, 10);
    assert_eq!(day10.total_secs(), 450);
    assert_eq!(tracker.today(at(11, 9)).usage.get("explorer"), Some(&45));
    assert!(!tracker.today(at(11, 9)).usage.contains_key("chrome"));

    assert_eq!(
        tracker.top(date(10), 2),
        vec![("code".to_string(), 250), ("chrome".to_string(), 100)]
    );
    let day10_all = tracker.top(date(10), 10);
    assert_eq!(day10_all.len(), 3);
    assert_eq!(day10_all[1], ("chrome".to_string(), 100));
    assert_eq!(day10_all[2], ("spotify".to_string(), 100));
    assert_eq!(tracker.top(date(11), 5), vec![("explorer".to_string(), 45)]);
    assert!(tracker.top(date(9), 5).is_empty());
}

#[test]
fn historial_conserva_solo_los_ultimos_dias() {
    let mut tracker = Tracker::new(date(1), true);
    for offset in 0..(HISTORY_DAYS as i64 + 5) {
        let day = date(1) + ChronoDuration::days(offset);
        let noon = day.and_hms_opt(12, 0, 0).unwrap();
        tracker.record(noon, Some("app.exe"), &[], 10, 0, 60);
    }
    // El día en curso es el último visitado; los anteriores quedan archivados y podados.
    let last = date(1) + ChronoDuration::days(HISTORY_DAYS as i64 + 4);
    assert_eq!(tracker.day(), last);
    assert_eq!(tracker.history().len(), HISTORY_DAYS);
    let oldest_kept = last - ChronoDuration::days(HISTORY_DAYS as i64);
    assert!(tracker.summary(oldest_kept).is_some());
    assert!(
        tracker
            .summary(oldest_kept - ChronoDuration::days(1))
            .is_none()
    );
    assert_eq!(tracker.top(last, 1), vec![("app".to_string(), 10)]);
}

#[test]
fn dia_archivado_se_puede_consultar_aunque_no_haya_datos_nuevos() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.record(at(10, 12), Some("chrome"), &[], 20, 0, 60);
    // Simula el arranque del día siguiente antes de la primera muestra.
    tracker.roll_to(date(11));
    assert_eq!(
        tracker.summary(date(10)).unwrap().usage.get("chrome"),
        Some(&20)
    );
    assert_eq!(tracker.today(at(11, 0)).total_secs(), 0);
    // Un día sin uso no crea resumen archivado.
    tracker.roll_to(date(12));
    assert!(tracker.summary(date(11)).is_none());
}

#[test]
fn json_antiguo_carga_y_se_migra_al_registrar() {
    // Formato anterior sin `active_secs` (ni en el día en curso ni en el historial).
    let legacy = r#"{
        "day": "2026-01-10",
        "enabled": true,
        "usage": { "chrome": 120, "code": 30 },
        "idle_secs": 15,
        "history": {
            "2026-01-09": { "usage": { "spotify": 60 }, "idle_secs": 5 }
        }
    }"#;
    let mut tracker: Tracker = serde_json::from_str(legacy).expect("json antiguo valido");
    // Sin `hidden_apps` en el archivo antiguo la lista queda vacía.
    assert!(tracker.hidden_apps().is_empty());
    let today = tracker.today(at(10, 12));
    assert_eq!(today.active_secs, None);
    // Sin `active_secs` el total activo se aproxima con la suma por app.
    assert_eq!(today.total_secs(), 150);
    assert_eq!(today.idle_secs, 15);
    assert_eq!(today.usage.get("chrome"), Some(&120));
    // Un archivo antiguo no trae `background`: todo su uso cuenta como primer plano.
    assert!(today.background.is_empty());
    assert_eq!(today.front_secs("chrome"), 120);
    assert_eq!(today.front_secs("code"), 30);
    let archived = tracker.summary(date(9)).expect("historial antiguo");
    assert_eq!(archived.active_secs, None);
    assert_eq!(archived.total_secs(), 60);
    assert_eq!(archived.front_secs("spotify"), 60);

    // Al primer intervalo activo se toma la suma existente como base del reloj.
    tracker.record(
        at(10, 12),
        Some("chrome"),
        &["spotify.exe".to_string()],
        10,
        0,
        DEFAULT_IDLE_THRESHOLD_SECS,
    );
    let migrated = tracker.today(at(10, 12));
    assert_eq!(migrated.active_secs, Some(160));
    assert_eq!(migrated.total_secs(), 160);
    assert_eq!(migrated.usage.get("chrome"), Some(&130));
    assert_eq!(migrated.usage.get("spotify"), Some(&10));
    assert_eq!(migrated.usage_total_secs(), 170);
    assert_eq!(migrated.background.get("spotify"), Some(&10));
    assert_eq!(migrated.front_secs("spotify"), 0);
    assert_eq!(migrated.front_secs("chrome"), 130);

    // El JSON nuevo conserva `active_secs` y el antiguo sigue cargando tras serializar.
    let json = serde_json::to_string(&tracker).expect("serializar tracker");
    let reloaded: Tracker = serde_json::from_str(&json).expect("recargar tracker");
    assert_eq!(reloaded.today(at(10, 12)).active_secs, Some(160));
    assert_eq!(reloaded.summary(date(9)).unwrap().total_secs(), 60);
    assert_eq!(
        reloaded.today(at(10, 12)).background.get("spotify"),
        Some(&10)
    );
}

#[test]
fn normalizacion_de_apps_ocultas() {
    let mut tracker = Tracker::new(date(10), true);
    tracker.set_hidden_apps(&[
        " Spotify.EXE ".to_string(),
        "spotify".to_string(),
        r"C:\Program Files\Google\Chrome.exe".to_string(),
        String::new(),
        "   ".to_string(),
        "Discord".to_string(),
    ]);
    assert_eq!(
        tracker.hidden_apps(),
        &[
            "chrome".to_string(),
            "discord".to_string(),
            "spotify".to_string()
        ]
    );
    assert_eq!(
        normalize_hidden_apps(vec![
            "B.EXE".to_string(),
            "a".to_string(),
            r"C:\x\A.exe".to_string(),
            "  ".to_string(),
        ]),
        vec!["a".to_string(), "b".to_string()]
    );
    // La lista de ocultas sobrevive a la serialización del tracker.
    let json = serde_json::to_string(&tracker).expect("serializar tracker");
    let reloaded: Tracker = serde_json::from_str(&json).expect("recargar tracker");
    assert_eq!(reloaded.hidden_apps(), tracker.hidden_apps());
}

#[test]
fn ocultar_apps_deja_de_sumar_y_filtrar_resumenes() {
    let mut tracker = Tracker::new(date(10), true);
    let bg = vec!["Spotify.exe".to_string()];
    tracker.record(at(10, 9), Some("chrome"), &bg, 10, 0, 60);
    let initial = tracker.today(at(10, 10));
    assert_eq!(initial.usage.get("chrome"), Some(&10));
    assert_eq!(initial.usage.get("spotify"), Some(&10));
    assert_eq!(initial.background.get("spotify"), Some(&10));
    assert_eq!(initial.front_secs("spotify"), 0);
    assert_eq!(initial.front_secs("chrome"), 10);
    assert_eq!(initial.total_secs(), 10);

    // Ocultar Spotify: desaparece del resumen y su tiempo (también el de fondo) deja de
    // contar en el total; el mapa de segundo plano visible queda vacío.
    tracker.set_hidden_apps(&["Spotify.exe".to_string()]);
    let filtered = tracker.today(at(10, 10));
    assert_eq!(filtered.usage.get("chrome"), Some(&10));
    assert!(!filtered.usage.contains_key("spotify"));
    assert!(filtered.background.is_empty());
    assert_eq!(filtered.top(10), vec![("chrome".to_string(), 10)]);
    assert_eq!(filtered.total_secs(), 10);
    assert_eq!(tracker.top(date(10), 10), vec![("chrome".to_string(), 10)]);

    // Con Spotify oculto como fondo, Chrome sigue sumando y Spotify no.
    tracker.record(at(10, 9), Some("chrome"), &bg, 5, 0, 60);
    let after = tracker.today(at(10, 10));
    assert_eq!(after.usage.get("chrome"), Some(&15));
    assert!(!after.usage.contains_key("spotify"));
    assert!(after.background.is_empty());
    assert_eq!(after.total_secs(), 15);

    // Ocultar también Chrome: todas las apps del intervalo están ocultas y no suma
    // nada, ni siquiera al reloj activo.
    tracker.set_hidden_apps(&["spotify".to_string(), "chrome".to_string()]);
    let empty = tracker.today(at(10, 10));
    assert!(empty.usage.is_empty());
    assert_eq!(empty.total_secs(), 0);
    assert!(tracker.top(date(10), 10).is_empty());
    tracker.record(at(10, 9), Some("Chrome.exe"), &bg, 7, 0, 60);
    let still_empty = tracker.today(at(10, 10));
    assert!(still_empty.usage.is_empty());
    assert_eq!(still_empty.total_secs(), 0);

    // Primer plano oculto (Chrome) con fondo visible (Spotify): el fondo sí suma y
    // reaparece su tiempo anterior al volver a mostrarlo.
    tracker.set_hidden_apps(&["chrome".to_string()]);
    tracker.record(at(10, 9), Some("chrome"), &bg, 6, 0, 60);
    let mixed = tracker.today(at(10, 10));
    assert!(!mixed.usage.contains_key("chrome"));
    assert!(!mixed.background.contains_key("chrome"));
    assert_eq!(mixed.usage.get("spotify"), Some(&16));
    assert_eq!(mixed.background.get("spotify"), Some(&16));
    assert_eq!(mixed.front_secs("spotify"), 0);
    assert_eq!(mixed.total_secs(), 16);

    // Volver a mostrar todo: reaparecen los datos guardados y se vuelve a sumar.
    tracker.set_hidden_apps(&[]);
    tracker.record(at(10, 9), Some("chrome"), &bg, 4, 0, 60);
    let restored = tracker.today(at(10, 10));
    assert_eq!(restored.usage.get("chrome"), Some(&19));
    assert_eq!(restored.usage.get("spotify"), Some(&20));
    assert_eq!(restored.background.get("spotify"), Some(&20));
    assert_eq!(restored.front_secs("spotify"), 0);
    assert_eq!(restored.front_secs("chrome"), 19);
    assert_eq!(restored.total_secs(), 25);
    assert_eq!(restored.usage_total_secs(), 39);
}

#[test]
fn apps_conocidas_y_totales_incluyen_ocultas_y_historial() {
    let mut tracker = Tracker::new(date(9), true);
    tracker.record(at(9, 10), Some("chrome"), &[], 30, 0, 60);
    tracker.record(at(9, 10), Some("code"), &["spotify".to_string()], 20, 0, 60);
    // Al cambiar de día se archiva el día 9 con sus datos en bruto.
    tracker.record(at(10, 10), Some("spotify"), &[], 100, 0, 60);
    tracker.record(at(10, 10), Some("discord"), &[], 10, 0, 60);
    let expected = vec![
        ("spotify".to_string(), 120),
        ("chrome".to_string(), 30),
        ("code".to_string(), 20),
        ("discord".to_string(), 10),
    ];
    assert_eq!(tracker.app_totals(), expected);
    assert_eq!(
        tracker.known_apps(),
        vec![
            "spotify".to_string(),
            "chrome".to_string(),
            "code".to_string(),
            "discord".to_string()
        ]
    );

    // Ocultar apps no las quita de known_apps/app_totals: Ajustes debe poder volver
    // a mostrarlas; sí desaparecen de los resúmenes y totales de cada día.
    tracker.set_hidden_apps(&["chrome.exe".to_string(), "SPOTIFY".to_string()]);
    assert_eq!(tracker.app_totals(), expected);
    assert_eq!(tracker.known_apps().len(), 4);
    assert_eq!(tracker.top(date(10), 10), vec![("discord".to_string(), 10)]);
    let day10 = tracker.summary(date(10)).expect("dia actual");
    assert_eq!(day10.total_secs(), 10);
    let day9 = tracker.summary(date(9)).expect("dia archivado");
    assert_eq!(day9.top(10), vec![("code".to_string(), 20)]);
    assert_eq!(day9.total_secs(), 20);
}

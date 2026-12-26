use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

const FORECAST_JSON: &str = r#"{
  "latitude": 40.4165,
  "longitude": -3.7026,
  "timezone": "Europe/Madrid",
  "current": {
    "time": "2026-12-26T12:15",
    "temperature_2m": 14.6,
    "relative_humidity_2m": 63,
    "apparent_temperature": 13.9,
    "weather_code": 2,
    "wind_speed_10m": 12.4
  },
  "daily": {
    "time": ["2026-12-26", "2026-12-27", "2026-12-28", "2026-12-29"],
    "weather_code": [2, 61, 3, 0],
    "temperature_2m_max": [16.2, 13.1, 11.8, 15.0],
    "temperature_2m_min": [6.4, 5.2, 3.9, 4.1]
  }
}"#;

fn temp_file(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-weather-{name}-{nanos}"));
    dir.join("weather.json")
}

#[test]
fn parsea_pronostico_completo() {
    let data = parse_forecast(FORECAST_JSON, "Madrid", 1000).unwrap();
    assert_eq!(data.city, "Madrid");
    assert!((data.temp_c - 14.6).abs() < 1e-9);
    assert!((data.feels_like_c - 13.9).abs() < 1e-9);
    assert!((data.humidity - 63.0).abs() < 1e-9);
    assert!((data.wind_kmh - 12.4).abs() < 1e-9);
    assert_eq!(data.code, 2);
    assert_eq!(data.fetched_at, 1000);
    assert_eq!(data.manual, None);
    assert_eq!(data.daily.len(), 4);
    assert_eq!(data.daily[0].date, "2026-12-26");
    assert_eq!(data.daily[1].code, 61);
    assert!((data.daily[2].max_c - 11.8).abs() < 1e-9);
    assert!((data.daily[3].min_c - 4.1).abs() < 1e-9);
}

#[test]
fn pronostico_tolera_campos_ausentes_y_datos_raros() {
    // Solo current con temperatura; sin humedad ni daily.
    let data = parse_forecast(r#"{"current":{"temperature_2m":"21.5"}}"#, "Piura", 7).unwrap();
    assert!((data.temp_c - 21.5).abs() < 1e-9);
    assert_eq!(data.feels_like_c, 0.0);
    assert_eq!(data.humidity, 0.0);
    assert_eq!(data.code, 0);
    assert!(data.daily.is_empty());

    // JSON sin secciones: valores neutros, sin pánico.
    let empty = parse_forecast("{}", "", 1).unwrap();
    assert_eq!(empty.temp_c, 0.0);
    assert!(!empty.temp_c.is_nan());
    assert!(empty.daily.is_empty());

    // Días con fechas vacías o temperaturas nulas se saltan o quedan a cero.
    let mixed = parse_forecast(
        r#"{"current":{"weather_code":999,"temperature_2m":null},
            "daily":{"time":["","2026-01-02"],
                     "weather_code":[1,null],
                     "temperature_2m_max":[null,"8,5"],
                     "temperature_2m_min":[]}}"#,
        "X",
        2,
    )
    .unwrap();
    assert_eq!(mixed.code, 255);
    assert_eq!(mixed.daily.len(), 1);
    assert_eq!(mixed.daily[0].date, "2026-01-02");
    assert_eq!(mixed.daily[0].code, 0);
    assert!((mixed.daily[0].max_c - 8.5).abs() < 1e-9);
    assert_eq!(mixed.daily[0].min_c, 0.0);
}

#[test]
fn pronostico_rechaza_json_invalido_y_error_de_api() {
    assert!(parse_forecast("no es json", "", 0).is_err());
    assert!(parse_forecast("[1,2,3]", "", 0).is_err());
    let err = parse_forecast(r#"{"error":true,"reason":"Latitude must be valid"}"#, "", 0)
        .expect_err("debe fallar");
    assert!(err.contains("Latitude must be valid"));
}

#[test]
fn codigos_wmo_a_condicion_y_etiqueta() {
    let casos = [
        (0, WeatherCondition::Clear, "Despejado"),
        (1, WeatherCondition::MostlyClear, "Mayormente despejado"),
        (2, WeatherCondition::MostlyClear, "Mayormente despejado"),
        (3, WeatherCondition::Cloudy, "Nublado"),
        (45, WeatherCondition::Fog, "Niebla"),
        (48, WeatherCondition::Fog, "Niebla"),
        (51, WeatherCondition::Drizzle, "Llovizna"),
        (55, WeatherCondition::Drizzle, "Llovizna"),
        (61, WeatherCondition::Rain, "Lluvia"),
        (66, WeatherCondition::Rain, "Lluvia"),
        (71, WeatherCondition::Snow, "Nieve"),
        (77, WeatherCondition::Snow, "Nieve"),
        (80, WeatherCondition::Showers, "Chubascos"),
        (82, WeatherCondition::Showers, "Chubascos"),
        (85, WeatherCondition::Snow, "Nieve"),
        (95, WeatherCondition::Thunderstorm, "Tormenta"),
        (99, WeatherCondition::Thunderstorm, "Tormenta"),
        (250, WeatherCondition::Unknown, "Desconocido"),
    ];
    for (code, condition, label) in casos {
        assert_eq!(condition_from_code(code), condition, "código {code}");
        assert_eq!(WeatherCondition::from_code(code), condition);
        assert_eq!(condition.label(), label, "código {code}");
        assert!(
            condition.key().starts_with("extras.weather.cond."),
            "clave de {condition:?}"
        );
    }
    assert_ne!(WeatherCondition::Clear.key(), WeatherCondition::Rain.key());
}

#[test]
fn geocoding_parsea_primera_coincidencia() {
    let json = r#"{"results":[{"name":"Piura","latitude":-5.1945,"longitude":-80.6328,"country":"Perú"}],"generationtime_ms":0.5}"#;
    let loc = parse_geocoding(json).unwrap();
    assert_eq!(loc.name, "Piura");
    assert!((loc.latitude + 5.1945).abs() < 1e-9);
    assert!((loc.longitude + 80.6328).abs() < 1e-9);

    assert!(parse_geocoding(r#"{"results":[]}"#).is_err());
    assert!(parse_geocoding("{}").is_err());
    assert!(parse_geocoding("roto").is_err());
    assert!(parse_geocoding(r#"{"results":[{"name":"X"}]}"#).is_err());
}

#[test]
fn ipwho_e_ipapi_parsean_y_toleran_fallos() {
    let who = parse_ipwho(
        r#"{"ip":"190.1.2.3","success":true,"city":"Piura","latitude":-5.19,"longitude":-80.63}"#,
    )
    .unwrap();
    assert_eq!(who.name, "Piura");
    assert!((who.latitude + 5.19).abs() < 1e-9);
    assert!(parse_ipwho(r#"{"success":false,"message":"invalid"}"#).is_none());
    assert!(parse_ipwho(r#"{"success":true,"city":"X"}"#).is_none());
    assert!(parse_ipwho("no json").is_none());

    let api = parse_ipapi(r#"{"city":"Lima","latitude":"-12.05","longitude":-77.04}"#).unwrap();
    assert_eq!(api.name, "Lima");
    assert!((api.latitude + 12.05).abs() < 1e-9);
    assert!(parse_ipapi(r#"{"error":true}"#).is_none());
    assert!(parse_ipapi(r#"{"city":"Nada"}"#).is_none());
    assert!(parse_ipapi("[]").is_none());
}

#[test]
fn cache_se_guarda_carga_y_caduca() {
    let path = temp_file("cache");
    assert!(load_cache(&path).is_none());
    let data = parse_forecast(FORECAST_JSON, "Madrid", 10_000).unwrap();
    assert!(save_cache(&path, &data));
    let loaded = load_cache(&path).unwrap();
    assert_eq!(loaded, data);
    // Frescura: < 15 min.
    assert_eq!(REFRESH_INTERVAL, Duration::from_secs(900));
    assert!(cache_is_fresh(&loaded, 10_000));
    assert!(cache_is_fresh(&loaded, 10_000 + 899));
    assert!(!cache_is_fresh(&loaded, 10_000 + 900));
    assert_eq!(cache_age_minutes(&loaded, 10_000 + 1_799), 29);
    assert_eq!(cache_age_minutes(&loaded, 10_000 - 50), 0);
    assert!(!cache_is_fresh(&loaded, 10_000 - 50));

    // Caché corrupta o sin fetched_at se descarta.
    std::fs::write(&path, "{ roto").unwrap();
    assert!(load_cache(&path).is_none());
    std::fs::write(&path, r#"{"city":"X","temp_c":1.0,"fetched_at":0}"#).unwrap();
    assert!(load_cache(&path).is_none());
    std::fs::write(&path, r#"{"city":"X","temp_c":1.0,"fetched_at":50}"#).unwrap();
    let minimal = load_cache(&path).unwrap();
    assert_eq!(minimal.city, "X");
    assert_eq!(minimal.daily.len(), 0);
}

#[test]
fn formatos_de_temperatura_viento_humedad_y_dia() {
    use crate::panel::{forecast_day_label, format_humidity, format_temp, format_wind};
    assert_eq!(format_temp(22.6), "23°");
    assert_eq!(format_temp(-3.4), "-3°");
    assert_eq!(format_temp(f64::NAN), "--°");
    assert_eq!(format_humidity(62.5), "63%");
    assert_eq!(format_humidity(150.0), "100%");
    assert_eq!(format_humidity(f64::INFINITY), "--%");
    assert_eq!(format_wind(12.4), "12 km/h");
    assert_eq!(format_wind(f64::NAN), "-- km/h");
    assert_eq!(forecast_day_label("2026-12-26", 0), "Hoy");
    // 2026-12-28 es lunes (date.weekday.0 existe en los locales).
    let lunes = forecast_day_label("2026-12-28", 1);
    assert_eq!(lunes, dux_core::i18n::t("date.weekday.0"));
    assert_eq!(forecast_day_label("fecha-invalida", 2), "—");
}

/// Prueba real contra Open-Meteo: `cargo test -p dux-utilities -- --ignored clima_real`.
#[test]
#[ignore = "consulta la red real (Open-Meteo / geocoding / IP)"]
fn clima_real_open_meteo() {
    let manual = load_weather("Madrid").expect("clima real de Madrid");
    eprintln!(
        "clima manual: {} {:.1} °C código {} ({}) días {}",
        manual.city,
        manual.temp_c,
        manual.code,
        WeatherCondition::from_code(manual.code).label(),
        manual.daily.len()
    );
    assert!(!manual.city.is_empty());
    assert_eq!(manual.manual, Some(true));
    assert!(!manual.daily.is_empty());

    let auto = load_weather("").expect("clima real por IP");
    eprintln!(
        "clima auto: {} {:.1} °C código {} ({})",
        auto.city,
        auto.temp_c,
        auto.code,
        WeatherCondition::from_code(auto.code).label()
    );
    assert_eq!(auto.manual, Some(false));
}

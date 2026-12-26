//! Clima sin clave con Open-Meteo: ubicación por IP o ciudad, pronóstico y caché en disco.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Tiempo que una caché se considera fresca antes de volver a consultar la red.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// Igual que [`REFRESH_INTERVAL`] en segundos Unix.
pub const REFRESH_INTERVAL_SECS: i64 = 15 * 60;

/// Tiempo máximo de una petición HTTP para no dejar el hilo de descarga colgado.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const USER_AGENT: &str = "DUX/1.0";
const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";
const GEOCODING_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const IPWHO_URL: &str = "https://ipwho.is/";
const IPAPI_URL: &str = "https://ipapi.co/json/";

/// Ubicación resuelta para consultar el pronóstico.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoLocation {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// Pronóstico diario resumido.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyForecast {
    /// Fecha local `YYYY-MM-DD`.
    pub date: String,
    pub code: u8,
    pub max_c: f64,
    pub min_c: f64,
}

/// Datos del clima actual y de los próximos días; es también el formato de la caché.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherData {
    pub city: String,
    pub temp_c: f64,
    pub feels_like_c: f64,
    pub humidity: f64,
    pub wind_kmh: f64,
    pub code: u8,
    pub daily: Vec<DailyForecast>,
    /// Marca de tiempo Unix (segundos) de la descarga.
    pub fetched_at: i64,
    /// `Some(true)` si se pidió con una ciudad manual; `Some(false)` si fue automática.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual: Option<bool>,
}

/// Estado del cielo derivado del código WMO.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeatherCondition {
    Clear,
    MostlyClear,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Showers,
    Snow,
    Thunderstorm,
    Unknown,
}

impl WeatherCondition {
    /// Clasifica un código WMO de Open-Meteo; los desconocidos caen a `Unknown`.
    pub const fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Clear,
            1 | 2 => Self::MostlyClear,
            3 => Self::Cloudy,
            45 | 48 => Self::Fog,
            51 | 53 | 55 | 56 | 57 => Self::Drizzle,
            61 | 63 | 65 | 66 | 67 => Self::Rain,
            80..=82 => Self::Showers,
            71 | 73 | 75 | 77 | 85 | 86 => Self::Snow,
            95 | 96 | 99 => Self::Thunderstorm,
            _ => Self::Unknown,
        }
    }

    /// Clave i18n de la condición.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Clear => "extras.weather.cond.clear",
            Self::MostlyClear => "extras.weather.cond.partly",
            Self::Cloudy => "extras.weather.cond.cloudy",
            Self::Fog => "extras.weather.cond.fog",
            Self::Drizzle => "extras.weather.cond.drizzle",
            Self::Rain => "extras.weather.cond.rain",
            Self::Showers => "extras.weather.cond.showers",
            Self::Snow => "extras.weather.cond.snow",
            Self::Thunderstorm => "extras.weather.cond.storm",
            Self::Unknown => "extras.weather.cond.unknown",
        }
    }

    /// Etiqueta traducida con respaldo en español.
    pub fn label(self) -> String {
        let fallback = match self {
            Self::Clear => "Despejado",
            Self::MostlyClear => "Mayormente despejado",
            Self::Cloudy => "Nublado",
            Self::Fog => "Niebla",
            Self::Drizzle => "Llovizna",
            Self::Rain => "Lluvia",
            Self::Showers => "Chubascos",
            Self::Snow => "Nieve",
            Self::Thunderstorm => "Tormenta",
            Self::Unknown => "Desconocido",
        };
        crate::tr(self.key(), fallback)
    }
}

/// Clasifica un código WMO.
pub fn condition_from_code(code: u8) -> WeatherCondition {
    WeatherCondition::from_code(code)
}

/// Segundos Unix actuales.
pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

fn get_json(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|error| format!("sin conexión: {error}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("el servidor respondió HTTP {status}"));
    }
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .read_to_string(&mut body)
        .map_err(|error| format!("respuesta incompleta: {error}"))?;
    Ok(body)
}

/// Codifica un parámetro de consulta UTF-8 (`%XX` para todo lo que no sea unreserved).
fn encode_query(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn json_f64(value: &Value, key: &str) -> Option<f64> {
    match value.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}

fn valid_coords(latitude: f64, longitude: f64) -> bool {
    latitude.is_finite()
        && longitude.is_finite()
        && (-90.0..=90.0).contains(&latitude)
        && (-180.0..=180.0).contains(&longitude)
}

fn code_from_f64(value: f64) -> u8 {
    if value.is_finite() {
        value.round().clamp(0.0, 255.0) as u8
    } else {
        0
    }
}

/// Parsea la respuesta de Open-Meteo; los campos ausentes toman valores neutros.
pub fn parse_forecast(json: &str, city: &str, fetched_at: i64) -> Result<WeatherData, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| format!("JSON inválido: {error}"))?;
    if !root.is_object() {
        return Err("respuesta del clima inválida".into());
    }
    if root.get("error").and_then(Value::as_bool) == Some(true) {
        let reason = root
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("error desconocido");
        return Err(format!("Open-Meteo: {reason}"));
    }
    let current = root.get("current").unwrap_or(&Value::Null);
    let daily = root.get("daily").unwrap_or(&Value::Null);
    let times = daily.get("time").and_then(Value::as_array);
    let codes = daily.get("weather_code").and_then(Value::as_array);
    let maxs = daily.get("temperature_2m_max").and_then(Value::as_array);
    let mins = daily.get("temperature_2m_min").and_then(Value::as_array);
    let mut days = Vec::new();
    if let Some(times) = times {
        for (index, time) in times.iter().enumerate() {
            let date = time.as_str().unwrap_or("").trim();
            if date.is_empty() {
                continue;
            }
            let element = |list: Option<&Vec<Value>>| -> f64 {
                list.and_then(|values| values.get(index))
                    .map(|value| match value {
                        Value::Number(number) => number.as_f64().unwrap_or(0.0),
                        Value::String(text) => text.trim().replace(',', ".").parse().unwrap_or(0.0),
                        _ => 0.0,
                    })
                    .unwrap_or(0.0)
            };
            let code_value = codes
                .and_then(|values| values.get(index))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            days.push(DailyForecast {
                date: date.to_string(),
                code: code_from_f64(code_value),
                max_c: element(maxs),
                min_c: element(mins),
            });
            if days.len() >= 8 {
                break;
            }
        }
    }
    Ok(WeatherData {
        city: city.trim().to_string(),
        temp_c: json_f64(current, "temperature_2m").unwrap_or(0.0),
        feels_like_c: json_f64(current, "apparent_temperature").unwrap_or(0.0),
        humidity: json_f64(current, "relative_humidity_2m").unwrap_or(0.0),
        wind_kmh: json_f64(current, "wind_speed_10m").unwrap_or(0.0),
        code: code_from_f64(json_f64(current, "weather_code").unwrap_or(0.0)),
        daily: days,
        fetched_at,
        manual: None,
    })
}

/// Parsea la respuesta del geocoding de Open-Meteo (`results[0]`).
pub fn parse_geocoding(json: &str) -> Result<GeoLocation, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| format!("JSON inválido: {error}"))?;
    let first = root
        .get("results")
        .and_then(Value::as_array)
        .and_then(|results| results.first())
        .ok_or_else(|| "ciudad no encontrada".to_string())?;
    let latitude =
        json_f64(first, "latitude").ok_or_else(|| "ciudad sin coordenadas".to_string())?;
    let longitude =
        json_f64(first, "longitude").ok_or_else(|| "ciudad sin coordenadas".to_string())?;
    if !valid_coords(latitude, longitude) {
        return Err("coordenadas de ciudad inválidas".into());
    }
    let name = first
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Ok(GeoLocation {
        name,
        latitude,
        longitude,
    })
}

/// Parsea la respuesta de `ipwho.is`.
pub fn parse_ipwho(json: &str) -> Option<GeoLocation> {
    let root: Value = serde_json::from_str(json).ok()?;
    if root.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let latitude = json_f64(&root, "latitude")?;
    let longitude = json_f64(&root, "longitude")?;
    if !valid_coords(latitude, longitude) {
        return None;
    }
    let name = root
        .get("city")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Some(GeoLocation {
        name,
        latitude,
        longitude,
    })
}

/// Parsea la respuesta de `ipapi.co`.
pub fn parse_ipapi(json: &str) -> Option<GeoLocation> {
    let root: Value = serde_json::from_str(json).ok()?;
    if root.get("error").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let latitude = json_f64(&root, "latitude")?;
    let longitude = json_f64(&root, "longitude")?;
    if !valid_coords(latitude, longitude) {
        return None;
    }
    let name = root
        .get("city")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Some(GeoLocation {
        name,
        latitude,
        longitude,
    })
}

fn fetch_ip_location_with(agent: &ureq::Agent) -> Result<GeoLocation, String> {
    let first_error = match get_json(agent, IPWHO_URL) {
        Ok(body) => match parse_ipwho(&body) {
            Some(location) => return Ok(location),
            None => "ipwho.is sin ubicación".to_string(),
        },
        Err(error) => error,
    };
    match get_json(agent, IPAPI_URL) {
        Ok(body) => match parse_ipapi(&body) {
            Some(location) => Ok(location),
            None => Err(format!("{first_error}; ipapi.co sin ubicación")),
        },
        Err(error) => Err(format!("{first_error}; {error}")),
    }
}

fn geocode_city_with(agent: &ureq::Agent, city: &str) -> Result<GeoLocation, String> {
    let city = city.trim();
    if city.is_empty() {
        return Err("ciudad vacía".into());
    }
    let url = format!(
        "{GEOCODING_URL}?name={}&count=1&language=es&format=json",
        encode_query(city)
    );
    let body = get_json(agent, &url)?;
    let mut location = parse_geocoding(&body)?;
    if location.name.is_empty() {
        location.name = city.to_string();
    }
    Ok(location)
}

fn fetch_forecast_with(
    agent: &ureq::Agent,
    latitude: f64,
    longitude: f64,
) -> Result<String, String> {
    if !valid_coords(latitude, longitude) {
        return Err("coordenadas inválidas".into());
    }
    let url = format!(
        "{FORECAST_URL}?latitude={latitude:.4}&longitude={longitude:.4}\
         &current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=4"
    );
    get_json(agent, &url)
}

/// Ubica al usuario por IP (ipwho.is y, si falla, ipapi.co).
pub fn fetch_ip_location() -> Result<GeoLocation, String> {
    let agent = http_agent();
    fetch_ip_location_with(&agent)
}

/// Geocodifica una ciudad con el geocoding de Open-Meteo.
pub fn geocode_city(city: &str) -> Result<GeoLocation, String> {
    let agent = http_agent();
    geocode_city_with(&agent, city)
}

/// Descarga el pronóstico actual y de 4 días para unas coordenadas (ciudad vacía).
pub fn fetch_forecast(latitude: f64, longitude: f64) -> Result<WeatherData, String> {
    let agent = http_agent();
    let body = fetch_forecast_with(&agent, latitude, longitude)?;
    parse_forecast(&body, "", now_unix())
}

/// Descarga el clima completo: ciudad indicada (geocoding) o ubicación automática por IP.
pub fn load_weather(city: &str) -> Result<WeatherData, String> {
    let agent = http_agent();
    let city = city.trim();
    let location = if city.is_empty() {
        fetch_ip_location_with(&agent)?
    } else {
        geocode_city_with(&agent, city)?
    };
    let body = fetch_forecast_with(&agent, location.latitude, location.longitude)?;
    let mut data = parse_forecast(&body, &location.name, now_unix())?;
    data.manual = Some(!city.is_empty());
    if data.city.is_empty() {
        data.city = location.name;
    }
    Ok(data)
}

/// Lee la caché del clima; devuelve `None` si no existe o está corrupta.
pub fn load_cache(path: &Path) -> Option<WeatherData> {
    let text = fs::read_to_string(path).ok()?;
    let data: WeatherData = serde_json::from_str(&text).ok()?;
    if data.fetched_at <= 0
        || !data.temp_c.is_finite()
        || !data.feels_like_c.is_finite()
        || !data.humidity.is_finite()
        || !data.wind_kmh.is_finite()
    {
        return None;
    }
    Some(data)
}

/// Guarda la caché del clima de forma atómica; devuelve si se escribió.
pub fn save_cache(path: &Path, data: &WeatherData) -> bool {
    let Ok(body) = serde_json::to_string_pretty(data) else {
        return false;
    };
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp_name);
    if fs::write(&tmp, body.as_bytes()).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Indica si la caché tiene menos de [`REFRESH_INTERVAL`] de antigüedad.
pub fn cache_is_fresh(data: &WeatherData, now_unix: i64) -> bool {
    // Una marca futura (reloj movido hacia atrás o caché corrupta) no se considera fresca.
    now_unix >= data.fetched_at && now_unix - data.fetched_at < REFRESH_INTERVAL_SECS
}

/// Minutos transcurridos desde la descarga (cero si el reloj va hacia atrás).
pub fn cache_age_minutes(data: &WeatherData, now_unix: i64) -> i64 {
    now_unix.saturating_sub(data.fetched_at).max(0) / 60
}

#[cfg(test)]
#[path = "../tests/unit/weather_tests.rs"]
mod tests;

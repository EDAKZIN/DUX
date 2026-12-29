//! Conversor de monedas con tipos de cambio gratuitos (open.er-api.com) y caché en disco.
//!
//! - Fuente: `GET https://open.er-api.com/v6/latest/USD` (sin clave). `rates` indica cuántas
//!   unidades de cada moneda equivalen a un dólar; la conversión es
//!   `importe * tasa(destino) / tasa(origen)`, válida para cualquier par.
//! - Caché: `<data_dir>/currency_rates.json` con `{ fetched_at_unix, rates }`, escrita de forma
//!   atómica con `dux_core::storage`. Vigencia 12 h. Si la red falla y hay una caché vieja, se
//!   usa igualmente y se avisa en el resultado; si no hay nada, error legible.
//! - Red: `ureq` con 8 s de tiempo máximo y agente propio (`DUX/<versión>`).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dux_contracts::result::{ResultView, StatItem, StatsView};
use dux_contracts::tool::{
    Choice, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::{language, t, translate};
use dux_core::logging;
use dux_core::paths::Paths;
use dux_core::storage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// URL pública de los tipos de cambio (base USD).
pub(crate) const API_URL: &str = "https://open.er-api.com/v6/latest/USD";
/// Nombre del archivo de caché dentro de `<data_dir>`.
pub(crate) const CACHE_FILE: &str = "currency_rates.json";
/// Vigencia de la caché en segundos (12 horas).
pub(crate) const CACHE_TTL_SECS: u64 = 12 * 60 * 60;
const USER_AGENT: &str = concat!("DUX/", env!("CARGO_PKG_VERSION"));
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_RESPONSE_BYTES: usize = 512 * 1024;

const COIN_CHOICES: &[Choice] = &[
    Choice {
        value: "usd",
        label_key: "tools.calc.currency.opt.usd",
    },
    Choice {
        value: "eur",
        label_key: "tools.calc.currency.opt.eur",
    },
    Choice {
        value: "gbp",
        label_key: "tools.calc.currency.opt.gbp",
    },
    Choice {
        value: "jpy",
        label_key: "tools.calc.currency.opt.jpy",
    },
    Choice {
        value: "cny",
        label_key: "tools.calc.currency.opt.cny",
    },
    Choice {
        value: "cad",
        label_key: "tools.calc.currency.opt.cad",
    },
    Choice {
        value: "aud",
        label_key: "tools.calc.currency.opt.aud",
    },
    Choice {
        value: "chf",
        label_key: "tools.calc.currency.opt.chf",
    },
    Choice {
        value: "mxn",
        label_key: "tools.calc.currency.opt.mxn",
    },
    Choice {
        value: "brl",
        label_key: "tools.calc.currency.opt.brl",
    },
    Choice {
        value: "ars",
        label_key: "tools.calc.currency.opt.ars",
    },
    Choice {
        value: "cop",
        label_key: "tools.calc.currency.opt.cop",
    },
    Choice {
        value: "clp",
        label_key: "tools.calc.currency.opt.clp",
    },
    Choice {
        value: "pen",
        label_key: "tools.calc.currency.opt.pen",
    },
    Choice {
        value: "inr",
        label_key: "tools.calc.currency.opt.inr",
    },
    Choice {
        value: "krw",
        label_key: "tools.calc.currency.opt.krw",
    },
    Choice {
        value: "sek",
        label_key: "tools.calc.currency.opt.sek",
    },
    Choice {
        value: "nok",
        label_key: "tools.calc.currency.opt.nok",
    },
    Choice {
        value: "dkk",
        label_key: "tools.calc.currency.opt.dkk",
    },
    Choice {
        value: "pln",
        label_key: "tools.calc.currency.opt.pln",
    },
    Choice {
        value: "try",
        label_key: "tools.calc.currency.opt.try",
    },
    Choice {
        value: "zar",
        label_key: "tools.calc.currency.opt.zar",
    },
    Choice {
        value: "sgd",
        label_key: "tools.calc.currency.opt.sgd",
    },
    Choice {
        value: "hkd",
        label_key: "tools.calc.currency.opt.hkd",
    },
    Choice {
        value: "nzd",
        label_key: "tools.calc.currency.opt.nzd",
    },
];

/// Caché persistida en disco: momento de la consulta y tasas respecto a USD.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct RatesCache {
    pub fetched_at_unix: u64,
    pub rates: BTreeMap<String, f64>,
}

/// Ruta por defecto de la caché: `<data_dir>/currency_rates.json`.
pub(crate) fn default_cache_path() -> PathBuf {
    Paths::from_env().data_dir().join(CACHE_FILE)
}

pub(crate) fn current_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Agente HTTP propio con tiempos máximos y sin tratar los códigos HTTP como error de red.
fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .timeout_connect(Some(REQUEST_TIMEOUT))
        .timeout_recv_response(Some(REQUEST_TIMEOUT))
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// Interpreta la respuesta de open.er-api.com; exige tipos numéricos y positivos.
pub(crate) fn parse_rates(json: &str) -> Result<BTreeMap<String, f64>, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| format!("respuesta no válida: {error}"))?;
    if let Some(result) = root.get("result").and_then(Value::as_str)
        && result != "success"
    {
        return match root.get("error-type").and_then(Value::as_str) {
            Some(kind) => Err(format!("la API respondió '{result}' ({kind})")),
            None => Err(format!("la API respondió '{result}'")),
        };
    }
    let table = root
        .get("rates")
        .and_then(Value::as_object)
        .ok_or_else(|| "la respuesta no incluye tipos de cambio".to_string())?;
    let mut rates = BTreeMap::new();
    for (code, value) in table {
        let rate = value
            .as_f64()
            .ok_or_else(|| format!("tipo de cambio no numérico para {code}"))?;
        if !rate.is_finite() || rate <= 0.0 {
            return Err(format!("tipo de cambio no válido para {code}: {rate}"));
        }
        let code = code.trim().to_ascii_uppercase();
        if !code.is_empty() {
            rates.insert(code, rate);
        }
    }
    if rates.is_empty() {
        return Err("la respuesta no incluye tipos de cambio".to_string());
    }
    Ok(rates)
}

/// Consulta la API y devuelve la caché lista para guardar; el error es solo para el log.
pub(crate) fn fetch_rates(url: &str, agent: &ureq::Agent, now: u64) -> Result<RatesCache, String> {
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|error| format!("no se pudo conectar: {error}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("la API respondió {status}"));
    }
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .take((MAX_RESPONSE_BYTES + 1) as u64)
        .read_to_string(&mut body)
        .map_err(|error| format!("se cortó la respuesta: {error}"))?;
    if body.len() > MAX_RESPONSE_BYTES {
        return Err("la respuesta es demasiado grande".to_string());
    }
    let rates = parse_rates(&body)?;
    Ok(RatesCache {
        fetched_at_unix: now,
        rates,
    })
}

/// Carga la caché si existe y es válida; cualquier problema se trata como "sin caché".
pub(crate) fn load_cache(path: &Path) -> Option<RatesCache> {
    let cache: RatesCache = storage::load(path).ok().flatten()?;
    if cache.rates.is_empty()
        || cache
            .rates
            .values()
            .any(|rate| !rate.is_finite() || *rate <= 0.0)
    {
        return None;
    }
    Some(cache)
}

/// Verdadero si la caché tiene menos de 12 horas respecto a `now`.
pub(crate) fn cache_is_fresh(cache: &RatesCache, now: u64) -> bool {
    now.saturating_sub(cache.fetched_at_unix) < CACHE_TTL_SECS
}

/// Convierte un importe entre dos monedas usando tasas respecto a USD.
pub(crate) fn convert(
    amount: f64,
    from: &str,
    to: &str,
    rates: &BTreeMap<String, f64>,
) -> Result<f64, ToolError> {
    if from == to {
        return Ok(amount);
    }
    let rate_of = |code: &str| -> Result<f64, ToolError> {
        match rates.get(code) {
            Some(rate) if rate.is_finite() && *rate > 0.0 => Ok(*rate),
            _ => Err(rate_error()),
        }
    };
    let result = amount * rate_of(to)? / rate_of(from)?;
    if !result.is_finite() {
        return Err(rate_error());
    }
    Ok(result)
}

fn rate_error() -> ToolError {
    ToolError::failed(t("tools.calc.currency.error.rate"))
}

fn parse_amount(raw: &str) -> Result<f64, ToolError> {
    let normalized = raw.trim().replace(',', ".");
    let value = normalized
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| ToolError::invalid("el importe no es un número válido"))?;
    if value < 0.0 {
        return Err(ToolError::invalid("el importe no puede ser negativo"));
    }
    Ok(value)
}

/// Valida la moneda elegida y la devuelve como código ISO en mayúsculas.
fn coin_code(raw: &str, default: &str) -> Result<String, ToolError> {
    let trimmed = raw.trim();
    let value = if trimmed.is_empty() { default } else { trimmed };
    let lower = value.to_ascii_lowercase();
    if !COIN_CHOICES.iter().any(|choice| choice.value == lower) {
        return Err(ToolError::invalid(format!("moneda no válida: '{value}'")));
    }
    Ok(lower.to_ascii_uppercase())
}

/// Agrupa un entero de tres en tres con el separador indicado.
fn group_thousands(value: u128, sep: char) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

/// Número decimal con separadores de miles y coma o punto según el idioma (`es`/`en`).
pub(crate) fn format_decimal(value: f64, decimals: usize, language: &str) -> String {
    let english = language == "en";
    let (group_sep, decimal_sep) = if english { (',', '.') } else { ('.', ',') };
    if !value.is_finite() {
        return format!("0{decimal_sep}{}", "0".repeat(decimals));
    }
    let negative = value < 0.0;
    let absolute = value.abs();
    if absolute >= 1e15 {
        let text = format!("{absolute:.decimals$}");
        return if negative { format!("-{text}") } else { text };
    }
    let factor = 10u128.pow(decimals as u32);
    let scaled = (absolute * factor as f64 + 1e-9).round() as u128;
    let whole = scaled / factor;
    let fraction = scaled % factor;
    let mut text = group_thousands(whole, group_sep);
    if decimals > 0 {
        text.push(decimal_sep);
        text.push_str(&format!("{fraction:0width$}", width = decimals));
    }
    if negative && scaled > 0 {
        text.insert(0, '-');
    }
    text
}

/// Importe con dos decimales (`92,15` en español, `92.15` en inglés).
pub(crate) fn format_money(value: f64, language: &str) -> String {
    format_decimal(value, 2, language)
}

/// Fecha local `dd/mm/aaaa` para un instante Unix.
pub(crate) fn format_date(unix: u64) -> String {
    chrono::DateTime::from_timestamp(unix as i64, 0)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%d/%m/%Y")
                .to_string()
        })
        .unwrap_or_default()
}

fn tr(language: &str, key: &str) -> String {
    translate(language, key)
}

struct CalcCurrency {
    api_url: String,
    cache_path: PathBuf,
}

impl CalcCurrency {
    fn new() -> Self {
        Self {
            api_url: API_URL.to_string(),
            cache_path: default_cache_path(),
        }
    }

    /// Instancia con API y caché propias (pruebas contra un servidor local).
    #[cfg(test)]
    fn with_api(api_url: impl Into<String>, cache_path: PathBuf) -> Self {
        Self {
            api_url: api_url.into(),
            cache_path,
        }
    }

    /// Obtiene tasas: caché fresca, red (guardando caché) o caché vieja si la red falla.
    /// El booleano indica si se usó una caché vieja sin conexión.
    fn resolve_rates(
        &self,
        ctx: &dyn ToolRunContext,
        now: u64,
        language: &str,
    ) -> Result<(RatesCache, bool), ToolError> {
        let cached = load_cache(&self.cache_path);
        if let Some(cache) = &cached
            && cache_is_fresh(cache, now)
        {
            return Ok((cache.clone(), false));
        }
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let agent = http_agent();
        match fetch_rates(&self.api_url, &agent, now) {
            Ok(cache) => {
                if let Err(error) = storage::save(&self.cache_path, &cache) {
                    logging::warn(&format!(
                        "calc.currency: no se pudo guardar la caché: {error}"
                    ));
                }
                Ok((cache, false))
            }
            Err(detail) => {
                logging::warn(&format!(
                    "calc.currency: no se pudo consultar el tipo de cambio: {detail}"
                ));
                match cached {
                    Some(cache) => Ok((cache, true)),
                    None => Err(ToolError::failed(tr(
                        language,
                        "tools.calc.currency.error.network",
                    ))),
                }
            }
        }
    }

    fn run_at(
        &self,
        input: &ToolInput,
        ctx: &dyn ToolRunContext,
        now: u64,
        language: &str,
    ) -> Result<ToolOutput, ToolError> {
        let amount_raw = input.text("amount").trim();
        if amount_raw.is_empty() {
            return Err(ToolError::invalid("indica un importe"));
        }
        let amount = parse_amount(amount_raw)?;
        let from = coin_code(input.text("from"), "usd")?;
        let to = coin_code(input.text("to"), "eur")?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let (result, rate, updated_at, offline) = if from == to {
            (amount, 1.0, now, false)
        } else {
            let (cache, stale) = self.resolve_rates(ctx, now, language)?;
            let result = convert(amount, &from, &to, &cache.rates)?;
            let rate = cache.rates[&to] / cache.rates[&from];
            (result, rate, cache.fetched_at_unix, stale)
        };
        let amount_text = format_money(amount, language);
        let result_text = format_money(result, language);
        let rate_text = if from == to {
            "1".to_string()
        } else {
            format_decimal(rate, 4, language)
        };
        let main = format!("{amount_text} {from} = {result_text} {to}");
        let rate_line = format!("1 {from} = {rate_text} {to}");
        let offline_suffix = if offline {
            format!(" ({})", tr(language, "tools.calc.currency.out.offline"))
        } else {
            String::new()
        };
        let updated_value = format!("{}{offline_suffix}", format_date(updated_at));
        let text_out = format!(
            "{main}\n{}: {rate_line} · {}: {updated_value}",
            tr(language, "tools.calc.currency.out.rate"),
            tr(language, "tools.calc.currency.out.updated"),
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(
                    tr(language, "tools.calc.out.result"),
                    format!("{result_text} {to}"),
                )
                .detail(main)
                .hero(),
                StatItem::new(tr(language, "tools.calc.currency.out.rate"), rate_line),
                StatItem::new(
                    tr(language, "tools.calc.currency.out.updated"),
                    updated_value,
                ),
            ],
        });
        Ok(ToolOutput::text(&text_out).with_view(view))
    }
}

impl Tool for CalcCurrency {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.currency",
            name_key: "tools.calc.currency.title",
            description_key: "tools.calc.currency.description",
            categories: super::CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "amount",
                        FieldKind::Number,
                        "tools.calc.currency.field.amount",
                    )
                    .required()
                    .default_value("1")
                    .placeholder("tools.calc.currency.field.amount.placeholder")
                    .hint("tools.calc.currency.field.amount.hint"),
                    ToolField::new(
                        "from",
                        FieldKind::Choice(COIN_CHOICES),
                        "tools.calc.currency.field.from",
                    )
                    .default_value("usd"),
                    ToolField::new(
                        "to",
                        FieldKind::Choice(COIN_CHOICES),
                        "tools.calc.currency.field.to",
                    )
                    .default_value("eur"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Instant,
        }
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        self.run_at(input, ctx, current_unix(), language())
    }
}

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(CalcCurrency::new())]
}

#[cfg(test)]
#[path = "../../tests/unit/calc_currency_tests.rs"]
mod tests;

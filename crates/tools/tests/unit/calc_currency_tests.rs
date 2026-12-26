use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use dux_contracts::result::{ResultView, StatsView};
use dux_contracts::tool::Category;

use super::*;
use crate::SimpleContext;
use crate::temp_dir;

const RATES: &str =
    r#"{"result":"success","base_code":"USD","rates":{"USD":1,"EUR":0.5,"JPY":150,"GBP":0.8}}"#;

/// Servidor HTTP mínimo en loopback: responde siempre lo mismo y cuenta las peticiones.
struct MockApi {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockApi {
    fn start(status: u16, body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("puerto libre");
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let accept_hits = Arc::clone(&hits);
        let accept_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !accept_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        accept_hits.fetch_add(1, Ordering::SeqCst);
                        let _ = serve_response(&mut stream, status, body);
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
            hits,
            stop,
            handle: Some(handle),
        }
    }

    fn url(&self) -> String {
        format!("http://{}/v6/latest/USD", self.addr)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

impl Drop for MockApi {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_response(stream: &mut TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut head = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        head.extend_from_slice(&buffer[..read]);
        if head.windows(4).any(|window| window == b"\r\n\r\n") || head.len() > 64 * 1024 {
            break;
        }
    }
    let reason = if status == 200 { "OK" } else { "Error" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

/// URL de loopback con el puerto libre (conexión rechazada de inmediato).
fn closed_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{addr}/v6/latest/USD")
}

fn fresh_cache(fetched_at: u64) -> RatesCache {
    RatesCache {
        fetched_at_unix: fetched_at,
        rates: parse_rates(RATES).unwrap(),
    }
}

fn save_cache(path: &Path, cache: &RatesCache) {
    storage::save(path, cache).unwrap();
}

fn run_at(
    tool: &CalcCurrency,
    input: &ToolInput,
    now: u64,
    lang: &str,
) -> Result<ToolOutput, ToolError> {
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run_at(input, &ctx, now, lang)
}

fn input(amount: &str, from: &str, to: &str) -> ToolInput {
    ToolInput::new()
        .with("amount", amount)
        .with("from", from)
        .with("to", to)
}

fn es(key: &str) -> String {
    translate("es", key)
}

#[test]
fn catalogo_y_claves() {
    let tools = tools();
    assert_eq!(tools.len(), 1);
    let descriptor = tools[0].descriptor();
    assert_eq!(descriptor.id, "calc.currency");
    assert_eq!(descriptor.categories, &[Category::Calc]);
    assert_eq!(descriptor.run_mode, RunMode::Instant);
    assert!(!descriptor.custom_view);
    assert_eq!(descriptor.name_key, "tools.calc.currency.title".to_string());
    assert_eq!(
        descriptor.description_key,
        "tools.calc.currency.description".to_string()
    );
    assert_eq!(descriptor.fields.len(), 3);
    let amount = &descriptor.fields[0];
    assert_eq!(amount.key, "amount");
    assert!(amount.required);
    assert_eq!(amount.default, Some("1"));
    assert!(matches!(amount.kind, FieldKind::Number));
    let from = &descriptor.fields[1];
    assert_eq!(from.key, "from");
    assert_eq!(from.default, Some("usd"));
    let to = &descriptor.fields[2];
    assert_eq!(to.key, "to");
    assert_eq!(to.default, Some("eur"));
    for field in &descriptor.fields[1..] {
        let FieldKind::Choice(choices) = field.kind else {
            panic!("se esperaba Choice en {}", field.key);
        };
        assert_eq!(choices.len(), 25);
        for choice in choices {
            assert_eq!(
                choice.label_key,
                format!("tools.calc.currency.opt.{}", choice.value)
            );
            assert_eq!(choice.value, choice.value.to_ascii_lowercase());
        }
        assert!(
            choices
                .iter()
                .any(|choice| Some(choice.value) == field.default)
        );
    }

    let available = crate::locale_keys();
    let mut used: BTreeSet<String> = BTreeSet::new();
    used.insert(descriptor.name_key.to_string());
    used.insert(descriptor.description_key.to_string());
    for field in descriptor.fields {
        used.insert(field.label_key.to_string());
        if let Some(hint) = field.hint_key {
            used.insert(hint.to_string());
        }
        if let Some(placeholder) = field.placeholder_key {
            used.insert(placeholder.to_string());
        }
        if let FieldKind::Choice(choices) = field.kind {
            for choice in choices {
                used.insert(choice.label_key.to_string());
            }
        }
    }
    for key in [
        "tools.calc.out.result",
        "tools.calc.currency.out.rate",
        "tools.calc.currency.out.updated",
        "tools.calc.currency.out.offline",
        "tools.calc.currency.error.network",
        "tools.calc.currency.error.rate",
    ] {
        used.insert(key.to_string());
    }
    let missing: Vec<&String> = used.difference(&available).collect();
    assert!(missing.is_empty(), "claves sin documentar: {missing:?}");
}

#[test]
fn parseo_de_la_respuesta() {
    let rates = parse_rates(RATES).unwrap();
    assert_eq!(rates.len(), 4);
    assert_eq!(rates["USD"], 1.0);
    assert_eq!(rates["EUR"], 0.5);
    assert_eq!(rates["JPY"], 150.0);
    // Las claves se normalizan a mayúsculas.
    let lower = parse_rates(r#"{"rates":{"eur":0.5}}"#).unwrap();
    assert_eq!(lower["EUR"], 0.5);
    // Errores de la API y respuestas incompletas.
    let error = parse_rates(r#"{"result":"error","error-type":"unsupported-code"}"#).unwrap_err();
    assert!(error.contains("unsupported-code"), "{error}");
    assert!(parse_rates(r#"{"result":"success"}"#).is_err());
    assert!(parse_rates(r#"{"rates":{}}"#).is_err());
    assert!(parse_rates(r#"{"rates":{"EUR":"x"}}"#).is_err());
    assert!(parse_rates(r#"{"rates":{"EUR":0}}"#).is_err());
    assert!(parse_rates(r#"{"rates":{"EUR":-1}}"#).is_err());
    assert!(parse_rates("no es json").is_err());
}

#[test]
fn cache_vigencia_y_disco() {
    let cache = fresh_cache(10_000);
    assert!(cache_is_fresh(&cache, 10_000));
    assert!(cache_is_fresh(&cache, 10_000 + CACHE_TTL_SECS - 1));
    assert!(!cache_is_fresh(&cache, 10_000 + CACHE_TTL_SECS));
    assert!(!cache_is_fresh(&cache, 10_000 + CACHE_TTL_SECS + 500));
    // Reloj atrasado: se considera fresca para no consultar en bucle.
    assert!(cache_is_fresh(&cache, 1));

    let dir = temp_dir("currency-cache");
    let path = dir.path().join(CACHE_FILE);
    assert!(load_cache(&path).is_none());
    save_cache(&path, &cache);
    assert_eq!(load_cache(&path), Some(cache.clone()));
    // JSON corrupto o tasas inválidas se tratan como sin caché.
    fs::write(&path, b"{ no es json").unwrap();
    assert!(load_cache(&path).is_none());
    let mut invalid = cache.clone();
    invalid.rates.insert("EUR".to_string(), 0.0);
    save_cache(&path, &invalid);
    assert!(load_cache(&path).is_none());
    let mut empty = cache;
    empty.rates.clear();
    save_cache(&path, &empty);
    assert!(load_cache(&path).is_none());
}

#[test]
fn conversion_entre_monedas() {
    let rates = parse_rates(RATES).unwrap();
    assert_eq!(convert(100.0, "USD", "EUR", &rates).unwrap(), 50.0);
    assert_eq!(convert(100.0, "EUR", "USD", &rates).unwrap(), 200.0);
    assert_eq!(convert(10.0, "USD", "JPY", &rates).unwrap(), 1500.0);
    assert_eq!(convert(7.5, "EUR", "EUR", &rates).unwrap(), 7.5);
    let missing = convert(1.0, "USD", "XYZ", &rates).unwrap_err();
    assert!(matches!(missing, ToolError::Failed(_)));
    assert!(convert(1.0, "XYZ", "USD", &rates).is_err());
    assert!(convert(1.0, "USD", "EUR", &BTreeMap::new()).is_err());
    assert!(
        convert(
            1.0,
            "USD",
            "EUR",
            &BTreeMap::from([("USD".to_string(), 1.0)])
        )
        .is_err()
    );
}

#[test]
fn formato_numerico_y_fechas() {
    assert_eq!(format_money(92.156, "es"), "92,16");
    assert_eq!(format_money(1234.5, "es"), "1.234,50");
    assert_eq!(format_money(1234.5, "en"), "1,234.50");
    assert_eq!(format_money(0.0, "es"), "0,00");
    assert_eq!(format_money(-3.2, "es"), "-3,20");
    assert_eq!(format_money(-0.001, "es"), "0,00");
    assert_eq!(format_money(1_234_567.89, "es"), "1.234.567,89");
    assert_eq!(format_money(f64::NAN, "es"), "0,00");
    assert_eq!(format_decimal(0.934596, 4, "es"), "0,9346");
    assert_eq!(format_decimal(150.0, 4, "en"), "150.0000");
    assert_eq!(format_decimal(1.0, 0, "es"), "1");
    let unix = 1_800_000_000u64;
    let expected = chrono::DateTime::from_timestamp(unix as i64, 0)
        .unwrap()
        .with_timezone(&chrono::Local)
        .format("%d/%m/%Y")
        .to_string();
    assert_eq!(format_date(unix), expected);
    assert_eq!(format_date(unix).len(), 10);
}

#[test]
fn usa_cache_fresca_sin_tocar_la_red() {
    let dir = temp_dir("currency-fresh");
    let cache_path = dir.path().join(CACHE_FILE);
    save_cache(&cache_path, &fresh_cache(1_000_000));
    let tool = CalcCurrency::with_api(closed_url(), cache_path);
    let output = run_at(&tool, &input("100", "usd", "eur"), 1_000_060, "es").unwrap();
    let text = output.text.unwrap();
    assert_eq!(
        text,
        format!(
            "100,00 USD = 50,00 EUR\n{}: 1 USD = 0,5000 EUR · {}: {}",
            es("tools.calc.currency.out.rate"),
            es("tools.calc.currency.out.updated"),
            format_date(1_000_000)
        )
    );
    let Some(ResultView::Stats(StatsView { items })) = output.view.as_ref() else {
        panic!("se esperaba vista Stats");
    };
    assert_eq!(items.len(), 3);
    assert!(items[0].hero);
    assert_eq!(items[0].label, es("tools.calc.out.result"));
    assert_eq!(items[0].value, "50,00 EUR");
    assert_eq!(items[0].detail.as_deref(), Some("100,00 USD = 50,00 EUR"));
    assert_eq!(items[1].label, es("tools.calc.currency.out.rate"));
    assert_eq!(items[1].value, "1 USD = 0,5000 EUR");
    assert_eq!(items[2].label, es("tools.calc.currency.out.updated"));
    assert_eq!(items[2].value, format_date(1_000_000));
}

#[test]
fn consulta_red_guarda_cache_y_reutiliza() {
    let api = MockApi::start(200, RATES);
    let dir = temp_dir("currency-net");
    let cache_path = dir.path().join("sub").join(CACHE_FILE);
    let tool = CalcCurrency::with_api(api.url(), cache_path.clone());
    let now = 2_000_000;
    let output = run_at(&tool, &input("100", "usd", "eur"), now, "es").unwrap();
    assert!(output.text.unwrap().starts_with("100,00 USD = 50,00 EUR\n"));
    assert_eq!(api.hits(), 1);
    let cached = load_cache(&cache_path).expect("caché escrita");
    assert_eq!(cached.fetched_at_unix, now);
    assert_eq!(cached.rates["EUR"], 0.5);
    assert_eq!(cached.rates["USD"], 1.0);

    // Dentro de las 12 h no se vuelve a consultar la red.
    let again = run_at(&tool, &input("10", "eur", "usd"), now + 3600, "es").unwrap();
    assert!(again.text.unwrap().starts_with("10,00 EUR = 20,00 USD\n"));
    assert_eq!(api.hits(), 1);

    // Pasada la vigencia se refresca.
    let refreshed = run_at(
        &tool,
        &input("1", "usd", "jpy"),
        now + CACHE_TTL_SECS + 1,
        "es",
    )
    .unwrap();
    assert!(
        refreshed
            .text
            .unwrap()
            .starts_with("1,00 USD = 150,00 JPY\n")
    );
    assert_eq!(api.hits(), 2);
    assert_eq!(
        load_cache(&cache_path).unwrap().fetched_at_unix,
        now + CACHE_TTL_SECS + 1
    );
}

#[test]
fn red_caida_usa_cache_vieja_e_indica_sin_conexion() {
    let api = MockApi::start(500, r#"{"error":"caido"}"#);
    let dir = temp_dir("currency-stale");
    let cache_path = dir.path().join(CACHE_FILE);
    let old = 5_000_000;
    save_cache(&cache_path, &fresh_cache(old));
    let tool = CalcCurrency::with_api(api.url(), cache_path);
    let now = old + CACHE_TTL_SECS + 120;
    let output = run_at(&tool, &input("100", "usd", "eur"), now, "es").unwrap();
    assert_eq!(api.hits(), 1);
    let offline = es("tools.calc.currency.out.offline");
    let text = output.text.unwrap();
    let expected_updated = format!("{} ({offline})", format_date(old));
    assert!(text.contains("100,00 USD = 50,00 EUR"), "{text}");
    assert!(text.contains(&expected_updated), "{text}");
    let Some(ResultView::Stats(StatsView { items })) = output.view.as_ref() else {
        panic!("se esperaba vista Stats");
    };
    assert_eq!(items[2].value, expected_updated);
}

#[test]
fn sin_red_ni_cache_error_humano() {
    let dir = temp_dir("currency-down");
    let cache_path = dir.path().join(CACHE_FILE);
    let tool = CalcCurrency::with_api(closed_url(), cache_path.clone());
    let error = run_at(&tool, &input("100", "usd", "eur"), 10, "es").unwrap_err();
    let expected = es("tools.calc.currency.error.network");
    assert!(matches!(error, ToolError::Failed(message) if message == expected));
    assert!(!cache_path.exists());

    // Un 500 sin caché también acaba en el mismo error humano.
    let api = MockApi::start(503, "no disponible");
    let tool = CalcCurrency::with_api(api.url(), cache_path);
    let error = run_at(&tool, &input("100", "usd", "eur"), 10, "es").unwrap_err();
    assert!(matches!(error, ToolError::Failed(message) if message == expected));
    assert_eq!(api.hits(), 1);
}

#[test]
fn valida_importe_monedas_y_mismo_par() {
    let dir = temp_dir("currency-validate");
    let cache_path = dir.path().join(CACHE_FILE);
    save_cache(&cache_path, &fresh_cache(100));
    let tool = CalcCurrency::with_api(closed_url(), cache_path);
    let ctx_ok = |input: ToolInput| run_at(&tool, &input, 200, "es");

    // Coma decimal aceptada (mismo patrón que la calculadora).
    let converted = ctx_ok(input("1,5", "usd", "eur")).unwrap();
    assert_eq!(
        converted.text.unwrap().lines().next().unwrap(),
        "1,50 USD = 0,75 EUR"
    );
    // Defaults de moneda si el campo está vacío.
    let defaults = ctx_ok(input("2", "", "")).unwrap();
    assert!(defaults.text.unwrap().starts_with("2,00 USD = 1,00 EUR\n"));
    // Importes no válidos.
    for bad in ["", "  ", "abc", "-5", "1e400", "1,2,3"] {
        assert!(
            matches!(ctx_ok(input(bad, "usd", "eur")), Err(ToolError::Invalid(_))),
            "importe {bad:?} debería fallar"
        );
    }
    // Monedas desconocidas.
    assert!(matches!(
        ctx_ok(input("1", "xyz", "eur")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        ctx_ok(input("1", "usd", "btc")),
        Err(ToolError::Invalid(_))
    ));

    // Mismo par: devuelve el importe sin red ni caché.
    let api = MockApi::start(500, "no debería llamarse");
    let empty_tool = CalcCurrency::with_api(api.url(), dir.path().join("no-existe.json"));
    let same = run_at(&empty_tool, &input("100", "EUR", "eur"), 50, "es").unwrap();
    assert_eq!(api.hits(), 0);
    let text = same.text.unwrap();
    assert!(text.starts_with("100,00 EUR = 100,00 EUR\n"), "{text}");
    assert!(text.contains("1 EUR = 1 EUR"), "{text}");
    let Some(ResultView::Stats(StatsView { items })) = same.view.as_ref() else {
        panic!("se esperaba vista Stats");
    };
    assert_eq!(items[0].value, "100,00 EUR");
}

#[test]
fn respuesta_sin_la_moneda_pedida() {
    let api = MockApi::start(200, r#"{"result":"success","rates":{"USD":1}}"#);
    let dir = temp_dir("currency-missing");
    let tool = CalcCurrency::with_api(api.url(), dir.path().join(CACHE_FILE));
    let error = run_at(&tool, &input("10", "usd", "eur"), 10, "es").unwrap_err();
    let expected = es("tools.calc.currency.error.rate");
    assert!(matches!(error, ToolError::Failed(message) if message == expected));
}

#[test]
fn formato_en_ingles() {
    let dir = temp_dir("currency-en");
    let cache_path = dir.path().join(CACHE_FILE);
    save_cache(&cache_path, &fresh_cache(1_000_000));
    let tool = CalcCurrency::with_api(closed_url(), cache_path);
    let output = run_at(&tool, &input("1234.5", "usd", "eur"), 1_000_060, "en").unwrap();
    let text = output.text.unwrap();
    assert!(text.starts_with("1,234.50 USD = 617.25 EUR\n"), "{text}");
    // Las etiquetas salen del catálogo (o de la clave pendiente si aún no está integrada).
    let rate_label = translate("en", "tools.calc.currency.out.rate");
    let updated_label = translate("en", "tools.calc.currency.out.updated");
    assert!(
        text.contains(&format!("{rate_label}: 1 USD = 0.5000 EUR")),
        "{text}"
    );
    assert!(text.contains(&format!("{updated_label}: ")), "{text}");
    assert!(text.contains(&format_date(1_000_000)), "{text}");
}

#[test]
#[ignore = "consulta real a open.er-api.com (requiere red)"]
fn sondeo_real_open_er_api() {
    let dir = temp_dir("currency-real");
    let cache_path = dir.path().join(CACHE_FILE);
    let tool = CalcCurrency::with_api(API_URL, cache_path.clone());
    let output = run_at(&tool, &input("100", "usd", "eur"), current_unix(), "es")
        .expect("la API real debe responder");
    let text = output.text.clone().unwrap();
    println!("calc.currency real:\n{text}");
    assert!(text.starts_with("100,00 USD = "), "{text}");
    let cache = load_cache(&cache_path).expect("la caché real se guarda");
    assert!(!cache.rates.is_empty());
    let missing: Vec<String> = COIN_CHOICES
        .iter()
        .map(|choice| choice.value.to_ascii_uppercase())
        .filter(|code| !cache.rates.contains_key(code))
        .collect();
    println!("monedas de la lista sin tasa: {missing:?}");
    assert!(
        missing.is_empty(),
        "monedas sin tasa en la API: {missing:?}"
    );
    let reverse = run_at(&tool, &input("100", "eur", "jpy"), current_unix(), "es").unwrap();
    println!("{}", reverse.text.unwrap());
}

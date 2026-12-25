//! Textos de la interfaz con español e inglés, fallback a inglés y claves semánticas.

use std::collections::BTreeMap;
use std::sync::{OnceLock, RwLock};

use dux_contracts::i18n::Translator;

pub const SUPPORTED_LANGUAGES: &[&str] = &["es", "en"];
pub const DEFAULT_LANGUAGE: &str = "es";
pub const FALLBACK_LANGUAGE: &str = "en";

const ES_SOURCE: &str = include_str!("../locales/es.txt");
const EN_SOURCE: &str = include_str!("../locales/en.txt");

type Catalog = BTreeMap<String, String>;

fn parse_catalog(source: &str) -> Catalog {
    let mut catalog = Catalog::new();
    for line in source.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if !key.is_empty() {
                catalog.insert(key.to_string(), value.trim().to_string());
            }
        }
    }
    catalog
}

fn catalogs() -> &'static BTreeMap<&'static str, Catalog> {
    static CATALOGS: OnceLock<BTreeMap<&'static str, Catalog>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        let mut map = BTreeMap::new();
        map.insert("es", parse_catalog(ES_SOURCE));
        map.insert("en", parse_catalog(EN_SOURCE));
        map
    })
}

/// Reduce una etiqueta como `es-MX` o `EN` a un idioma soportado; si no, usa el de respaldo.
pub fn normalize_language(tag: &str) -> &'static str {
    let lowered = tag.trim().to_ascii_lowercase();
    let primary = lowered.split(['-', '_']).next().unwrap_or("");
    match primary {
        "es" => "es",
        "en" => "en",
        _ => FALLBACK_LANGUAGE,
    }
}

/// Traduce una clave: idioma pedido, luego inglés, luego la propia clave.
pub fn translate(language: &str, key: &str) -> String {
    let catalogs = catalogs();
    let language = normalize_language(language);
    catalogs
        .get(language)
        .and_then(|catalog| catalog.get(key))
        .or_else(|| {
            catalogs
                .get(FALLBACK_LANGUAGE)
                .and_then(|catalog| catalog.get(key))
        })
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// Traductor con idioma propio, útil para pruebas y para la capa de contratos.
#[derive(Clone, Debug)]
pub struct I18n {
    language: &'static str,
}

impl I18n {
    pub fn new(language: &str) -> Self {
        Self {
            language: normalize_language(language),
        }
    }

    pub fn set_language(&mut self, language: &str) -> bool {
        let normalized = normalize_language(language);
        let changed = normalized != self.language;
        self.language = normalized;
        changed
    }

    pub fn tr(&self, key: &str) -> String {
        translate(self.language, key)
    }

    pub fn language(&self) -> &'static str {
        self.language
    }
}

impl Translator for I18n {
    fn tr(&self, key: &str) -> String {
        I18n::tr(self, key)
    }

    fn language(&self) -> String {
        self.language.to_string()
    }
}

static CURRENT: RwLock<&'static str> = RwLock::new(DEFAULT_LANGUAGE);

/// Cambia el idioma global de la interfaz.
pub fn set_language(language: &str) -> &'static str {
    let normalized = normalize_language(language);
    *CURRENT
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalized;
    normalized
}

pub fn language() -> &'static str {
    *CURRENT
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Traduce con el idioma global activo.
pub fn t(key: &str) -> String {
    translate(language(), key)
}

#[cfg(test)]
#[path = "../tests/unit/i18n_tests.rs"]
mod tests;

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
mod tests {
    use super::*;

    #[test]
    fn los_catalogos_tienen_las_mismas_claves_y_ninguna_vacia() {
        let catalogs = catalogs();
        let es = &catalogs["es"];
        let en = &catalogs["en"];
        assert!(!es.is_empty());
        let es_keys: Vec<&String> = es.keys().collect();
        let en_keys: Vec<&String> = en.keys().collect();
        assert_eq!(es_keys, en_keys, "las claves de es y en deben coincidir");
        for catalog in [es, en] {
            for (key, value) in catalog {
                assert!(!value.is_empty(), "texto vacío para {key}");
            }
        }
    }

    #[test]
    fn traduce_en_cada_idioma() {
        assert_eq!(translate("es", "common.cancel"), "Cancelar");
        assert_eq!(translate("en", "common.cancel"), "Cancel");
    }

    #[test]
    fn idioma_desconocido_usa_ingles_y_clave_desconocida_se_devuelve() {
        assert_eq!(translate("fr", "common.cancel"), "Cancel");
        assert_eq!(normalize_language("es-MX"), "es");
        assert_eq!(normalize_language("EN-us"), "en");
        assert_eq!(normalize_language("pt"), "en");
        assert_eq!(
            translate("es", "clave.que.no.existe"),
            "clave.que.no.existe"
        );
    }

    #[test]
    fn i18n_implementa_el_contrato_translator() {
        let translator: Box<dyn Translator> = Box::new(I18n::new("en"));
        assert_eq!(translator.tr("app.name"), "DUX");
        assert_eq!(translator.language(), "en");
    }

    #[test]
    fn idioma_global_se_cambia() {
        set_language("es");
        assert_eq!(t("common.close"), "Cerrar");
        set_language("en");
        assert_eq!(t("common.close"), "Close");
        set_language("es");
    }
}

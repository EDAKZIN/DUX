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

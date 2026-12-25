use super::*;

#[test]
fn pliega_tildes_y_mayusculas() {
    assert_eq!(fold("Configuración RÁPIDA"), "configuracion rapida");
    assert_eq!(fold("Ñandú"), "nandu");
    assert_eq!(fold("Código"), "codigo");
}

#[test]
fn ordena_exacto_empieza_contiene_iniciales() {
    let exacto = score_match("notas", "Notas").unwrap();
    let empieza = score_match("not", "Notas").unwrap();
    let contiene = score_match("ota", "Notas").unwrap();
    let iniciales = score_match("adp", "Ajustes del Panel").unwrap();
    assert!(exacto > empieza);
    assert!(empieza > contiene);
    assert!(contiene > iniciales);
    assert!(score_match("vsc", "Visual Studio Code").is_some());
    assert!(score_match("zzz", "Notas").is_none());
}

#[test]
fn ignora_tildes_en_la_busqueda() {
    let con_tilde = score_match("configuración", "Configuracion").unwrap();
    let sin_tilde = score_match("configuracion", "Configuración").unwrap();
    assert!(con_tilde > 0.9);
    assert_eq!(con_tilde, sin_tilde);
}

#[test]
fn varias_palabras_deben_aparecer_todas() {
    assert!(score_match("visual code", "Visual Studio Code").is_some());
    assert!(score_match("visual rust", "Visual Studio Code").is_none());
}

#[test]
fn consulta_vacia_no_puntua() {
    assert!(score_match("", "Notas").is_none());
    assert!(score_match("   ", "Notas").is_none());
}

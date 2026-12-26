use super::*;

#[test]
fn clave_traducida_con_respaldo() {
    // Las claves nuevas aún no están en los locales: se usa el respaldo en español.
    assert_eq!(tr("extras.clave.inexistente", "Respaldo"), "Respaldo");
    // Una clave existente devuelve el texto del locale activo (no la propia clave).
    let home = tr("island.tabs.home", "Respaldo");
    assert_ne!(home, "island.tabs.home");
    assert_ne!(home, "Respaldo");
}

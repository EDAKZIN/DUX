use super::*;

#[test]
fn argumentos_de_explorer_seleccionan_la_ruta_entre_comillas() {
    assert_eq!(
        select_arguments(r"C:\Users\Ana\Mis documentos\informe final.pdf"),
        r#"/select,"C:\Users\Ana\Mis documentos\informe final.pdf""#
    );
    assert_eq!(
        select_arguments(r"\\servidor\recurso\carpeta\app.exe"),
        r#"/select,"\\servidor\recurso\carpeta\app.exe""#
    );
    assert_eq!(
        select_arguments("  C:\\Temp\\nota.txt  "),
        r#"/select,"C:\Temp\nota.txt""#
    );
}

#[test]
fn carpeta_padre_ignora_raices_y_nombres_sueltos() {
    assert_eq!(
        parent_folder(Path::new(r"C:\Users\Ana\doc.txt")),
        Some(Path::new(r"C:\Users\Ana"))
    );
    assert_eq!(parent_folder(Path::new(r"C:\")), None);
    assert_eq!(parent_folder(Path::new("doc.txt")), None);
}

#[test]
fn reveal_rechaza_rutas_vacias_o_sin_padre() {
    assert!(!reveal(""));
    assert!(!reveal("   "));
    assert!(!reveal(r"C:\ruta\dux\que\no\existe\archivo.txt"));
    assert!(!reveal("archivo_sin_carpeta_dux_inexistente.txt"));
}

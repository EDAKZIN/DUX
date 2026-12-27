use super::*;

#[test]
fn pdf_detecta_por_extension_sin_importar_mayusculas() {
    assert!(is_pdf_path("C:\\docs\\uno.pdf"));
    assert!(is_pdf_path("C:/docs/DOS.PDF"));
    assert!(!is_pdf_path("C:\\docs\\notas.txt"));
    assert!(!is_pdf_path("C:\\docs\\pdf"));
    assert!(!is_pdf_path("   "));
}

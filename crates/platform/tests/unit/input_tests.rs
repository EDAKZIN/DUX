use super::*;

#[test]
fn el_margen_amplia_el_rectangulo_dos_pixeles() {
    let rect = RECT {
        left: 100,
        top: 20,
        right: 200,
        bottom: 60,
    };
    assert!(point_in_rect(rect, 150, 40, 2));
    assert!(point_in_rect(rect, 98, 18, 2));
    assert!(point_in_rect(rect, 201, 61, 2));
    assert!(!point_in_rect(rect, 97, 40, 2));
    assert!(!point_in_rect(rect, 202, 40, 2));
    assert!(!point_in_rect(rect, 150, 17, 2));
    assert!(!point_in_rect(rect, 150, 62, 2));
}

use super::*;

use dux_contracts::result::KeyValueRow;

#[test]
fn lectura_legible() {
    assert_eq!(
        format_reading(123, 456, [0xAA, 0xBB, 0xCC]),
        "123, 456 · #AABBCC"
    );
    assert_eq!(format_reading(0, 0, [0, 0, 0]), "0, 0 · #000000");
    assert_eq!(
        format_reading(-1, 1080, [255, 255, 255]),
        "-1, 1080 · #FFFFFF"
    );
}

#[test]
fn vista_de_lectura_con_posicion() {
    let view = format_reading_view(123, 456, [0xAA, 0xBB, 0xCC], "Posición");
    assert_eq!((view.red, view.green, view.blue), (0xAA, 0xBB, 0xCC));
    assert_eq!(view.hex, "#AABBCC");
    assert_eq!(view.rgb, "rgb(170, 187, 204)");
    assert_eq!(view.hsl.as_deref(), Some("hsl(210, 25%, 73%)"));
    assert_eq!(view.extra, vec![KeyValueRow::new("Posición", "123, 456")]);
}

#[test]
fn descriptor_de_la_herramienta() {
    let tool = tools().remove(0);
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.id, "system.pixel_meter");
    assert_eq!(descriptor.categories, &[Category::Misc]);
    assert!(descriptor.fields.is_empty());
    assert!(!descriptor.custom_view);
}

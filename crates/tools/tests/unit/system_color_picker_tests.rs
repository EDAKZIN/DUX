use super::*;

fn approx(actual: (f64, f64, f64), expected: (f64, f64, f64), tolerance: f64) {
    assert!(
        (actual.0 - expected.0).abs() <= tolerance
            && (actual.1 - expected.1).abs() <= tolerance
            && (actual.2 - expected.2).abs() <= tolerance,
        "obtenido {actual:?}, esperado {expected:?}"
    );
}

#[test]
fn conversions_rgb_a_hsl() {
    approx(rgb_to_hsl([255, 0, 0]), (0.0, 100.0, 50.0), 0.01);
    approx(rgb_to_hsl([0, 255, 0]), (120.0, 100.0, 50.0), 0.01);
    approx(rgb_to_hsl([0, 0, 255]), (240.0, 100.0, 50.0), 0.01);
    approx(rgb_to_hsl([255, 128, 0]), (30.1, 100.0, 50.0), 0.05);
    approx(rgb_to_hsl([255, 255, 255]), (0.0, 0.0, 100.0), 0.01);
    approx(rgb_to_hsl([0, 0, 0]), (0.0, 0.0, 0.0), 0.01);
    approx(rgb_to_hsl([128, 128, 128]), (0.0, 0.0, 50.2), 0.05);
    // Azul violáceo: el tono negativo se corrige sumando 360.
    let (hue, saturation, lightness) = rgb_to_hsl([128, 0, 255]);
    assert!((hue - 270.1).abs() < 0.1, "tono {hue}");
    assert!((saturation - 100.0).abs() < 0.01);
    assert!((lightness - 50.0).abs() < 0.01);
}

#[test]
fn formato_de_resultado() {
    let labels = ColorLabels {
        hex: "HEX",
        rgb: "RGB",
        hsl: "HSL",
        position: "Posición",
    };
    assert_eq!(
        format_color([255, 128, 0], 10, 20, &labels),
        "HEX #FF8000\nRGB: 255, 128, 0\nHSL: 30°, 100%, 50%\nPosición: 10, 20"
    );
    assert_eq!(
        format_color([0, 255, 136], 0, 0, &labels),
        "HEX #00FF88\nRGB: 0, 255, 136\nHSL: 152°, 100%, 50%\nPosición: 0, 0"
    );
}

#[test]
fn vista_de_color_con_posicion() {
    let view = format_color_view([255, 128, 0], 10, 20, "Posición");
    assert_eq!((view.red, view.green, view.blue), (255, 128, 0));
    assert_eq!(view.hex, "#FF8000");
    assert_eq!(view.rgb, "rgb(255, 128, 0)");
    assert_eq!(view.hsl.as_deref(), Some("hsl(30, 100%, 50%)"));
    assert_eq!(view.extra, vec![KeyValueRow::new("Posición", "10, 20")]);
}

#[test]
fn descriptor_de_la_herramienta() {
    let tool = tools().remove(0);
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.id, "system.color_picker");
    assert_eq!(descriptor.categories, &[Category::Misc]);
    assert!(descriptor.fields.is_empty());
    assert!(!descriptor.custom_view);
}

use super::*;

#[test]
fn conversion_a_dip_y_diagonal() {
    assert_eq!(dips(100.0, 96), 100.0);
    assert_eq!(dips(150.0, 144), 100.0);
    assert_eq!(dips(200.0, 192), 100.0);
    // DPI ausente: se asume 96.
    assert_eq!(dips(50.0, 0), 50.0);
    assert!((diagonal_px(3.0, 4.0) - 5.0).abs() < 1e-9);
    assert_eq!(diagonal_px(0.0, 0.0), 0.0);
    assert!((diagonal_px(1920.0, 1080.0) - 2202.9071700822983).abs() < 1e-6);
}

#[test]
fn formato_de_medida() {
    let labels = RulerLabels {
        width: "Ancho",
        height: "Alto",
        diagonal: "Diagonal",
        dpi: "DPI",
    };
    let at_96 = Measure {
        width_px: 1920,
        height_px: 1080,
        dpi: 96,
    };
    assert_eq!(
        format_measure(at_96, &labels),
        "Ancho: 1920 px (1920.0 DIP)\nAlto: 1080 px (1080.0 DIP)\nDiagonal: 2202.9 px (2202.9 DIP)\nDPI: 96"
    );
    let at_144 = Measure {
        width_px: 1920,
        height_px: 1080,
        dpi: 144,
    };
    assert_eq!(
        format_measure(at_144, &labels),
        "Ancho: 1920 px (1280.0 DIP)\nAlto: 1080 px (720.0 DIP)\nDiagonal: 2202.9 px (1468.6 DIP)\nDPI: 144"
    );
    let empty = Measure {
        width_px: -4,
        height_px: 0,
        dpi: 0,
    };
    assert_eq!(
        format_measure(empty, &labels),
        "Ancho: 0 px (0.0 DIP)\nAlto: 0 px (0.0 DIP)\nDiagonal: 0.0 px (0.0 DIP)\nDPI: 96"
    );
}

#[test]
fn conversion_de_dips_ida_y_vuelta() {
    // 1 DIP = dpi/96 píxeles físicos.
    for dpi in [96u32, 120, 144, 168, 192, 240] {
        let pixels = 600.0 * f64::from(dpi) / 96.0;
        assert!((dips(pixels, dpi) - 600.0).abs() < 1e-9, "dpi {dpi}");
    }
}

#[test]
fn vista_de_medida_en_clave_valor() {
    let labels = RulerLabels {
        width: "Ancho",
        height: "Alto",
        diagonal: "Diagonal",
        dpi: "DPI",
    };
    let measure = Measure {
        width_px: 1920,
        height_px: 1080,
        dpi: 144,
    };
    let view = format_measure_view(measure, &labels);
    let ResultView::KeyValues(values) = view else {
        panic!("se esperaba KeyValues");
    };
    assert_eq!(values.groups.len(), 1);
    let rows = &values.groups[0].rows;
    let expected = vec![
        KeyValueRow::new("Ancho", "1920 px (1280.0 DIP)").mono(),
        KeyValueRow::new("Alto", "1080 px (720.0 DIP)").mono(),
        KeyValueRow::new("Diagonal", "2202.9 px (1468.6 DIP)").mono(),
        KeyValueRow::new("DPI", "144").mono(),
    ];
    assert_eq!(rows, &expected);
}

#[test]
fn descriptor_de_la_herramienta() {
    let tool = tools().remove(0);
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.id, "system.screen_ruler");
    assert_eq!(descriptor.categories, &[Category::Misc]);
    assert!(descriptor.fields.is_empty());
    assert!(!descriptor.custom_view);
}

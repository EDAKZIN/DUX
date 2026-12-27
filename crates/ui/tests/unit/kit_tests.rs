use super::*;
use crate::theme::accents;

fn approx(a: f32, b: f32, eps: f32) {
    assert!((a - b).abs() <= eps, "esperado {b}, obtenido {a}");
}

// ---------------------------------------------------------------------------
// Funciones puras
// ---------------------------------------------------------------------------

#[test]
fn gauge_sweep_limita_y_maneja_invalidos() {
    approx(gauge_sweep(50.0, 0.0, 100.0), 0.5, 1e-6);
    approx(gauge_sweep(-20.0, 0.0, 100.0), 0.0, 1e-6);
    approx(gauge_sweep(250.0, 0.0, 100.0), 1.0, 1e-6);
    approx(gauge_sweep(17.8, 0.0, 32.0), 17.8 / 32.0, 1e-6);
    approx(gauge_sweep(-5.0, -10.0, 10.0), 0.25, 1e-6);
    assert_eq!(gauge_sweep(f32::NAN, 0.0, 100.0), 0.0);
    assert_eq!(gauge_sweep(50.0, 0.0, f32::INFINITY), 0.0);
    assert_eq!(gauge_sweep(50.0, 100.0, 100.0), 0.0);
    assert_eq!(gauge_sweep(50.0, 100.0, 0.0), 0.0);
}

#[test]
fn gauge_value_text_formatea_sin_ceros_sobrantes() {
    assert_eq!(gauge_value_text(93.44), "93.4");
    assert_eq!(gauge_value_text(93.46), "93.5");
    assert_eq!(gauge_value_text(100.0), "100");
    assert_eq!(gauge_value_text(1000.0), "1000");
    assert_eq!(gauge_value_text(-0.001), "0");
    assert_eq!(gauge_value_text(-0.4), "-0.4");
    assert_eq!(gauge_value_text(12.0), "12");
    assert_eq!(gauge_value_text(12.34), "12.3");
    assert_eq!(gauge_value_text(9.5), "9.5");
    assert_eq!(gauge_value_text(1.234), "1.23");
    assert_eq!(gauge_value_text(0.0), "0");
    assert_eq!(gauge_value_text(-0.0), "0");
    assert_eq!(gauge_value_text(f32::NAN), "—");
    assert_eq!(gauge_value_text(f32::INFINITY), "—");
}

#[test]
fn clamp_scroll_limita_y_tolera_invalidos() {
    assert_eq!(clamp_scroll(250.0, 300.0, 100.0), 200.0);
    assert_eq!(clamp_scroll(-5.0, 300.0, 100.0), 0.0);
    assert_eq!(clamp_scroll(f32::NAN, 300.0, 100.0), 0.0);
    assert_eq!(clamp_scroll(50.0, 50.0, 100.0), 0.0);
    assert_eq!(clamp_scroll(50.0, 300.0, 0.0), 0.0);
    assert_eq!(clamp_scroll(50.0, f32::INFINITY, 100.0), 0.0);
}

#[test]
fn visible_rows_range_aclara_que_filas_tocan_el_viewport() {
    assert_eq!(visible_rows_range(0.0, 38.0, 100.0, 10), (0, 3));
    assert_eq!(visible_rows_range(100.0, 38.0, 100.0, 10), (2, 6));
    assert_eq!(visible_rows_range(999.0, 38.0, 100.0, 10), (10, 10));
    assert_eq!(visible_rows_range(0.0, 0.0, 100.0, 10), (0, 0));
    assert_eq!(visible_rows_range(0.0, 38.0, 100.0, 0), (0, 0));
    assert_eq!(visible_rows_range(f32::NAN, 38.0, 100.0, 10), (0, 3));
}

#[test]
fn parse_unified_diff_simplificado() {
    let lines = parse_unified_diff("= uno\n- dos\n+ tres\n= cuatro\n");
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0].kind, DiffKind::Equal);
    assert_eq!(lines[0].text, "uno");
    assert_eq!(lines[0].old_line, Some(1));
    assert_eq!(lines[0].new_line, Some(1));
    assert_eq!(lines[1].kind, DiffKind::Removed);
    assert_eq!(lines[1].text, "dos");
    assert_eq!(lines[1].old_line, Some(2));
    assert_eq!(lines[1].new_line, None);
    assert_eq!(lines[2].kind, DiffKind::Added);
    assert_eq!(lines[2].text, "tres");
    assert_eq!(lines[2].old_line, None);
    assert_eq!(lines[2].new_line, Some(2));
    assert_eq!(lines[3].kind, DiffKind::Equal);
    assert_eq!(lines[3].old_line, Some(3));
    assert_eq!(lines[3].new_line, Some(3));
    // Sin espacio tras el prefijo y con CRLF.
    let lines = parse_unified_diff("=sin espacio\r\n+otro\r\n= -guion");
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].text, "sin espacio");
    assert_eq!(lines[1].text, "otro");
    assert_eq!(lines[2].text, "-guion");
    assert_eq!(lines[2].kind, DiffKind::Equal);
    // Texto vacío: no hay líneas.
    assert!(parse_unified_diff("").is_empty());
}

#[test]
fn parse_unified_diff_estandar_con_hunks() {
    let text = "diff --git a/x b/x\nindex 111..222 100644\n--- a/x\n+++ b/x\n@@ -1,3 +1,4 @@\n linea1\n-vieja\n+nueva\n+extra\n linea2\n@@ -10,2 +11,2 @@\n contexto\n-final\n+final2\n\\ No newline at end of file\n";
    let lines = parse_unified_diff(text);
    let resumen: Vec<(DiffKind, &str, Option<usize>, Option<usize>)> = lines
        .iter()
        .map(|l| (l.kind, l.text.as_str(), l.old_line, l.new_line))
        .collect();
    assert_eq!(
        resumen,
        vec![
            (DiffKind::Equal, "linea1", Some(1), Some(1)),
            (DiffKind::Removed, "vieja", Some(2), None),
            (DiffKind::Added, "nueva", None, Some(2)),
            (DiffKind::Added, "extra", None, Some(3)),
            (DiffKind::Equal, "linea2", Some(3), Some(4)),
            (DiffKind::Equal, "contexto", Some(10), Some(11)),
            (DiffKind::Removed, "final", Some(11), None),
            (DiffKind::Added, "final2", None, Some(12)),
        ]
    );
    let stats = diff_stats(&lines);
    assert_eq!(
        stats,
        DiffStats {
            added: 3,
            removed: 2,
            equal: 3
        }
    );
}

#[test]
fn diff_model_construye_cabecera_y_stats() {
    let mut model = DiffModel::from_unified("= a\n- b\n+ c\n+ d");
    assert!(!model.show_header);
    assert!(!model.show_line_numbers);
    assert_eq!(model.stats().added, 2);
    assert_eq!(model.stats().removed, 1);
    model = model.with_header(Some("salida.txt")).with_line_numbers();
    assert!(model.show_header);
    assert!(model.show_line_numbers);
    assert_eq!(model.title.as_deref(), Some("salida.txt"));
}

#[test]
fn column_widths_fijas_y_proporcionales() {
    let columns = vec![
        TableColumn::fraction("Archivo", 1.0),
        TableColumn::fixed("Peso", 72.0).right().mono(),
        TableColumn::fraction("Reducción", 1.0).right().mono(),
    ];
    let widths = column_widths(&columns, 300.0);
    approx(widths[0], 114.0, 1e-4);
    approx(widths[1], 72.0, 1e-4);
    approx(widths[2], 114.0, 1e-4);
    let xs = column_x(&columns, 300.0);
    approx(xs[0], 0.0, 1e-4);
    approx(xs[1], 114.0, 1e-4);
    approx(xs[2], 186.0, 1e-4);

    // Pesos distintos en las proporcionales: 1:3 del ancho restante.
    let columns = vec![
        TableColumn::fixed("Fija", 100.0),
        TableColumn::fraction("A", 1.0),
        TableColumn::fraction("B", 3.0),
    ];
    let widths = column_widths(&columns, 400.0);
    approx(widths[0], 100.0, 1e-4);
    approx(widths[1], 75.0, 1e-4);
    approx(widths[2], 225.0, 1e-4);

    // frac <= 0 o no finito cuenta como peso 1, igual que width fijo inválido.
    let columns = vec![
        TableColumn::fraction("A", 0.0),
        TableColumn::fraction("B", f32::NAN),
        TableColumn {
            title: "C".to_string(),
            width: Some(-5.0),
            frac: 0.0,
            align: Align::Left,
            mono: false,
        },
    ];
    let widths = column_widths(&columns, 90.0);
    approx(widths[0], 30.0, 1e-4);
    approx(widths[1], 30.0, 1e-4);
    approx(widths[2], 30.0, 1e-4);
}

#[test]
fn column_widths_casos_limite() {
    assert!(column_widths(&[], 100.0).is_empty());
    // Solo fijas que caben: conservan su ancho y no se reparte el sobrante.
    let columns = vec![TableColumn::fixed("A", 40.0), TableColumn::fixed("B", 30.0)];
    let widths = column_widths(&columns, 100.0);
    approximately_equal(&widths, &[40.0, 30.0]);
    // Solo fijas que no caben: se escalan al ancho total.
    let widths = column_widths(&columns, 70.0);
    approximately_equal(&widths, &[40.0, 30.0]);
    let widths = column_widths(&columns, 35.0);
    approximately_equal(&widths, &[20.0, 15.0]);
    // Fijas que ya consumen todo: las proporcionales reciben 0.
    let columns = vec![
        TableColumn::fixed("A", 120.0),
        TableColumn::fraction("B", 1.0),
    ];
    let widths = column_widths(&columns, 100.0);
    approximately_equal(&widths, &[100.0, 0.0]);
    // Ancho total no finito o negativo se trata como 0.
    let widths = column_widths(&columns, f32::NAN);
    approximately_equal(&widths, &[0.0, 0.0]);
    assert_eq!(column_x(&[], 100.0), Vec::<f32>::new());
}

fn approximately_equal(values: &[f32], expected: &[f32]) {
    assert_eq!(values.len(), expected.len());
    for (value, want) in values.iter().zip(expected) {
        approx(*value, *want, 1e-4);
    }
}

#[test]
fn line_number_gutter_crece_con_los_digitos() {
    assert_eq!(line_number_gutter(0), 25.0);
    assert_eq!(line_number_gutter(1), 25.0);
    assert_eq!(line_number_gutter(9), 25.0);
    assert_eq!(line_number_gutter(10), 31.0);
    assert_eq!(line_number_gutter(99), 31.0);
    assert_eq!(line_number_gutter(100), 37.0);
    assert_eq!(line_number_gutter(1000), 43.0);
    let mut previous = 0.0;
    for lines in [0usize, 1, 9, 10, 99, 100, 999, 1000, 10000] {
        let gutter = line_number_gutter(lines);
        assert!(gutter >= previous);
        assert!(gutter <= 6.2 * 5.0 + 18.0 + 1.0);
        previous = gutter;
    }
}

#[test]
fn code_lines_tabulaciones_crlf_y_final() {
    assert_eq!(code_lines(""), Vec::<String>::new());
    assert_eq!(code_lines("uno\ndos\n"), vec!["uno", "dos"]);
    assert_eq!(code_lines("uno\ndos"), vec!["uno", "dos"]);
    assert_eq!(code_lines("a\tb\r\nc"), vec!["a    b", "c"]);
    assert_eq!(code_lines("x\r\n"), vec!["x"]);
    assert_eq!(code_lines("\n"), vec![""]);
    assert_eq!(code_lines("a\n\n"), vec!["a", ""]);
    assert_eq!(code_lines("\t\t"), vec!["        "]);
}

#[test]
fn file_glyph_por_extension_y_carpeta() {
    for name in ["foto.png", "FOTO.JPG", "a/b/icono.SVG", "x.webp", "y.tiff"] {
        assert_eq!(file_glyph(name), GLYPH_IMAGE, "{name}");
    }
    for name in ["tema.mp3", "x/FLAC.flac", "voz.opus", "a.wav"] {
        assert_eq!(file_glyph(name), GLYPH_AUDIO, "{name}");
    }
    for name in ["clip.mp4", "x/MKV.mkv", "y.mov", "z.webm"] {
        assert_eq!(file_glyph(name), GLYPH_VIDEO, "{name}");
    }
    assert_eq!(file_glyph("informe.pdf"), GLYPH_PDF);
    assert_eq!(file_glyph("C:\\Users\\ana\\Informe.PDF"), GLYPH_PDF);
    assert_eq!(file_glyph("Carpeta de salida/"), GLYPH_FOLDER);
    assert_eq!(file_glyph("C:\\Users\\ana\\"), GLYPH_FOLDER);
    assert_eq!(file_glyph("carpeta/  "), GLYPH_FOLDER);
    for name in [
        "notas.txt",
        "README",
        ".gitignore",
        "archivo.",
        "C:\\a\\b\\script.rs",
        "",
        "zip.zip",
    ] {
        assert_eq!(file_glyph(name), GLYPH_FILE, "{name}");
    }
}

#[test]
fn key_value_columns_reparte_y_tope_la_clave() {
    let (key, value) = key_value_columns(400.0);
    approx(key, 392.0 * 0.40, 1e-3);
    approx(value, 392.0 - key - 10.0, 1e-3);
    // La clave tiene tope de 200 DIP.
    let (key, value) = key_value_columns(1000.0);
    approx(key, 200.0, 1e-3);
    approx(value, 1000.0 - 8.0 - 200.0 - 10.0, 1e-3);
    assert_eq!(key_value_columns(0.0), (0.0, 0.0));
    assert_eq!(key_value_columns(f32::NAN), (0.0, 0.0));
    assert_eq!(key_value_columns(-10.0), (0.0, 0.0));
}

#[test]
fn swatches_luminancia_borde_y_tinta() {
    assert!(swatch_needs_border(Rgba::WHITE));
    assert!(!swatch_needs_border(Rgba::BLACK));
    assert!(swatch_needs_border(Rgba(0x7D, 0xD3, 0xFC, 255)));
    assert!(!swatch_needs_border(Rgba(0x1B, 0x1D, 0x23, 255)));
    assert!(swatch_needs_border(Rgba(0, 0, 0, 100)));
    assert!(swatch_needs_border(Rgba(0, 0, 0, 229)));
    assert!(!swatch_needs_border(Rgba(0, 0, 0, 230)));
    approx(Rgba::WHITE.luminance(), 1.0, 1e-4);
    approx(Rgba::BLACK.luminance(), 0.0, 1e-4);
    // Tinta legible: oscura sobre claro, blanca sobre oscuro.
    assert!(Rgba::WHITE.readable_ink().luminance() < 0.1);
    assert!(Rgba::BLACK.readable_ink().luminance() > 0.9);
    assert!(Rgba(0xFD, 0xE6, 0x8A, 255).readable_ink().luminance() < 0.1);
    assert!(Rgba(0x3B, 0x82, 0xF6, 255).readable_ink().luminance() > 0.9);
}

#[test]
fn palette_grid_height_coincide_con_el_calculo() {
    assert_eq!(palette_grid_height(0, 400.0, 4), 0.0);
    assert_eq!(palette_grid_height(8, 400.0, 0), 0.0);
    assert_eq!(palette_grid_height(8, 0.0, 4), 0.0);
    let height = palette_grid_height(8, 408.0, 4);
    // celda 96, muestra 59.52, dos filas: 2 * 59.52 + 8.
    approx(height, 2.0 * 59.52 + 8.0, 0.05);
    // Una sola muestra con una columna: celda de 96 y muestra de 59.52.
    let single = palette_grid_height(1, 96.0, 1);
    approx(single, 59.52, 0.05);
    // Con menos muestras que columnas, las columnas se reducen a las muestras.
    approx(palette_grid_height(1, 408.0, 4), 86.0, 0.01);
    assert!(palette_grid_height(9, 408.0, 4) > height);
}

#[test]
fn banner_colores_y_glifos_por_tipo() {
    let dark = Theme::dark();
    let light = Theme::light();
    assert_eq!(banner_color(&dark, BannerKind::Success), accents::SUCCESS);
    assert_eq!(banner_color(&dark, BannerKind::Warning), accents::WARNING);
    assert_eq!(banner_color(&dark, BannerKind::Danger), dark.danger);
    assert_eq!(banner_color(&dark, BannerKind::Info), dark.load);
    assert_eq!(banner_color(&light, BannerKind::Danger), light.danger);
    assert_ne!(banner_color(&light, BannerKind::Success), accents::SUCCESS);
    assert!(banner_color(&light, BannerKind::Success).luminance() < 0.4);
    assert!(banner_color(&light, BannerKind::Warning).luminance() < 0.6);
    let kinds = [
        BannerKind::Info,
        BannerKind::Success,
        BannerKind::Warning,
        BannerKind::Danger,
    ];
    for (index, kind) in kinds.iter().enumerate() {
        let glyph = banner_glyph(*kind);
        assert_eq!(glyph.chars().count(), 1);
        for other in &kinds[index + 1..] {
            assert_ne!(banner_glyph(*kind), banner_glyph(*other));
        }
    }
}

// ---------------------------------------------------------------------------
// Render con BitmapTarget
// ---------------------------------------------------------------------------

#[test]
fn pintor_arcos_polilineas_mono_y_medidas() {
    use crate::paint_target;
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(480, 360).expect("bitmap fuera de pantalla");
    let dwrite = dwrite_factory().expect("DirectWrite");

    let mut widths = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let w_i = painter.measure_text_mono("iiii", 12.0, 400);
                let w_m = painter.measure_text_mono("MMMM", 12.0, 400);
                let w_zero = painter.measure_text_mono("0", 12.0, 400);
                let w_prop = painter.measure_text("iiii", 12.0, 400);
                widths = (w_i, w_m, w_zero, w_prop);
                // La monoespaciada tiene el mismo avance para todas las letras.
                assert!(w_i > 0.0);
                assert!((w_i - w_m).abs() < 0.05, "mono: {w_i} vs {w_m}");
                assert!((painter.measure_text_with("iiii", 12.0, 400, true) - w_i).abs() < 0.001);
                assert!(
                    (painter.measure_text_with("iiii", 12.0, 400, false) - w_prop).abs() < 0.001
                );
                // Segoe UI no es monoespaciada.
                assert!((w_i - w_prop).abs() > 0.1);
                // Avance de 10 dígitos = 10 avances.
                let ten = painter.measure_text_mono("0000000000", 12.0, 400);
                assert!((ten - 10.0 * w_zero).abs() < 0.25, "{ten} vs {w_zero}");

                painter.arc(
                    (60.0, 50.0),
                    34.0,
                    0.0,
                    220.0,
                    10.0,
                    Rgba(125, 211, 252, 255),
                )?;
                painter.arc(
                    (60.0, 50.0),
                    24.0,
                    40.0,
                    -300.0,
                    6.0,
                    Rgba(134, 239, 172, 255),
                )?;
                painter.arc((60.0, 50.0), 14.0, 0.0, 360.0, 4.0, Rgba::WHITE)?;
                painter.arc(
                    (60.0, 50.0),
                    10.0,
                    45.0,
                    0.04,
                    3.0,
                    Rgba(255, 255, 255, 200),
                )?;
                // Entradas inválidas no fallan ni pintan.
                painter.arc((60.0, 50.0), f32::NAN, 0.0, 90.0, 4.0, Rgba::WHITE)?;
                painter.arc((60.0, 50.0), 0.0, 0.0, 90.0, 4.0, Rgba::WHITE)?;
                painter.arc((60.0, 50.0), 10.0, 0.0, 90.0, -1.0, Rgba::WHITE)?;

                painter.polyline(
                    &[(120.0, 20.0), (150.0, 60.0), (200.0, 30.0)],
                    3.0,
                    Rgba::WHITE,
                )?;
                painter.polyline(&[(220.0, 30.0)], 6.0, Rgba::WHITE)?;
                painter.polyline(&[], 3.0, Rgba::WHITE)?;
                painter.polyline(&[(0.0, f32::NAN)], 3.0, Rgba::WHITE)?;

                painter.dashed_line((120.0, 80.0), (380.0, 80.0), 2.0, 6.0, 4.0, Rgba::WHITE)?;
                painter.dashed_line((120.0, 90.0), (380.0, 90.0), 2.0, 0.0, 0.0, Rgba::WHITE)?;
                painter.dashed_hline(120.0, 100.0, 240.0, 1.5, Rgba::WHITE)?;
                painter.dashed_hline(120.0, 100.0, f32::NAN, 1.5, Rgba::WHITE)?;

                painter.text(
                    "let x = 42;",
                    Rect::new(120.0, 110.0, 200.0, 20.0),
                    TextStyle::mono(12.0, 400, Rgba::WHITE, Align::Left),
                )?;
                painter.text(
                    "Hola",
                    Rect::new(120.0, 132.0, 200.0, 20.0),
                    TextStyle::new(12.0, 400, Rgba::WHITE, Align::Left).with_mono(),
                )?;
                assert!(!TextStyle::new(12.0, 400, Rgba::WHITE, Align::Left).mono);
                assert!(TextStyle::mono(12.0, 400, Rgba::WHITE, Align::Left).mono);
                let arc_point = crate::painter::arc_point((0.0, 0.0), 10.0, 0.0);
                approx(arc_point.0, 10.0, 1e-4);
                approx(arc_point.1, 0.0, 1e-4);
                let down = crate::painter::arc_point((0.0, 0.0), 10.0, 90.0);
                approx(down.0, 0.0, 1e-4);
                approx(down.1, 10.0, 1e-4);
                Ok(())
            })
        })
        .expect("pintar extensiones del pintor");
    assert!(widths.0 > 0.0 && widths.1 > 0.0 && widths.2 > 0.0 && widths.3 > 0.0);
}

#[test]
fn stat_card_y_medidor_pintan_sin_panicos() {
    use crate::paint_target;
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(480, 360).expect("bitmap fuera de pantalla");
    let dwrite = dwrite_factory().expect("DirectWrite");
    for theme in [Theme::dark(), Theme::light()] {
        target
            .draw(|rt| {
                paint_target(rt, &dwrite, 1.0, |painter| {
                    let mut card = StatCard::new("Palabras", "1 248");
                    card.unit = Some("palabras");
                    card.detail = Some("Texto analizado en 3 ms");
                    card.dot = Some(Rgba(125, 211, 252, 255));
                    stat_card(painter, &theme, Rect::new(10.0, 10.0, 200.0, 100.0), &card)?;
                    let mut small = StatCard::new("Velocidad", "93,4");
                    small.unit = Some("Mbps");
                    small.detail = Some("Bajada");
                    small.compact = true;
                    small.plain = true;
                    stat_card(painter, &theme, Rect::new(220.0, 10.0, 136.0, 88.0), &small)?;
                    // Rects degenerados o diminutos no fallan.
                    stat_card(painter, &theme, Rect::new(0.0, 0.0, 0.0, 0.0), &card)?;
                    stat_card(painter, &theme, Rect::new(0.0, 0.0, 20.0, 16.0), &card)?;
                    let long = StatCard::new(
                        "Una etiqueta muy larga que no cabe ni de lejos en la tarjeta",
                        "123456789012345678901234567890",
                    );
                    stat_card(painter, &theme, Rect::new(10.0, 120.0, 120.0, 70.0), &long)?;

                    let gauge = MeterGauge {
                        value: 93.4,
                        min: 0.0,
                        max: 100.0,
                        unit: "Mbps",
                        label: "Bajada",
                        caption: Some("Test de velocidad · servidor Madrid"),
                        color: theme.load,
                    };
                    meter_gauge(
                        painter,
                        &theme,
                        Rect::new(10.0, 200.0, 220.0, 150.0),
                        &gauge,
                    )?;
                    meter_gauge(
                        painter,
                        &theme,
                        Rect::new(240.0, 200.0, 140.0, 130.0),
                        &gauge,
                    )?;
                    let edge = MeterGauge {
                        value: f32::NAN,
                        min: 5.0,
                        max: 5.0,
                        ..gauge
                    };
                    meter_gauge(painter, &theme, Rect::new(380.0, 200.0, 90.0, 90.0), &edge)?;
                    meter_gauge(painter, &theme, Rect::new(0.0, 0.0, 10.0, 10.0), &gauge)?;
                    Ok(())
                })
            })
            .expect("pintar StatCard y MeterGauge");
    }
}

#[test]
fn listas_con_scroll_devuelven_layouts_coherentes() {
    use crate::paint_target;
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(480, 360).expect("bitmap fuera de pantalla");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let theme = Theme::dark();

    // BarList: 4 filas de 38 = 152 en un viewport de 80 -> scroll máximo 72.
    let mut bar_layout = BarListLayout::default();
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let rows = [
                    BarRow {
                        label: "Descargas",
                        value: "4,8 GB",
                        frac: 0.8,
                        color: Rgba(125, 211, 252, 255),
                    },
                    BarRow {
                        label: "Vídeos",
                        value: "2,1 GB",
                        frac: 0.35,
                        color: Rgba(196, 181, 253, 255),
                    },
                    BarRow {
                        label: "Imágenes",
                        value: "1,4 GB",
                        frac: f32::NAN,
                        color: Rgba(134, 239, 172, 255),
                    },
                    BarRow {
                        label: "Documentos y otros archivos largos",
                        value: "0,7 GB",
                        frac: 2.0,
                        color: Rgba(253, 230, 138, 255),
                    },
                ];
                bar_layout = draw_bar_list(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 200.0, 80.0),
                    &rows,
                    38.0,
                    999.0,
                )?;
                let empty = draw_bar_list(
                    painter,
                    &theme,
                    Rect::new(0.0, 90.0, 200.0, 80.0),
                    &[],
                    38.0,
                    0.0,
                )?;
                assert_eq!(empty.content_h, 0.0);
                assert_eq!(empty.visible_rows, 0);
                let invalid = draw_bar_list(
                    painter,
                    &theme,
                    Rect::new(0.0, 180.0, 200.0, 80.0),
                    &rows,
                    f32::NAN,
                    0.0,
                )?;
                assert_eq!(invalid.content_h, 0.0);
                Ok(())
            })
        })
        .expect("pintar BarList");
    assert_eq!(bar_layout.content_h, 152.0);
    assert_eq!(bar_layout.scroll, 72.0);
    assert_eq!(bar_layout.visible_rows, 3);

    // KeyValue: título + fila corta + fila de dos líneas + fila corta.
    let mut kv_layout = KeyValueLayout::default();
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let rows = [
                    KeyValueRow {
                        key: "Corto",
                        value: "un valor",
                        mono: false,
                    },
                    KeyValueRow {
                        key: "Largo",
                        value: "Un valor bastante largo que necesita más de dos líneas dentro de la columna de valores para mostrarse entero y aun así se recorta con puntos suspensivos.",
                        mono: true,
                    },
                    KeyValueRow {
                        key: "Otro",
                        value: "otro valor",
                        mono: false,
                    },
                ];
                let groups = [KeyValueGroup {
                    title: "Datos",
                    rows: &rows,
                }];
                kv_layout = draw_key_values(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 260.0, 70.0),
                    &groups,
                    999.0,
                )?;
                let tall = draw_key_values(
                    painter,
                    &theme,
                    Rect::new(0.0, 80.0, 260.0, 300.0),
                    &groups,
                    0.0,
                )?;
                assert_eq!(tall.content_h, kv_layout.content_h);
                let empty = draw_key_values(
                    painter,
                    &theme,
                    Rect::new(0.0, 80.0, 260.0, 100.0),
                    &[],
                    0.0,
                )?;
                assert_eq!(empty.content_h, 0.0);
                Ok(())
            })
        })
        .expect("pintar KeyValue");
    // Margen superior e inferior de la tarjeta (7 + 7 DIP) además de grupos y filas.
    approx(kv_layout.content_h, 14.0 + 18.0 + 27.5 + 45.0 + 27.5, 0.02);

    // FileList: 5 filas de 42 = 210 en viewport 90 -> scroll 120 y 3 filas visibles.
    let mut file_layout = FileListLayout::default();
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let files = [
                    FileRow {
                        name: "resultado_final.png",
                        detail: "1,2 MB · PNG",
                        glyph: None,
                        selected: true,
                        right: Some("1,2 MB"),
                    },
                    FileRow::new(
                        r"C:\Users\ana\Vídeos\reel_recortado_vertical.mp4",
                        "48,3 MB · MP4",
                    ),
                    FileRow::new("informe_tecnico.pdf", "320 KB · PDF"),
                    FileRow::new("pista_original.flac", "28,4 MB · FLAC"),
                    FileRow::new("Carpeta de salida/", "5 archivos · Carpeta"),
                ];
                file_layout = draw_file_list_state(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 240.0, 90.0),
                    &files,
                    999.0,
                    Some(1),
                )?;
                let top = draw_file_list(
                    painter,
                    &theme,
                    Rect::new(0.0, 100.0, 240.0, 300.0),
                    &files,
                    0.0,
                )?;
                assert_eq!(top.scroll, 0.0);
                assert_eq!(top.visible_rows, 5);
                assert_eq!(top.content_h, 210.0);
                let empty = draw_file_list(
                    painter,
                    &theme,
                    Rect::new(0.0, 100.0, 240.0, 90.0),
                    &[],
                    0.0,
                )?;
                assert_eq!(empty.content_h, 0.0);
                Ok(())
            })
        })
        .expect("pintar FileList");
    assert_eq!(file_layout.content_h, 210.0);
    assert_eq!(file_layout.scroll, 120.0);
    assert_eq!(file_layout.visible_rows, 3);
}

#[test]
fn tabla_codigo_y_diff_devuelven_layouts_coherentes() {
    use crate::paint_target;
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(480, 360).expect("bitmap fuera de pantalla");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let theme = Theme::light();

    // Tabla: 12 filas de 24 + cabecera 26 = 314; cuerpo visible 70 -> scroll 218.
    let mut table_layout = TableLayout::default();
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let columns = vec![
                    TableColumn::fraction("Archivo", 1.0),
                    TableColumn::fixed("Peso", 60.0).right().mono(),
                    TableColumn::fixed("Reducción", 60.0).right().mono(),
                ];
                let mut table = TableSpec::new(columns);
                table.row_h = 24.0;
                table.header_h = 26.0;
                table.zebra = true;
                table.hover_row = Some(9);
                table.selected_row = Some(10);
                table.rows = (0..12)
                    .map(|i| {
                        vec![
                            format!("archivo_{i}.png"),
                            format!("{} KB", 100 + i),
                            format!("−{} %", 10 + i),
                        ]
                    })
                    .collect();
                table_layout = draw_table(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 240.0, 100.0),
                    &table,
                    999.0,
                )?;
                let top = draw_table(
                    painter,
                    &theme,
                    Rect::new(0.0, 110.0, 240.0, 360.0),
                    &table,
                    0.0,
                )?;
                assert_eq!(top.scroll, 0.0);
                assert_eq!(top.visible_rows, 12);
                // Sin columnas no falla y no pinta nada.
                let empty = draw_table(
                    painter,
                    &theme,
                    Rect::new(0.0, 110.0, 240.0, 100.0),
                    &TableSpec::new(Vec::new()),
                    0.0,
                )?;
                assert_eq!(empty.columns, 0);
                assert_eq!(empty.content_h, 0.0);
                Ok(())
            })
        })
        .expect("pintar TableView");
    assert_eq!(table_layout.content_h, 26.0 + 12.0 * 24.0);
    // Cuerpo visible = 100 - 2*2 de margen interior - 26 de cabecera = 70; 288 - 70 = 218.
    assert_eq!(table_layout.scroll, 12.0 * 24.0 - 70.0);
    assert_eq!(table_layout.columns, 3);
    assert!(table_layout.visible_rows >= 2 && table_layout.visible_rows <= 4);

    // CodeView: 10 líneas; rect 240x60 -> caben 2 líneas.
    let code = (1..=10)
        .map(|i| format!("let linea_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let mut code_layouts = [CodeViewLayout::default(); 4];
    let mut wrap_checks = (0usize, 0usize);
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                code_layouts[0] = draw_code_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 240.0, 60.0),
                    &code,
                    20,
                    Some(&[1, 10]),
                    None,
                )?;
                code_layouts[1] = draw_code_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 240.0, 60.0),
                    &code,
                    20,
                    None,
                    Some(1),
                )?;
                code_layouts[2] = draw_code_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 240.0, 300.0),
                    &code,
                    0,
                    None,
                    None,
                )?;
                code_layouts[3] = draw_code_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 240.0, 100.0),
                    "",
                    0,
                    None,
                    None,
                )?;
                // Texto con tabulador y línea larguísima (se recorta en horizontal).
                let odd = "fn main() {\n\tprintln!(\"hola\");\n\tlet x = \"una linea muy larga que supera de sobra el ancho disponible del cuadro de codigo\";\n}\n";
                let odd_layout = draw_code_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 120.0, 180.0, 100.0),
                    odd,
                    0,
                    None,
                    None,
                )?;
                assert_eq!(odd_layout.total_lines, 4);
                assert_eq!(odd_layout.visible_lines, 4);

                // wrap_text: 2 líneas máximo con elipsis; texto vacío no genera líneas.
                let wrapped = wrap_text(
                    painter,
                    "uno dos tres cuatro cinco seis siete ocho nueve diez once doce",
                    12.0,
                    400,
                    false,
                    70.0,
                    2,
                );
                assert_eq!(wrapped.len(), 2);
                assert!(wrapped[1].ends_with('…'));
                assert!(wrap_text(painter, "   ", 12.0, 400, false, 70.0, 2).is_empty());
                let broken = wrap_text(
                    painter,
                    "abcdefghijklmnopqrstuvwxyz0123456789",
                    12.0,
                    400,
                    false,
                    50.0,
                    5,
                );
                assert!(broken.len() >= 2);
                assert!(broken.iter().all(|l| !l.is_empty()));
                let explicit = wrap_text(painter, "linea uno\nlinea dos", 12.0, 400, false, 200.0, 3);
                assert_eq!(explicit.len(), 2);
                wrap_checks = (wrapped.len(), explicit.len());
                Ok(())
            })
        })
        .expect("pintar CodeView");
    assert_eq!(code_layouts[0].total_lines, 10);
    assert_eq!(code_layouts[0].visible_lines, 2);
    assert_eq!(code_layouts[0].scroll, 8);
    assert_eq!(code_layouts[1].visible_lines, 1);
    assert_eq!(code_layouts[1].scroll, 9);
    assert_eq!(code_layouts[2].visible_lines, 10);
    assert_eq!(code_layouts[2].scroll, 0);
    assert_eq!(code_layouts[3].total_lines, 0);
    assert_eq!(code_layouts[3].visible_lines, 0);
    assert_eq!(wrap_checks, (2, 2));

    // DiffView: 10 líneas; rect 260x100 sin cabecera caben 4; con cabecera 2.
    let lines: Vec<DiffLine> = (0..10)
        .map(|i| DiffLine {
            kind: match i % 3 {
                0 => DiffKind::Equal,
                1 => DiffKind::Added,
                _ => DiffKind::Removed,
            },
            text: format!("linea {i}"),
            old_line: Some(i + 1),
            new_line: Some(i + 1),
        })
        .collect();
    let plain_model = DiffModel {
        lines: lines.clone(),
        ..DiffModel::default()
    };
    let header_model = DiffModel {
        lines,
        title: Some("salida.txt".to_string()),
        show_header: true,
        show_line_numbers: true,
    };
    let mut diff_plain = DiffViewLayout::default();
    let mut diff_header = DiffViewLayout::default();
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                diff_plain = draw_diff_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 0.0, 260.0, 100.0),
                    &plain_model,
                    50,
                )?;
                diff_header = draw_diff_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 110.0, 260.0, 100.0),
                    &header_model,
                    0,
                )?;
                let empty = draw_diff_view(
                    painter,
                    &theme,
                    Rect::new(0.0, 110.0, 260.0, 100.0),
                    &DiffModel::default(),
                    0,
                )?;
                assert_eq!(empty.total_lines, 0);
                assert_eq!(empty.visible_lines, 0);
                Ok(())
            })
        })
        .expect("pintar DiffView");
    assert_eq!(diff_plain.total_lines, 10);
    assert_eq!(diff_plain.max_scroll, 6);
    assert_eq!(diff_plain.scroll, 6);
    assert_eq!(diff_plain.visible_lines, 4);
    // Con cabecera (32 DIP) el área de líneas es 60 DIP -> caben 3 líneas.
    assert_eq!(diff_header.max_scroll, 7);
    assert_eq!(diff_header.scroll, 0);
    assert_eq!(diff_header.visible_lines, 3);
}

#[test]
fn muestras_estado_vacio_y_avisos_pintan_sin_panicos() {
    use crate::paint_target;
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(480, 360).expect("bitmap fuera de pantalla");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let mut palette_height = 0.0_f32;
    let mut empty_layout = EmptyStateLayout::default();
    let mut only_action = EmptyStateLayout::default();
    let mut banner_short = 0.0_f32;
    let mut banner_long = 0.0_f32;
    let mut banner_narrow = 0.0_f32;
    for theme in [Theme::dark(), Theme::light()] {
        target
            .draw(|rt| {
                paint_target(rt, &dwrite, 1.0, |painter| {
                    draw_color_swatch(
                        painter,
                        &theme,
                        Rect::new(10.0, 10.0, 100.0, 130.0),
                        &ColorSwatch {
                            color: Rgba(0x7D, 0xD3, 0xFC, 255),
                            label: Some("Azul cielo"),
                            hex: Some("#7DD3FC"),
                            border_needed: false,
                        },
                    )?;
                    draw_color_swatch(
                        painter,
                        &theme,
                        Rect::new(120.0, 10.0, 100.0, 130.0),
                        &ColorSwatch::new(Rgba(27, 29, 35, 255)),
                    )?;
                    draw_color_swatch(
                        painter,
                        &theme,
                        Rect::new(230.0, 10.0, 60.0, 60.0),
                        &ColorSwatch::new(Rgba(255, 255, 255, 128)),
                    )?;

                    let palette = [
                        (Rgba(0x7D, 0xD3, 0xFC, 255), "#7DD3FC".to_string(), 22.0_f32),
                        (Rgba(0x86, 0xEF, 0xAC, 255), "#86EFAC".to_string(), 18.0),
                        (Rgba(0xC4, 0xB5, 0xFD, 255), "#C4B5FD".to_string(), 15.0),
                        (Rgba(0xFD, 0xE6, 0x8A, 255), "#FDE68A".to_string(), 13.0),
                        (Rgba(0xF9, 0xA8, 0xD4, 255), "#F9A8D4".to_string(), f32::NAN),
                        (Rgba(0xFC, 0xD3, 0x4D, 255), String::new(), 250.0),
                        (Rgba(0x1B, 0x1D, 0x23, 255), "#1B1D23".to_string(), 5.0),
                    ];
                    palette_height = draw_palette_grid(
                        painter,
                        &theme,
                        Rect::new(300.0, 10.0, 170.0, 200.0),
                        &palette,
                        3,
                    )?;
                    assert!((palette_height - palette_grid_height(7, 170.0, 3)).abs() < 0.01);
                    assert!((draw_palette_grid(painter, &theme, Rect::new(0.0, 0.0, 100.0, 100.0), &[], 3)? - 0.0).abs() < f32::EPSILON);

                    empty_layout = draw_empty_state(
                        painter,
                        &theme,
                        Rect::new(10.0, 150.0, 300.0, 150.0),
                        &EmptyState {
                            glyph: GLYPH_FILE,
                            title: "Sin resultados todavía",
                            description: "Prueba con otros parámetros o suelta un archivo aquí para empezar.",
                            action_label: Some("Reintentar"),
                        },
                    )?;
                    assert!(empty_layout.action_rect.is_some());
                    only_action = draw_empty_state(
                        painter,
                        &theme,
                        Rect::new(10.0, 150.0, 300.0, 150.0),
                        &EmptyState {
                            action_label: Some("Abrir"),
                            ..EmptyState::default()
                        },
                    )?;
                    assert!((only_action.content_h - 30.0).abs() < 0.01);

                    banner_short = draw_banner(
                        painter,
                        &theme,
                        Rect::new(320.0, 150.0, 140.0, 0.0),
                        BannerKind::Info,
                        "Aviso breve.",
                    )?;
                    banner_long = draw_banner(
                        painter,
                        &theme,
                        Rect::new(10.0, 305.0, 300.0, 0.0),
                        BannerKind::Warning,
                        "El archivo de salida ya existía y se ha sobrescrito. Puedes deshacer el cambio desde el historial de la herramienta o guardar una copia con otro nombre para conservar ambas versiones.",
                    )?;
                    banner_narrow = draw_banner(
                        painter,
                        &theme,
                        Rect::new(0.0, 0.0, 20.0, 0.0),
                        BannerKind::Danger,
                        "no cabe",
                    )?;
                    for kind in [
                        BannerKind::Info,
                        BannerKind::Success,
                        BannerKind::Warning,
                        BannerKind::Danger,
                    ] {
                        draw_banner(painter, &theme, Rect::new(320.0, 0.0, 120.0, 10.0), kind, "Ok")?;
                    }
                    Ok(())
                })
            })
            .expect("pintar muestras, estado vacío y avisos");
    }
    assert!(palette_height > 0.0);
    assert!(empty_layout.content_h > 60.0 && empty_layout.content_h <= 150.0);
    let button = empty_layout.action_rect.expect("botón de acción");
    assert!(button.x >= 10.0 && button.x + button.w <= 310.0);
    approx(banner_short, 34.5, 0.01);
    assert!(banner_long > banner_short && banner_long <= 67.5 + 0.01);
    assert_eq!(banner_narrow, 0.0);
    let action = only_action.action_rect.expect("botón");
    assert!((action.h - 30.0).abs() < 0.01);
}

#[test]
fn pintor_transformacion_con_escala_dibuja_y_restaura() {
    use crate::paint_target;
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(240, 120).expect("bitmap");
    let dwrite = dwrite_factory().expect("DirectWrite");
    let out = std::env::temp_dir().join(format!("dux-ui-transform-{}.png", std::process::id()));
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                painter.with_transform(2.0, 20.0, 10.0, |p| {
                    p.rounded_rect(
                        Rect::new(0.0, 0.0, 20.0, 10.0),
                        2.0,
                        Rgba(255, 255, 255, 255),
                    )?;
                    p.text(
                        "Hola",
                        Rect::new(0.0, 0.0, 40.0, 10.0),
                        TextStyle::new(8.0, 600, Rgba::WHITE, Align::Left),
                    )
                })?;
                // Tras salir, la transformación vuelve a la identidad.
                painter.rounded_rect(
                    Rect::new(150.0, 80.0, 12.0, 8.0),
                    2.0,
                    Rgba(255, 255, 255, 255),
                )
            })
        })
        .expect("dibujo");
    target.save_png(&out).expect("png");
    assert!(
        std::fs::metadata(&out)
            .map(|m| m.len() > 100)
            .unwrap_or(false),
        "el PNG de prueba debe tener contenido"
    );
    let _ = std::fs::remove_file(&out);
}

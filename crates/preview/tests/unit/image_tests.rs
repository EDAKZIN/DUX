use super::*;

#[test]
fn clamp_crop_limita_a_la_imagen() {
    assert_eq!(
        clamp_crop(CropRect::new(10, 20, 100, 50), 640, 400),
        Some(CropRect::new(10, 20, 100, 50))
    );
    assert_eq!(
        clamp_crop(CropRect::new(600, 380, 100, 50), 640, 400),
        Some(CropRect::new(600, 380, 40, 20))
    );
    assert_eq!(clamp_crop(CropRect::new(999, 999, 10, 10), 640, 400), None);
    assert_eq!(clamp_crop(CropRect::new(640, 10, 10, 10), 640, 400), None);
    assert_eq!(clamp_crop(CropRect::new(10, 10, 0, 10), 640, 400), None);
    assert_eq!(clamp_crop(CropRect::new(700, 10, 10, 10), 640, 400), None);
    assert_eq!(clamp_crop(CropRect::new(10, 10, 10, 10), 0, 0), None);
}

#[test]
fn recortes_por_defecto_y_centrados() {
    assert_eq!(default_crop(1000, 500), CropRect::new(100, 50, 800, 400));
    assert_eq!(default_crop(1, 1), CropRect::new(0, 0, 1, 1));
    assert_eq!(default_crop(3, 4), CropRect::new(0, 0, 2, 3));
    assert_eq!(
        center_crop(200, 100, 1000, 500),
        CropRect::new(400, 200, 200, 100)
    );
    // Un tamaño mayor que la imagen se limita a la imagen.
    assert_eq!(
        center_crop(2000, 900, 640, 400),
        CropRect::new(0, 0, 640, 400)
    );
    assert_eq!(min_crop_side(640, 400), 8);
    assert_eq!(min_crop_side(5, 100), 5);
    assert_eq!(min_crop_side(0, 100), 1);
}

#[test]
fn rectangulo_con_relacion_centrado_en_la_imagen() {
    // Cuadrado máximo dentro de 1920x1080, centrado en el centro de la imagen.
    let square = ratio_rect_centered(1920, 1080, (960.0, 540.0), 1.0);
    assert_eq!(square, CropRect::new(420, 0, 1080, 1080));
    // 16:9 dentro de una imagen cuadrada.
    let wide = ratio_rect_centered(800, 800, (400.0, 400.0), 16.0 / 9.0);
    assert_eq!((wide.x, wide.w), (0, 800));
    assert!((wide.y as f32 - 175.0).abs() <= 1.0);
    assert!((wide.h as f32 - 450.0).abs() <= 1.0);
    // 4:3 en 1600x900 centrado: manda el alto.
    let classic = ratio_rect_centered(1600, 900, (800.0, 450.0), 4.0 / 3.0);
    assert_eq!(classic, CropRect::new(200, 0, 1200, 900));
    // Centro desplazado hacia una esquina: el rect se limita por la distancia al borde.
    let shifted = ratio_rect_centered(1000, 1000, (100.0, 500.0), 1.0);
    assert!(shifted.x == 0 && shifted.w <= 200 && shifted.h <= 200);
    assert!(shifted.x + shifted.w <= 1000 && shifted.y + shifted.h <= 1000);
    // Relación inválida: toda la imagen.
    let full = ratio_rect_centered(640, 400, (320.0, 200.0), f32::NAN);
    assert_eq!(full, CropRect::new(0, 0, 640, 400));
}

#[test]
fn aplicar_relacion_mantiene_el_centro_y_la_proporcion() {
    let crop = CropRect::new(100, 100, 400, 400);
    let wide = apply_ratio(crop, 1600, 900, 16.0 / 9.0);
    assert!(wide.x + wide.w <= 1600 && wide.y + wide.h <= 900);
    assert!((wide.w as f32 / wide.h as f32 - 16.0 / 9.0).abs() < 0.02);
    // El centro no se aleja más de 1 px del original.
    let (cx0, cy0) = (
        crop.x as f32 + crop.w as f32 / 2.0,
        crop.y as f32 + crop.h as f32 / 2.0,
    );
    let (cx1, cy1) = (
        wide.x as f32 + wide.w as f32 / 2.0,
        wide.y as f32 + wide.h as f32 / 2.0,
    );
    assert!((cx0 - cx1).abs() <= 1.0 && (cy0 - cy1).abs() <= 1.0);
}

#[test]
fn mover_recorte_limita_a_la_imagen() {
    let crop = CropRect::new(10, 10, 100, 50);
    assert_eq!(
        move_crop(crop, 20, -5, 400, 300),
        CropRect::new(30, 5, 100, 50)
    );
    assert_eq!(
        move_crop(crop, -50, -50, 400, 300),
        CropRect::new(0, 0, 100, 50)
    );
    assert_eq!(
        move_crop(crop, 500, 500, 400, 300),
        CropRect::new(300, 250, 100, 50)
    );
}

#[test]
fn pasos_numericos_libres() {
    let crop = CropRect::new(100, 80, 300, 200);
    let x = step_crop(crop, CropField::X, 10, 640, 480, None);
    assert_eq!(x, CropRect::new(110, 80, 300, 200));
    let x_max = step_crop(
        CropRect::new(330, 80, 300, 200),
        CropField::X,
        50,
        640,
        480,
        None,
    );
    assert_eq!(x_max.x, 340);
    let y_min = step_crop(crop, CropField::Y, -100, 640, 480, None);
    assert_eq!(y_min.y, 0);
    let w = step_crop(crop, CropField::Width, 40, 640, 480, None);
    assert_eq!((w.w, w.h), (340, 200));
    let w_min = step_crop(
        CropRect::new(0, 0, 12, 100),
        CropField::Width,
        -100,
        640,
        480,
        None,
    );
    assert_eq!(w_min.w, 8);
    let w_max = step_crop(
        CropRect::new(600, 0, 40, 100),
        CropField::Width,
        100,
        640,
        480,
        None,
    );
    assert_eq!(w_max.w, 40); // ya toca el borde derecho
    let h = step_crop(crop, CropField::Height, 30, 640, 480, None);
    assert_eq!((h.w, h.h), (300, 230));
    let h_max = step_crop(
        CropRect::new(0, 400, 100, 80),
        CropField::Height,
        100,
        640,
        480,
        None,
    );
    assert_eq!(h_max.h, 80);
}

#[test]
fn pasos_numericos_con_relacion_fija() {
    let crop = CropRect::new(100, 80, 300, 200);
    // 1:1 -> el ancho manda y el alto se iguala.
    let square = step_crop(crop, CropField::Width, 20, 640, 480, Some(1.0));
    assert_eq!((square.x, square.y), (100, 80));
    assert_eq!((square.w, square.h), (320, 320));
    // El límite por altura (480 - 80 = 400) recorta el ancho.
    let limited = step_crop(crop, CropField::Width, 500, 640, 480, Some(1.0));
    assert_eq!((limited.w, limited.h), (400, 400));
    // El alto manda y el ancho se deriva.
    let tall = step_crop(crop, CropField::Height, 50, 640, 480, Some(1.0));
    assert_eq!((tall.w, tall.h), (250, 250));
    // 4:3
    let classic = step_crop(crop, CropField::Width, 100, 640, 480, Some(4.0 / 3.0));
    assert_eq!(classic.w, 400);
    assert!((classic.h as i32 - 300).abs() <= 1);
    // Mínimo: no baja de 8 px.
    let tiny = step_crop(
        CropRect::new(0, 0, 10, 10),
        CropField::Height,
        -100,
        640,
        480,
        Some(1.0),
    );
    assert!(tiny.w >= 8 && tiny.h >= 8);
}

#[test]
fn redimensionar_libre_desde_cada_tirador() {
    let start = CropRect::new(100, 100, 200, 100);
    // SE: mueve borde derecho e inferior.
    assert_eq!(
        resize_crop(start, Handle8::SE, (350.0, 260.0), 640, 480, None),
        CropRect::new(100, 100, 250, 160)
    );
    // NW: mueve borde izquierdo y superior.
    assert_eq!(
        resize_crop(start, Handle8::NW, (60.0, 70.0), 640, 480, None),
        CropRect::new(60, 70, 240, 130)
    );
    // NE: derecha y superior.
    assert_eq!(
        resize_crop(start, Handle8::NE, (340.0, 80.0), 640, 480, None),
        CropRect::new(100, 80, 240, 120)
    );
    // SW: izquierda e inferior.
    assert_eq!(
        resize_crop(start, Handle8::SW, (80.0, 250.0), 640, 480, None),
        CropRect::new(80, 100, 220, 150)
    );
    // E, W, N, S.
    assert_eq!(
        resize_crop(start, Handle8::E, (150.0, 0.0), 640, 480, None),
        CropRect::new(100, 100, 50, 100)
    );
    assert_eq!(
        resize_crop(start, Handle8::W, (150.0, 0.0), 640, 480, None),
        CropRect::new(150, 100, 150, 100)
    );
    assert_eq!(
        resize_crop(start, Handle8::S, (0.0, 180.0), 640, 480, None),
        CropRect::new(100, 100, 200, 80)
    );
    assert_eq!(
        resize_crop(start, Handle8::N, (0.0, 120.0), 640, 480, None),
        CropRect::new(100, 120, 200, 80)
    );
}

#[test]
fn redimensionar_libre_limita_bordes_y_minimo() {
    let start = CropRect::new(100, 100, 200, 100);
    // Más allá de la imagen.
    assert_eq!(
        resize_crop(start, Handle8::SE, (9_999.0, 9_999.0), 640, 480, None),
        CropRect::new(100, 100, 540, 380)
    );
    assert_eq!(
        resize_crop(start, Handle8::NW, (-50.0, -50.0), 640, 480, None),
        CropRect::new(0, 0, 300, 200)
    );
    // Por debajo del mínimo (8 px).
    assert_eq!(
        resize_crop(start, Handle8::E, (100.0, 0.0), 640, 480, None),
        CropRect::new(100, 100, 8, 100)
    );
    assert_eq!(
        resize_crop(start, Handle8::N, (0.0, 300.0), 640, 480, None),
        CropRect::new(100, 192, 200, 8)
    );
    // Un recorte inicial más pequeño que el mínimo no puede encogerse más.
    let tiny = CropRect::new(10, 10, 4, 4);
    assert_eq!(
        resize_crop(tiny, Handle8::SE, (10.0, 10.0), 640, 480, None),
        CropRect::new(10, 10, 4, 4)
    );
    // Valores no finitos no producen pánico.
    let nan = resize_crop(
        start,
        Handle8::SE,
        (f32::NAN, f32::INFINITY),
        640,
        480,
        None,
    );
    assert!(nan.w >= 8 && nan.h >= 8 && nan.x + nan.w <= 640 && nan.y + nan.h <= 480);
}

#[test]
fn redimensionar_con_relacion_conserva_proporcion() {
    // Cuadrado anclado en la esquina superior izquierda.
    let start = CropRect::new(0, 0, 100, 100);
    let grown = resize_crop(start, Handle8::SE, (200.0, 150.0), 400, 300, Some(1.0));
    assert_eq!((grown.x, grown.y), (0, 0));
    assert!((grown.w as i32 - grown.h as i32).abs() <= 1);
    assert!(grown.w >= 200 && grown.x + grown.w <= 400 && grown.y + grown.h <= 300);

    // SE más allá del borde inferior: manda la altura disponible.
    let clamped = resize_crop(start, Handle8::SE, (390.0, 290.0), 400, 300, Some(1.0));
    assert_eq!(
        (clamped.x, clamped.y, clamped.w, clamped.h),
        (0, 0, 300, 300)
    );

    // SW: ancla la esquina derecha.
    let start = CropRect::new(100, 100, 100, 100);
    let sw = resize_crop(start, Handle8::SW, (-50.0, 150.0), 400, 300, Some(1.0));
    assert!((sw.x + sw.w) as i32 == 200);
    assert_eq!(sw.y, 100);
    assert!((sw.w as i32 - sw.h as i32).abs() <= 1);
    assert!(sw.w >= 150);

    // NE: ancla la esquina inferior izquierda.
    let ne = resize_crop(start, Handle8::NE, (180.0, 30.0), 400, 300, Some(1.0));
    assert_eq!((ne.x, (ne.y + ne.h) as u32), (100, 200));
    assert!((ne.w as i32 - ne.h as i32).abs() <= 1);
    assert!(ne.w >= 80);

    // Tirador E con relación 2:1: ancho manda y el alto se centra en el eje Y.
    let wide = resize_crop(start, Handle8::E, (300.0, 0.0), 400, 300, Some(2.0));
    assert_eq!(wide.x, 100);
    assert_eq!(wide.w, 200);
    assert_eq!(wide.h, 100);
    assert_eq!(wide.y, 100);

    // Tirador S con relación 2:1: alto manda y el ancho se centra en el eje X.
    let tall = resize_crop(
        CropRect::new(100, 50, 100, 50),
        Handle8::S,
        (0.0, 250.0),
        400,
        300,
        Some(2.0),
    );
    assert!((tall.h as i32 - 200).abs() <= 1);
    assert!((tall.w as i32 - 400).abs() <= 1 || tall.w <= 400);
    assert_eq!(tall.x, 0);
    assert_eq!(tall.y, 50);
    assert!(tall.x + tall.w <= 400 && tall.y + tall.h <= 300);

    // Siempre dentro de la imagen y con proporción razonable.
    for handle in [
        Handle8::N,
        Handle8::S,
        Handle8::E,
        Handle8::W,
        Handle8::NE,
        Handle8::NW,
        Handle8::SE,
        Handle8::SW,
    ] {
        for pointer in [(-500.0, -500.0), (9999.0, 9999.0), (200.0, 150.0)] {
            let r = resize_crop(start, handle, pointer, 400, 300, Some(4.0 / 3.0));
            assert!(r.w >= 1 && r.h >= 1);
            assert!(
                r.x + r.w <= 400 && r.y + r.h <= 300,
                "{handle:?} {pointer:?} -> {r:?}"
            );
            if r.w > 12 && r.h > 12 {
                let ratio = r.w as f32 / r.h as f32;
                assert!(
                    (ratio - 4.0 / 3.0).abs() < 0.05,
                    "{handle:?} {pointer:?} -> {r:?}"
                );
            }
        }
    }
}

#[test]
fn hit_test_de_los_ocho_tiradores() {
    let rect = Rect::new(100.0, 100.0, 200.0, 100.0);
    assert_eq!(hit_handle(rect, 102.0, 101.0), Some(Handle8::NW));
    assert_eq!(hit_handle(rect, 299.0, 102.0), Some(Handle8::NE));
    assert_eq!(hit_handle(rect, 100.0, 199.0), Some(Handle8::SW));
    assert_eq!(hit_handle(rect, 300.0, 200.0), Some(Handle8::SE));
    assert_eq!(hit_handle(rect, 200.0, 101.0), Some(Handle8::N));
    assert_eq!(hit_handle(rect, 199.0, 199.0), Some(Handle8::S));
    assert_eq!(hit_handle(rect, 101.0, 150.0), Some(Handle8::W));
    assert_eq!(hit_handle(rect, 299.0, 151.0), Some(Handle8::E));
    // Centro y exterior: sin tirador.
    assert_eq!(hit_handle(rect, 200.0, 150.0), None);
    assert_eq!(hit_handle(rect, 400.0, 150.0), None);
    assert_eq!(hit_handle(rect, f32::NAN, 150.0), None);
}

#[test]
fn texto_de_relacion_reduce_por_mcd() {
    assert_eq!(aspect_text(1920, 1080), "16:9");
    assert_eq!(aspect_text(640, 400), "8:5");
    assert_eq!(aspect_text(50, 50), "1:1");
    assert_eq!(aspect_text(0, 100), "—");
}

#[test]
fn relaciones_predefinidas() {
    assert_eq!(RatioPreset::Free.ratio(800, 600), None);
    assert_eq!(RatioPreset::Square.ratio(800, 600), Some(1.0));
    assert_eq!(RatioPreset::R4x3.ratio(800, 600), Some(4.0 / 3.0));
    assert_eq!(RatioPreset::R16x9.ratio(800, 600), Some(16.0 / 9.0));
    assert_eq!(RatioPreset::Original.ratio(800, 600), Some(800.0 / 600.0));
    for preset in RatioPreset::ALL {
        assert_eq!(RatioPreset::from_index(preset.index()), Some(preset));
    }
    assert_eq!(RatioPreset::from_index(99), None);
}

#[test]
fn colocacion_de_imagen_ajustada_y_con_zoom() {
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let (layout, zoom, pan) = place_image(viewport, 800, 600, 1.0, (0.0, 0.0));
    assert_eq!(zoom, 1.0);
    assert_eq!(pan, (0.0, 0.0));
    assert_eq!(layout.view, Rect::new(8.0, 8.0, 384.0, 284.0));
    let expected_scale = (384.0_f32 / 800.0).min(284.0 / 600.0);
    assert!((layout.scale - expected_scale).abs() < 1e-5);
    // Imagen centrada en la zona útil.
    let disp_w = 800.0 * layout.scale;
    let disp_h = 600.0 * layout.scale;
    assert!((layout.origin.0 + disp_w / 2.0 - (8.0 + 384.0 / 2.0)).abs() < 0.01);
    assert!((layout.origin.1 + disp_h / 2.0 - (8.0 + 284.0 / 2.0)).abs() < 0.01);

    // Zoom 2x: la escala se duplica y un pan enorme se limita a los bordes.
    let (zoomed, zoom, pan) = place_image(viewport, 800, 600, 2.0, (99_999.0, -99_999.0));
    assert_eq!(zoom, 2.0);
    assert!((zoomed.scale - expected_scale * 2.0).abs() < 1e-5);
    let disp = (800.0 * zoomed.scale, 600.0 * zoomed.scale);
    let max_x = (disp.0 - zoomed.view.w) / 2.0;
    let max_y = (disp.1 - zoomed.view.h) / 2.0;
    assert!((pan.0 - max_x).abs() < 0.01);
    assert!((pan.1 + max_y).abs() < 0.01);
    // Borde izquierdo de la imagen alineado con el de la zona útil.
    assert!((zoomed.origin.0 - zoomed.view.x).abs() < 0.01);
    assert!((zoomed.origin.1 + disp.1 - (zoomed.view.y + zoomed.view.h)).abs() < 0.01);

    // Zoom fuera de rango o no finito se limita.
    let (_, z_low, _) = place_image(viewport, 800, 600, 0.0001, (0.0, 0.0));
    assert_eq!(z_low, MIN_ZOOM);
    let (_, z_nan, p_nan) = place_image(viewport, 800, 600, f32::NAN, (f32::NAN, f32::INFINITY));
    assert_eq!(z_nan, 1.0);
    assert_eq!(p_nan, (0.0, 0.0));
}

#[test]
fn pantalla_a_pixeles_originales() {
    let layout = ImageLayout {
        view: Rect::new(10.0, 10.0, 380.0, 280.0),
        clip: Rect::new(0.0, 0.0, 400.0, 300.0),
        scale: 0.5,
        origin: (50.0, 40.0),
    };
    assert_eq!(screen_to_image(50.0, 40.0, &layout), (0.0, 0.0));
    assert_eq!(screen_to_image(150.0, 140.0, &layout), (200.0, 200.0));
    // Escala patológica no divide entre cero.
    let zero = ImageLayout {
        scale: 0.0,
        ..layout
    };
    let (x, y) = screen_to_image(50.0, 40.0, &zero);
    assert_eq!((x, y), (0.0, 0.0));
}

#[test]
fn posiciones_de_tiradores_coinciden_con_el_rectangulo() {
    let rect = Rect::new(10.0, 20.0, 100.0, 60.0);
    let positions = handle_positions(rect);
    assert_eq!(positions.len(), 8);
    assert_eq!(positions[0], (Handle8::NW, (10.0, 20.0), true));
    assert_eq!(positions[3], (Handle8::SE, (110.0, 80.0), true));
    assert_eq!(positions[4], (Handle8::N, (60.0, 20.0), false));
    assert_eq!(positions[7], (Handle8::E, (110.0, 50.0), false));
}

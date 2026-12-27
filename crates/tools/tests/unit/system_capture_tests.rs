use super::*;

#[test]
fn conversion_de_lparam_y_colores() {
    let packed = LPARAM(((300i32 & 0xFFFF) | ((200i32 & 0xFFFF) << 16)) as isize);
    assert_eq!(lparam_xy(packed), (300, 200));
    assert_eq!(lparam_xy(LPARAM(0)), (0, 0));
    // Coordenadas negativas (fuera del cliente) en complemento a dos de 16 bits.
    let neg_x = LPARAM(((-5i32 & 0xFFFF) | ((7i32 & 0xFFFF) << 16)) as isize);
    assert_eq!(lparam_xy(neg_x), (-5, 7));

    assert_eq!(rgb_hex([0, 255, 136]), "#00FF88");
    assert_eq!(colorref([0x12, 0x34, 0x56]).0, 0x0056_3412);
    // COLORREF usa BGR: R en el byte bajo, B en el tercero.
    assert_eq!(colorref([255, 128, 0]).0, 0x0000_80FF);
}

#[test]
fn colocacion_de_etiquetas_dentro_de_pantalla() {
    // Cabe a la derecha y debajo.
    let screen = (1000, 800);
    let size = (120, 40);
    assert_eq!(place_near((100, 100), size, screen, 8, 20), (120, 120));
    // Cerca del borde derecho: salta a la izquierda.
    assert_eq!(place_near((950, 100), size, screen, 8, 20), (810, 120));
    // Cerca del borde inferior: salta arriba.
    assert_eq!(place_near((100, 780), size, screen, 8, 20), (120, 720));
    // Esquina inferior derecha: izquierda y arriba.
    assert_eq!(place_near((990, 790), size, screen, 8, 20), (850, 730));
    // Caja más grande que la pantalla: se queda en el margen.
    assert_eq!(place_near((50, 50), (2000, 40), screen, 8, 20), (8, 70));
    assert_eq!(place_near((50, 50), (120, 900), screen, 8, 20), (70, 8));
}

#[test]
fn pixel_y_recorte_sobre_captura_sintetica() {
    // Monitor de 2x2 con píxeles BGRA: rojo, verde, azul y blanco.
    let screen = FrozenScreen {
        origin_x: -10,
        origin_y: 5,
        width: 2,
        height: 2,
        dpi: 144,
        pixels: vec![
            0, 0, 255, 255, // (0, 0) rojo
            0, 255, 0, 255, // (1, 0) verde
            255, 0, 0, 255, // (0, 1) azul
            255, 255, 255, 255, // (1, 1) blanco
        ],
    };
    assert_eq!(screen.pixel(0, 0), Some([255, 0, 0]));
    assert_eq!(screen.pixel(1, 0), Some([0, 255, 0]));
    assert_eq!(screen.pixel(0, 1), Some([0, 0, 255]));
    assert_eq!(screen.pixel(1, 1), Some([255, 255, 255]));
    assert_eq!(screen.pixel(-1, 0), None);
    assert_eq!(screen.pixel(2, 0), None);
    assert_eq!(screen.pixel(0, 2), None);
    assert_eq!(screen.pixel_clamped(99, -4), [0, 255, 0]);
    assert_eq!(screen.pixel_clamped(1, 99), [255, 255, 255]);

    let cropped = screen.crop_rgb(0, 0, 2, 1);
    assert_eq!((cropped.width(), cropped.height()), (2, 1));
    assert_eq!(cropped.get_pixel(0, 0).0, [255, 0, 0]);
    assert_eq!(cropped.get_pixel(1, 0).0, [0, 255, 0]);
    // Recorte que sobresale: se sujeta al monitor.
    let clamped = screen.crop_rgb(1, 1, 10, 10);
    assert_eq!((clamped.width(), clamped.height()), (1, 1));
    assert_eq!(clamped.get_pixel(0, 0).0, [255, 255, 255]);
    let empty = screen.crop_rgb(5, 5, 3, 3);
    assert_eq!((empty.width(), empty.height()), (0, 0));
}

#[test]
fn escala_por_dpi() {
    assert!((ui_scale(96) - 1.0).abs() < f32::EPSILON);
    assert!((ui_scale(0) - 1.0).abs() < f32::EPSILON);
    assert!((ui_scale(72) - 1.0).abs() < f32::EPSILON);
    assert!((ui_scale(120) - 1.25).abs() < 1e-6);
    assert!((ui_scale(144) - 1.5).abs() < 1e-6);
    assert!((ui_scale(192) - 2.0).abs() < 1e-6);
    assert!((ui_scale(240) - 2.5).abs() < 1e-6);
    assert!((ui_scale(480) - 3.0).abs() < 1e-6);
    assert_eq!(scaled(0, 2.0), 0);
    assert_eq!(scaled(10, 1.0), 10);
    assert_eq!(scaled(10, 1.5), 15);
    assert_eq!(scaled(1, 0.1), 1);
    assert_eq!(scaled(15, 2.0), 30);
}

#[test]
fn normalizacion_y_solapes_de_rectangulos() {
    assert_eq!(rect_from_points((30, 50), (10, 20)), (10, 20, 30, 50));
    assert_eq!(rect_from_points((10, 20), (30, 50)), (10, 20, 30, 50));
    assert_eq!(rect_from_points((5, 5), (5, 5)), (5, 5, 5, 5));
    let a = (0, 0, 10, 10);
    assert!(overlaps(a, (5, 5, 15, 15)));
    assert!(overlaps(a, (9, 9, 11, 11)));
    // Tocarse en el borde no cuenta como solaparse.
    assert!(!overlaps(a, (10, 0, 20, 10)));
    assert!(!overlaps(a, (0, 10, 10, 20)));
    assert!(!overlaps(a, (-10, -10, 0, 0)));
}

#[test]
fn bandas_de_atenuado_fuera_del_hueco() {
    let bands = dim_bands((100, 100, 300, 200), 400, 300);
    assert_eq!(
        bands,
        vec![
            (0, 0, 400, 100),
            (0, 200, 400, 300),
            (0, 100, 100, 200),
            (300, 100, 400, 200),
        ]
    );
    let area: i32 = bands.iter().map(|b| (b.2 - b.0) * (b.3 - b.1)).sum();
    assert_eq!(area, 400 * 300 - 200 * 100);
    for band in &bands {
        assert!(!overlaps(*band, (100, 100, 300, 200)));
    }
    // Hueco que cubre todo el monitor: no hay nada que atenuar.
    assert!(dim_bands((0, 0, 400, 300), 400, 300).is_empty());
    // Hueco fuera de la pantalla: se atenúa todo.
    assert_eq!(
        dim_bands((500, 500, 600, 600), 400, 300),
        vec![(0, 0, 400, 300)]
    );
    // Hueco parcialmente fuera: se sujeta a la pantalla.
    assert_eq!(
        dim_bands((-20, -20, 100, 100), 400, 300),
        vec![(0, 100, 400, 300), (100, 0, 400, 100)]
    );
    // Pantalla sin tamaño: sin bandas.
    assert!(dim_bands((0, 0, 10, 10), 0, 300).is_empty());
}

#[test]
fn colocacion_de_pildora_fija_arriba() {
    assert_eq!(place_top_center((1000, 800), (300, 60), 16), (350, 16));
    assert_eq!(place_top_center((1000, 800), (120, 40), 0), (440, 0));
    // Más ancha que la pantalla: queda pegada al margen izquierdo.
    assert_eq!(place_top_center((200, 100), (300, 60), 16), (16, 16));
    let (x, y) = place_top_center((1024, 768), (200, 50), 16);
    assert_eq!((x, y), (412, 16));
    assert!(x >= 16 && x + 200 <= 1024 - 16 && y == 16);
}

#[test]
fn colocacion_junto_a_un_rectangulo() {
    let screen = (1000, 800);
    let size = (120, 50);
    // Cabe a la derecha.
    assert_eq!(
        place_beside_rect((100, 100, 300, 200), size, screen, 12, 10),
        (310, 100)
    );
    // Pegado al borde derecho: salta a la izquierda.
    assert_eq!(
        place_beside_rect((700, 100, 980, 200), size, screen, 12, 10),
        (570, 100)
    );
    // Rectángulo que ocupa toda la pantalla: la píldora queda dentro con margen.
    let (x, y) = place_beside_rect((0, 0, 1000, 800), size, screen, 12, 10);
    assert_eq!((x, y), (1000 - 120 - 12, 12));
    assert!(x >= 12 && y >= 12 && x + 120 <= 1000 - 12 && y + 50 <= 800 - 12);
    // Rectángulo abajo del todo: la píldora va encima sin salirse ni pisarlo.
    let (x, y) = place_beside_rect((300, 740, 700, 790), size, screen, 12, 10);
    assert_eq!((x, y), (300, 680));
    assert!(!overlaps((x, y, x + 120, y + 50), (300, 740, 700, 790)));
}

#[test]
fn eleccion_de_posicion_evitando_obstaculos() {
    let screen = (1000, 800);
    let size = (100, 40);
    // Primer candidato dentro de pantalla.
    assert_eq!(
        choose_position(&[(800, 20), (50, 50)], size, screen, 12, &[]),
        (800, 20)
    );
    // El primero se sale; el segundo cabe.
    assert_eq!(
        choose_position(&[(950, 10), (50, 50)], size, screen, 12, &[]),
        (50, 50)
    );
    // El primero cabe pero pisa el obstáculo; se elige el segundo.
    let avoid = (40, 40, 160, 100);
    assert_eq!(
        choose_position(&[(50, 50), (300, 50)], size, screen, 12, &[avoid]),
        (300, 50)
    );
    // Todos pisan el obstáculo: se queda con el primero que cabe en pantalla.
    assert_eq!(
        choose_position(&[(50, 50), (60, 60)], size, screen, 12, &[avoid]),
        (50, 50)
    );
    // Ninguno cabe: se sujeta a los márgenes.
    assert_eq!(
        choose_position(&[(950, 790)], size, screen, 12, &[]),
        (1000 - 100 - 12, 800 - 40 - 12)
    );
    // Sin candidatos: margen superior izquierdo.
    assert_eq!(choose_position(&[], size, screen, 12, &[]), (12, 12));
}

#[test]
fn colocacion_debajo_o_encima_de_la_lupa() {
    let screen = (1920, 1080);
    let size = (300, 100);
    // Cabe debajo de la lupa.
    assert_eq!(
        place_below_or_above((500, 500, 620, 620), size, screen, 12, 8),
        (500, 628)
    );
    // No cabe debajo: se coloca encima.
    assert_eq!(
        place_below_or_above((500, 900, 620, 1020), size, screen, 12, 8),
        (500, 792)
    );
    // Cerca del borde derecho: la etiqueta se sujeta al margen.
    assert_eq!(
        place_below_or_above((1800, 500, 1900, 620), size, screen, 12, 8),
        (1920 - 300 - 12, 628)
    );
    // Etiqueta más grande que la pantalla: queda en el margen superior izquierdo.
    assert_eq!(
        place_below_or_above((0, 10, 50, 60), size, (200, 150), 12, 8),
        (12, 12)
    );
}

#[test]
fn rejilla_adaptativa_con_contraste() {
    // Sobre blanco la línea se oscurece; sobre negro se aclara; en ambos casos conserva contraste.
    let over_white = grid_color([255, 255, 255]);
    assert!(
        over_white.iter().all(|&c| c < 255 && c > 140),
        "{over_white:?}"
    );
    let over_black = grid_color([0, 0, 0]);
    assert!(
        over_black.iter().all(|&c| c > 0 && c < 140),
        "{over_black:?}"
    );
    // La línea mantiene el tono dominante de la celda.
    let reddish = grid_color([200, 40, 40]);
    assert!(
        reddish[0] > reddish[1] && reddish[0] > reddish[2],
        "{reddish:?}"
    );
    let greenish = grid_color([20, 200, 40]);
    assert!(
        greenish[1] > greenish[0] && greenish[1] > greenish[2],
        "{greenish:?}"
    );
}

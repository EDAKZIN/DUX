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

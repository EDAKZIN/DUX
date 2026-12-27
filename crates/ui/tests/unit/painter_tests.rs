use super::*;

#[test]
fn sparkline_normaliza_entre_cero_y_maximo() {
    let heights = sparkline_heights(&[0.0, 5.0, 10.0], 10, 20.0);
    assert_eq!(heights, vec![2.0, 10.0, 20.0]);
}

#[test]
fn sparkline_usa_minimo_y_maximo_y_recorta_lo_antiguo() {
    // Con valores negativos el mínimo es el mínimo real.
    let heights = sparkline_heights(&[-10.0, 0.0, 10.0], 10, 20.0);
    assert_eq!(heights, vec![2.0, 10.0, 20.0]);
    // Solo caben dos barras: se quedan las muestras más recientes.
    let heights = sparkline_heights(&[10.0, 0.0, 5.0], 2, 20.0);
    assert_eq!(heights, vec![2.0, 20.0]);
}

#[test]
fn sparkline_constante_invalida_y_vacia() {
    assert!(sparkline_heights(&[], 4, 20.0).is_empty());
    assert!(sparkline_heights(&[f32::NAN, f32::INFINITY], 4, 20.0).is_empty());
    assert!(sparkline_heights(&[1.0], 0, 20.0).is_empty());
    // Un valor constante positivo se normaliza contra 0 (barra llena).
    assert_eq!(sparkline_heights(&[3.0, 3.0], 4, 20.0), vec![20.0, 20.0]);
    // Todo ceros no divide por cero: altura mínima.
    assert_eq!(sparkline_heights(&[0.0, 0.0], 4, 20.0), vec![2.0, 2.0]);
    // Altura menor que 2 DIP: nunca se sale del rectángulo.
    assert_eq!(sparkline_heights(&[0.0, 1.0], 4, 1.0), vec![1.0, 1.0]);
}

/// PNG 4×4 rojo generado con GDI+ (firma, IHDR, IDAT y IEND).
const PNG_ROJO: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 6, 0,
    0, 0, 169, 241, 158, 126, 0, 0, 0, 1, 115, 82, 71, 66, 0, 174, 206, 28, 233, 0, 0, 0, 4, 103,
    65, 77, 65, 0, 0, 177, 143, 11, 252, 97, 5, 0, 0, 0, 9, 112, 72, 89, 115, 0, 0, 14, 195, 0, 0,
    14, 195, 1, 199, 111, 168, 100, 0, 0, 0, 18, 73, 68, 65, 84, 24, 87, 99, 184, 163, 97, 243, 31,
    25, 51, 144, 46, 0, 0, 194, 120, 35, 241, 162, 64, 185, 43, 0, 0, 0, 0, 73, 69, 78, 68, 174,
    66, 96, 130,
];

#[test]
fn image_decodifica_png_y_falla_sin_romper() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // WIC necesita COM en el hilo; si ya estaba inicializado el resultado se ignora.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(48, 48) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let valida = target.draw(|rt| {
        crate::paint_target(rt, &dwrite, 1.0, |painter| {
            painter.image(Rect::new(4.0, 4.0, 40.0, 40.0), 8.0, PNG_ROJO)
        })
    });
    assert!(valida.is_ok(), "PNG valido: {valida:?}");
    let invalida = target.draw(|rt| {
        crate::paint_target(rt, &dwrite, 1.0, |painter| {
            painter.image(Rect::new(4.0, 4.0, 40.0, 40.0), 0.0, &[1, 2, 3, 4])
        })
    });
    assert!(invalida.is_err(), "bytes invalidos: {invalida:?}");
}

#[test]
fn decode_image_scaled_reduce_al_lado_maximo() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // El PNG de prueba es 4x4: sin recorte conserva su tamaño y con max_side=2 se reduce.
    let entera = decode_image_scaled(PNG_ROJO, 320).expect("PNG valido");
    assert_eq!((entera.width(), entera.height()), (4, 4));
    let pequena = decode_image_scaled(PNG_ROJO, 2).expect("PNG reducido");
    assert_eq!((pequena.width(), pequena.height()), (2, 2));
    assert!(decode_image_scaled(&[1, 2, 3, 4], 320).is_none());
    assert!(decode_image_scaled(PNG_ROJO, 0).is_none());
}

#[test]
fn rect_contiene_solo_su_interior() {
    let rect = Rect::new(10.0, 20.0, 30.0, 40.0);
    assert!(rect.contains(10.0, 20.0));
    assert!(rect.contains(39.9, 59.9));
    assert!(!rect.contains(40.0, 30.0));
    assert!(!rect.contains(15.0, 60.0));
}

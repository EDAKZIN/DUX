use super::*;
use image::{Rgba, RgbaImage};

#[test]
fn sanitizar_paginas_quita_invalidas_y_duplicadas_sin_cambiar_el_orden() {
    assert_eq!(sanitize_pages(&[2, 0, 2, 5, 1], 4), vec![2, 0, 1]);
    assert_eq!(sanitize_pages(&[], 4), Vec::<usize>::new());
    assert_eq!(sanitize_pages(&[9, 8], 4), Vec::<usize>::new());
    assert_eq!(sanitize_pages(&[3, 1], 4), vec![3, 1]);
}

#[test]
fn rotar_png_cambia_las_dimensiones_y_conserva_los_pixeles() {
    // Imagen de 2x1: A rojo a la izquierda, B azul a la derecha.
    let mut source = RgbaImage::new(2, 1);
    source.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    source.put_pixel(1, 0, Rgba([0, 0, 255, 255]));

    let decode = |quarter: u8| {
        let png = rotate_png(&source, quarter).expect("png");
        let image = image::load_from_memory(&png)
            .expect("decodifica")
            .to_rgba8();
        (image, png)
    };

    let (r0, png0) = decode(0);
    assert_eq!(r0.dimensions(), (2, 1));
    assert_eq!(r0.get_pixel(0, 0), &Rgba([255, 0, 0, 255]));
    assert_eq!(r0.get_pixel(1, 0), &Rgba([0, 0, 255, 255]));
    assert_eq!(crate::media::png_dimensions(&png0), Some((2, 1)));

    // 90° horario: A arriba, B abajo (1x2).
    let (r1, _) = decode(1);
    assert_eq!(r1.dimensions(), (1, 2));
    assert_eq!(r1.get_pixel(0, 0), &Rgba([255, 0, 0, 255]));
    assert_eq!(r1.get_pixel(0, 1), &Rgba([0, 0, 255, 255]));

    // 180°: B a la izquierda, A a la derecha.
    let (r2, _) = decode(2);
    assert_eq!(r2.dimensions(), (2, 1));
    assert_eq!(r2.get_pixel(0, 0), &Rgba([0, 0, 255, 255]));
    assert_eq!(r2.get_pixel(1, 0), &Rgba([255, 0, 0, 255]));

    // 270° horario: B arriba, A abajo.
    let (r3, _) = decode(3);
    assert_eq!(r3.dimensions(), (1, 2));
    assert_eq!(r3.get_pixel(0, 0), &Rgba([0, 0, 255, 255]));
    assert_eq!(r3.get_pixel(0, 1), &Rgba([255, 0, 0, 255]));
}

#[test]
fn miniatura_rota_ciclicamente() {
    let mut thumb =
        PageThumb::new(RgbaImage::from_pixel(4, 6, Rgba([200, 100, 50, 255]))).expect("miniatura");
    assert_eq!((thumb.width(), thumb.height(), thumb.rotation()), (4, 6, 0));
    assert_eq!(crate::media::png_dimensions(thumb.png()), Some((4, 6)));

    thumb.rotate();
    assert_eq!(thumb.rotation(), 1);
    assert_eq!(crate::media::png_dimensions(thumb.png()), Some((6, 4)));
    thumb.rotate();
    assert_eq!(thumb.rotation(), 2);
    assert_eq!(crate::media::png_dimensions(thumb.png()), Some((4, 6)));
    thumb.rotate();
    assert_eq!(thumb.rotation(), 3);
    assert_eq!(crate::media::png_dimensions(thumb.png()), Some((6, 4)));
    thumb.rotate();
    assert_eq!(thumb.rotation(), 0);
    assert_eq!(crate::media::png_dimensions(thumb.png()), Some((4, 6)));
}

#[test]
fn aplanar_sobre_blanco_mezcla_el_alfa() {
    let mut source = RgbaImage::new(3, 1);
    source.put_pixel(0, 0, Rgba([0, 0, 0, 0])); // transparente -> blanco
    source.put_pixel(1, 0, Rgba([10, 20, 30, 255])); // opaco -> igual
    source.put_pixel(2, 0, Rgba([0, 0, 0, 128])); // medio -> gris
    let flat = flatten_on_white(&source);
    assert_eq!(flat.get_pixel(0, 0), &Rgba([255, 255, 255, 255]));
    assert_eq!(flat.get_pixel(1, 0), &Rgba([10, 20, 30, 255]));
    let gray = flat.get_pixel(2, 0);
    assert_eq!(gray[3], 255);
    assert!(gray[0] >= 126 && gray[0] <= 128);
}

use super::*;
use image::RgbaImage;

#[test]
fn parsea_la_salida_json_de_ffprobe() {
    let json = r#"{
        "format": { "duration": "4.000000", "format_name": "mov,mp4" },
        "streams": [
            { "codec_type": "video", "width": 1280, "height": 720, "duration": "4.0" },
            { "codec_type": "audio", "channels": 2 }
        ]
    }"#;
    let probe = parse_probe_json(json).expect("json válido");
    assert_eq!(probe.duration_ms, 4_000);
    assert_eq!((probe.width, probe.height), (1280, 720));
    assert!(probe.has_video && probe.has_audio);
}

#[test]
fn duracion_de_respaldo_y_solo_audio() {
    let json = r#"{
        "format": {},
        "streams": [
            { "codec_type": "audio", "duration": "2.5" },
            { "codec_type": "video", "width": 64, "height": 64, "disposition": { "attached_pic": 1 } }
        ]
    }"#;
    let probe = parse_probe_json(json).expect("json válido");
    assert_eq!(probe.duration_ms, 2_500);
    assert!(!probe.has_video, "la carátula adjunta no cuenta como vídeo");
    assert!(probe.has_audio);
    assert_eq!((probe.width, probe.height), (0, 0));
}

#[test]
fn errores_de_sondeo_claros() {
    assert!(parse_probe_json("no es json").is_err());
    let sin_duracion = parse_probe_json(r#"{"format":{},"streams":[]}"#);
    assert!(sin_duracion.is_err());
    let negativa = parse_probe_json(r#"{"format":{"duration":"-3"},"streams":[]}"#);
    assert!(negativa.is_err());
}

#[test]
fn picos_minimo_y_maximo_por_columna() {
    let samples = [0_i16, 32_767, -32_768, 16_384];
    let peaks = compute_peaks(&samples, 2);
    assert_eq!(peaks.len(), 2);
    assert_eq!(peaks[0], (0.0, 32_767.0 / 32_768.0));
    assert_eq!(peaks[1], (-1.0, 0.5));

    // Señal constante: mínimo = máximo.
    let flat = compute_peaks(&[16_384; 10], 5);
    assert!(
        flat.iter()
            .all(|&(lo, hi)| (lo - 0.5).abs() < 1e-4 && (hi - 0.5).abs() < 1e-4)
    );

    // Silencio total.
    let silent = compute_peaks(&[0; 100], 10);
    assert!(silent.iter().all(|&(lo, hi)| lo == 0.0 && hi == 0.0));

    // Entradas vacías o columnas cero.
    assert_eq!(compute_peaks(&[], 3), vec![(0.0, 0.0); 3]);
    assert!(compute_peaks(&[1, 2, 3], 0).is_empty());

    // Más columnas que muestras: ninguna columna queda vacía y el pico positivo y el
    // negativo aparecen en alguna columna.
    let many = compute_peaks(&[10_000, -10_000], 10);
    assert_eq!(many.len(), 10);
    assert!(
        many.iter()
            .all(|&(lo, hi)| hi >= lo && lo >= -1.0 && hi <= 1.0)
    );
    assert!(many.iter().any(|&(_, hi)| hi > 0.3));
    assert!(many.iter().any(|&(lo, _)| lo < -0.3));
}

#[test]
fn pcm_s16le_ignora_el_byte_sobrante() {
    let bytes = [0x00, 0x00, 0xFF, 0x7F, 0x00, 0x80, 0x42];
    assert_eq!(decode_pcm_s16le(&bytes), vec![0, 32_767, -32_768]);
    assert!(decode_pcm_s16le(&[0x01]).is_empty());
}

#[test]
fn dimensiones_de_png_desde_su_cabecera() {
    let image = RgbaImage::from_pixel(37, 19, image::Rgba([10, 20, 30, 255]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("png");
    assert_eq!(png_dimensions(&png), Some((37, 19)));
    assert_eq!(png_dimensions(b"no es un png"), None);
    assert_eq!(png_dimensions(&png[..20]), None);
}

#[test]
fn pasos_de_los_botones() {
    assert_eq!(STEP_DELTAS_MS, [-1000, -100, 100, 1000]);
    assert_eq!(MAX_AUDIO_MS, 600_000);
    assert_eq!(FILMSTRIP_FRAMES, 12);
    // Columnas de la forma de onda dentro del rango pedido (800-1200).
    let columns: usize = WAVEFORM_COLUMNS;
    assert!((800..=1200).contains(&columns));
}

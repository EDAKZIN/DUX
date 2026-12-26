use super::*;
use crate::{METRIC_ORDER, default_overlay_visible};
use dux_contracts::metrics::MetricKind;

fn base_samples() -> Vec<MetricSample> {
    vec![
        MetricSample::new(MetricKind::CpuUsage, Some(23.4), "%"),
        MetricSample::new(MetricKind::CpuTemperature, None, "°C"),
        MetricSample::new(MetricKind::CpuPower, None, "W"),
        MetricSample::new(MetricKind::GpuUsage, Some(41.0), "%"),
        MetricSample::new(MetricKind::GpuTemperature, None, "°C"),
        MetricSample::new(MetricKind::GpuPower, None, "W"),
        MetricSample::new(MetricKind::Fps, None, "FPS"),
        MetricSample::new(MetricKind::RamUsage, Some(45.6), "%"),
        MetricSample::new(MetricKind::VramUsage, Some(17.0), "%"),
    ]
}

#[test]
fn campos_visibles_omiten_ausentes_y_respetan_visibilidad() {
    let settings = PerformanceSettings::default();
    let fields = overlay_fields(&base_samples(), &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["CPU", "GPU", "RAM", "VRAM"]);
    assert_eq!(fields[0].2, "23.4");
    assert_eq!(fields[0].3, "%");
    assert_eq!(fields[0].1.3, LABEL_ALPHA);
    assert_eq!(
        fields[0].1,
        metric_color(MetricKind::CpuUsage, false).with_alpha(LABEL_ALPHA)
    );
    assert_eq!(fields[2].2, "45.6");

    let mut solo_ram = settings.clone();
    solo_ram.visible = vec![MetricKind::RamUsage];
    let fields = overlay_fields(&base_samples(), &solo_ram);
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].0, "RAM");

    let mut nada = settings;
    nada.visible.clear();
    assert!(overlay_fields(&base_samples(), &nada).is_empty());

    // Un valor no finito se trata como ausente.
    let samples = vec![MetricSample::new(MetricKind::CpuUsage, Some(f32::NAN), "%")];
    assert!(overlay_fields(&samples, &PerformanceSettings::default()).is_empty());
}

#[test]
fn campos_con_temperatura_potencia_y_fps() {
    let samples = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(23.0), "%"),
        MetricSample::new(MetricKind::CpuTemperature, Some(75.0), "°C"),
        MetricSample::new(MetricKind::CpuPower, Some(41.0), "W"),
        MetricSample::new(MetricKind::GpuUsage, Some(41.0), "%"),
        MetricSample::new(MetricKind::GpuTemperature, Some(58.0), "°C"),
        MetricSample::new(MetricKind::GpuPower, Some(117.0), "W"),
        MetricSample::new(MetricKind::Fps, Some(62.4), "FPS"),
        MetricSample::new(MetricKind::RamUsage, Some(45.0), "%"),
        MetricSample::new(MetricKind::VramUsage, Some(17.0), "%"),
    ];
    let fields = overlay_fields(&samples, &PerformanceSettings::default());
    let rendered: Vec<String> = fields
        .iter()
        .map(|(label, _, value, unit)| {
            if unit.is_empty() {
                format!("{label} {value}")
            } else {
                format!("{label} {value}{unit}")
            }
        })
        .collect();
    assert_eq!(
        rendered,
        vec![
            "CPU 23%",
            "CPU 75°C",
            "CPU 41W",
            "GPU 41%",
            "GPU 58°C",
            "GPU 117W",
            "FPS 62",
            "RAM 45%",
            "VRAM 17%",
        ]
    );
}

#[test]
fn overlay_visible_filtra_los_campos() {
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(vec![MetricKind::RamUsage, MetricKind::VramUsage]);
    let fields = overlay_fields(&base_samples(), &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["RAM", "VRAM"]);

    // Lista vacia en la superposicion: no hay campos aunque el panel tenga metricas.
    settings.overlay_visible.clear();
    assert!(overlay_fields(&base_samples(), &settings).is_empty());

    // Tambien exige que la metrica siga visible en el panel.
    let mut settings = PerformanceSettings {
        visible: vec![MetricKind::CpuUsage, MetricKind::GpuUsage],
        ..PerformanceSettings::default()
    };
    settings.set_overlay_visible(vec![MetricKind::GpuUsage, MetricKind::RamUsage]);
    let fields = overlay_fields(&base_samples(), &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["GPU"]);
}

#[test]
fn tamano_estimado_por_campos() {
    let settings = PerformanceSettings::default();
    let samples = base_samples();
    let campos = overlay_fields(&samples, &settings);
    assert_eq!(campos.len(), 4);
    let (width, height) = overlay_size(&samples, &settings);
    assert_eq!(width, estimated_width(&campos));
    assert!((300.0..=360.0).contains(&width), "ancho {width}");
    assert_eq!(height, OVERLAY_HEIGHT);
    let sin_datos: Vec<MetricSample> = samples
        .iter()
        .map(|sample| MetricSample::new(sample.kind, None, sample.unit))
        .collect();
    let (width, height) = overlay_size(&sin_datos, &settings);
    assert_eq!(width, 76.0);
    assert_eq!(height, 34.0);
}

#[test]
fn alfa_de_fondo_y_bordes_por_opacidad() {
    // Más opacidad interna = más alfa: 100 % opaco (255) y 0 % transparente (0).
    assert_eq!(overlay_bg_alpha(0), 0);
    assert_eq!(overlay_bg_alpha(12), 31);
    assert_eq!(overlay_bg_alpha(25), 64);
    assert_eq!(overlay_bg_alpha(50), 128);
    assert_eq!(overlay_bg_alpha(70), 179);
    assert_eq!(overlay_bg_alpha(88), 224);
    assert_eq!(overlay_bg_alpha(100), 255);
    assert!(!draws_pill_background(0));
    assert!(draws_pill_background(1));
    assert!(draws_pill_background(88));
    assert!(draws_pill_background(100));
    // Alfa monótono en todo el rango 0..=100.
    let mut previo = 0u8;
    for opacity in OVERLAY_OPACITY_MIN..=OVERLAY_OPACITY_MAX {
        let alpha = overlay_bg_alpha(opacity);
        assert!(alpha >= previo, "alfa no creciente en {opacity}%: {alpha}");
        previo = alpha;
    }
    // Fuera de rango se acota (antes 25..=100, ahora 0..=100).
    assert_eq!(overlay_bg_alpha(0), 0);
    assert_eq!(overlay_bg_alpha(200), 255);
    // Borde y separador conservan su alfa al 88 % y crecen con la opacidad hasta 0 en 0 %.
    assert_eq!(scaled_alpha(PILL_BORDER.3, 0), 0);
    assert_eq!(scaled_alpha(PILL_SEP.3, 0), 0);
    assert_eq!(scaled_alpha(PILL_BORDER.3, 88), PILL_BORDER.3);
    assert_eq!(scaled_alpha(PILL_SEP.3, 88), PILL_SEP.3);
    assert_eq!(scaled_alpha(PILL_BORDER.3, 12), 4);
    assert_eq!(scaled_alpha(PILL_SEP.3, 12), 4);
    assert!(scaled_alpha(PILL_BORDER.3, 50) < PILL_BORDER.3);
    assert!(scaled_alpha(PILL_SEP.3, 50) < PILL_SEP.3);
    assert!(scaled_alpha(PILL_BORDER.3, 100) >= PILL_BORDER.3);
    assert!(scaled_alpha(PILL_BORDER.3, 100) > scaled_alpha(PILL_BORDER.3, 50));
    assert!(scaled_alpha(PILL_SEP.3, 100) > scaled_alpha(PILL_SEP.3, 50));
    assert_eq!(scaled_alpha(u8::MAX, 100), 255);
    assert_eq!(PILL_BG.with_alpha(overlay_bg_alpha(88)).3, 224);
    assert_eq!(PILL_BG.with_alpha(overlay_bg_alpha(100)).3, 255);
    assert_eq!(PILL_BG.with_alpha(overlay_bg_alpha(50)).3, 128);
    assert_eq!(PILL_BG.with_alpha(overlay_bg_alpha(0)).3, 0);
}

#[test]
fn metricas_nuevas_tienen_campo_y_formato() {
    let samples = vec![
        MetricSample::new(MetricKind::CpuFrequency, Some(3599.6), "MHz"),
        MetricSample::new(MetricKind::SwapUsage, Some(52.34), "%"),
        MetricSample::new(MetricKind::DiskUsage, Some(90.0), "%"),
        MetricSample::new(MetricKind::NetDown, Some(0.845), "MB/s"),
        MetricSample::new(MetricKind::NetUp, Some(123.45), "MB/s"),
        MetricSample::new(MetricKind::ProcessCount, Some(312.0), ""),
    ];
    // La superposición usa el subconjunto por defecto: se activan todas para la prueba.
    let mut todas = PerformanceSettings::default();
    todas.set_overlay_visible(METRIC_ORDER.to_vec());
    let fields = overlay_fields(&samples, &todas);
    let rendered: Vec<String> = fields
        .iter()
        .map(|(label, _, value, unit)| format!("{label} {value}{unit}"))
        .collect();
    assert_eq!(
        rendered,
        vec![
            "CPU 3600MHz",
            "SWAP 52.3%",
            "DISK 90%",
            "NET↓ 0.85MB/s",
            "NET↑ 123.4MB/s",
            "PROC 312",
        ]
    );
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["CPU", "SWAP", "DISK", "NET↓", "NET↑", "PROC"]);
    // Una métrica nueva sin dato (None) no aparece.
    let sin_procesos = vec![MetricSample::new(MetricKind::ProcessCount, None, "")];
    assert!(overlay_fields(&sin_procesos, &PerformanceSettings::default()).is_empty());
    // overlay_visible puede excluir las nuevas como cualquier otra y manda su orden.
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(vec![MetricKind::NetUp, MetricKind::CpuFrequency]);
    let fields = overlay_fields(&samples, &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["NET↑", "CPU"]);
}

#[test]
fn orden_personalizado_se_respeta_en_campos_y_tamano() {
    let samples = base_samples();
    let mut settings = PerformanceSettings::default();
    // Orden distinto del canónico: VRAM, FPS (sin dato), RAM, CPU y GPU.
    settings.set_overlay_visible(vec![
        MetricKind::VramUsage,
        MetricKind::Fps,
        MetricKind::RamUsage,
        MetricKind::CpuUsage,
        MetricKind::GpuUsage,
    ]);
    let fields = overlay_fields(&samples, &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["VRAM", "RAM", "CPU", "GPU"]);
    assert_eq!(fields[0].2, "17");
    assert_eq!(fields[1].2, "45.6");

    // El tamaño sale de los campos en ese orden (sin FPS, que no tiene dato).
    let (width, height) = overlay_size(&samples, &settings);
    assert_eq!(width, estimated_width(&fields));
    assert_eq!(height, OVERLAY_HEIGHT);

    // Si el panel oculta una métrica, se omite sin alterar el orden del resto.
    settings
        .visible
        .retain(|kind| *kind != MetricKind::RamUsage);
    let fields = overlay_fields(&samples, &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["VRAM", "CPU", "GPU"]);
    assert_eq!(
        overlay_size(&samples, &settings).0,
        estimated_width(&fields)
    );

    // Mover una métrica cambia el orden de los campos.
    settings.visible = METRIC_ORDER.to_vec();
    assert_eq!(
        fields_labels(&samples, &settings),
        vec!["VRAM", "RAM", "CPU", "GPU"]
    );
    assert!(settings.move_overlay_metric(MetricKind::GpuUsage, -2));
    assert_eq!(
        fields_labels(&samples, &settings),
        vec!["VRAM", "GPU", "RAM", "CPU"]
    );

    // Un duplicado manual no repite campo: manda la primera aparición.
    settings.overlay_visible = vec![
        MetricKind::RamUsage,
        MetricKind::CpuUsage,
        MetricKind::RamUsage,
    ];
    assert_eq!(fields_labels(&samples, &settings), vec!["RAM", "CPU"]);
}

fn fields_labels(samples: &[MetricSample], settings: &PerformanceSettings) -> Vec<&'static str> {
    overlay_fields(samples, settings)
        .iter()
        .map(|field| field.0)
        .collect()
}

#[test]
fn etiquetas_y_formatos_de_ventilador_reloj_disco_bateria_y_uptime() {
    let samples = vec![
        MetricSample::new(MetricKind::GpuFan, Some(45.0), "%"),
        MetricSample::new(MetricKind::GpuClock, Some(1830.0), "MHz"),
        MetricSample::new(MetricKind::DiskRead, Some(12.3), "MB/s"),
        MetricSample::new(MetricKind::DiskWrite, Some(0.845), "MB/s"),
        MetricSample::new(MetricKind::Battery, Some(80.0), "%"),
        MetricSample::new(MetricKind::Uptime, Some(12_000.0), ""),
    ];
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(METRIC_ORDER.to_vec());
    let fields = overlay_fields(&samples, &settings);
    let rendered: Vec<String> = fields
        .iter()
        .map(|(label, _, value, unit)| format!("{label} {value}{unit}"))
        .collect();
    assert_eq!(
        rendered,
        vec![
            "FAN 45%",
            "GPUCLK 1830MHz",
            "DISKR 12.30MB/s",
            "DISKW 0.85MB/s",
            "BAT 80%",
            "UPTIME 3h20m",
        ]
    );
    assert_eq!(overlay_label(MetricKind::GpuFan), "FAN");
    assert_eq!(overlay_label(MetricKind::Uptime), "UPTIME");
    // La etiqueta larga del HUD no debe pasar de 7 caracteres.
    for kind in METRIC_ORDER {
        assert!(
            overlay_label(kind).chars().count() <= 7,
            "{kind:?}: etiqueta demasiado larga"
        );
    }
    // Por defecto estas métricas no están en la superposición (sí en el selector).
    let fields = overlay_fields(&samples, &PerformanceSettings::default());
    assert!(fields.is_empty());
    // Uptime sin dato se omite; formato de días en la píldora.
    let dias = vec![MetricSample::new(
        MetricKind::Uptime,
        Some(2.0 * 86_400.0 + 4.0 * 3600.0),
        "",
    )];
    let fields = overlay_fields(&dias, &settings);
    assert_eq!(fields[0].2, "2d4h");
    assert_eq!(fields[0].3, "");
}

#[test]
fn ping_tiene_etiqueta_y_formato_corto_en_la_pildora() {
    assert_eq!(overlay_label(MetricKind::Ping), "PING");
    let samples = vec![
        MetricSample::new(MetricKind::Ping, Some(12.0), "ms"),
        MetricSample::new(MetricKind::NetUp, Some(0.5), "MB/s"),
    ];
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(METRIC_ORDER.to_vec());
    let fields = overlay_fields(&samples, &settings);
    let rendered: Vec<String> = fields
        .iter()
        .map(|(label, _, value, unit)| format!("{label} {value}{unit}"))
        .collect();
    assert_eq!(rendered, vec!["NET↑ 0.50MB/s", "PING 12ms"]);
    assert_eq!(
        fields[1].1,
        metric_color(MetricKind::Ping, false).with_alpha(LABEL_ALPHA)
    );
    // Por debajo de 1 ms se muestra "<1ms"; sin dato no aparece.
    let bajo = vec![MetricSample::new(MetricKind::Ping, Some(0.0), "ms")];
    let fields = overlay_fields(&bajo, &settings);
    assert_eq!(fields[0].2, "<1");
    assert_eq!(fields[0].3, "ms");
    let ausente = vec![MetricSample::new(MetricKind::Ping, None, "ms")];
    assert!(overlay_fields(&ausente, &settings).is_empty());
    // Por defecto el Ping no está en el HUD (solo en el panel y en el selector del HUD).
    assert!(overlay_fields(&samples, &PerformanceSettings::default()).is_empty());
}

fn todas_las_muestras() -> Vec<MetricSample> {
    METRIC_ORDER
        .iter()
        .map(|kind| MetricSample::new(*kind, Some(10.0), default_unit(*kind)))
        .collect()
}

#[test]
fn reparto_en_filas_para_muchas_metricas() {
    let samples = todas_las_muestras();
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(METRIC_ORDER.to_vec());
    let fields = overlay_fields(&samples, &settings);
    assert_eq!(fields.len(), 22);
    let rows = layout_overlay_rows(&fields, OVERLAY_MAX_WIDTH);
    assert!(rows.len() >= 2, "filas: {}", rows.len());
    // Las filas parten la lista en orden, sin huecos ni repeticiones, y cada una cabe en
    // el ancho máximo estimado.
    let mut flat = Vec::new();
    for row in &rows {
        assert!(!row.is_empty());
        assert!(estimated_row_width(&fields, row) <= OVERLAY_MAX_WIDTH + 0.01);
        for &index in row {
            if let Some(&prev) = flat.last() {
                assert_eq!(index, prev + 1, "orden global preservado");
            } else {
                assert_eq!(index, 0);
            }
            flat.push(index);
        }
    }
    assert_eq!(flat, (0..22).collect::<Vec<_>>());

    // Tamaño: ancho de la fila más ancha y alto = filas*34 + gaps.
    let (width, height) = overlay_size(&samples, &settings);
    let expected_w = rows
        .iter()
        .map(|row| estimated_row_width(&fields, row))
        .fold(0.0_f32, f32::max);
    assert_eq!(width, expected_w);
    assert!(width <= OVERLAY_MAX_WIDTH + 0.01);
    assert_eq!(
        height,
        rows.len() as f32 * OVERLAY_HEIGHT + (rows.len() - 1) as f32 * OVERLAY_ROW_GAP
    );
    assert_eq!(OVERLAY_ROW_GAP, 4.0);
    assert_eq!(OVERLAY_HEIGHT, 34.0);
    // Con 2 filas el alto es 72; una sola fila sigue midiendo 34.
    assert_eq!(
        height,
        rows.len() as f32 * 34.0 + (rows.len() - 1) as f32 * 4.0
    );
    let mut una = settings.clone();
    una.set_overlay_visible(default_overlay_visible());
    assert_eq!(overlay_size(&samples, &una).1, 34.0);
    assert_eq!(
        layout_overlay_rows(&overlay_fields(&samples, &una), OVERLAY_MAX_WIDTH).len(),
        1
    );

    // Una métrica más ancha que el máximo va sola en su fila; las demás siguen su orden.
    let small = || ("CPU", Rgba(255, 255, 255, 255), "12".to_string(), "%");
    let huge = (
        "HUGE",
        Rgba(255, 255, 255, 255),
        "123456789012345678901234567890".to_string(),
        "MB/s",
    );
    let campos = vec![huge, small(), small()];
    let rows = layout_overlay_rows(&campos, 160.0);
    assert_eq!(rows, vec![vec![0], vec![1, 2]]);

    // Sin campos: una fila vacía para "Sin datos" y tamaño 76×34.
    let rows = layout_overlay_rows(&[], OVERLAY_MAX_WIDTH);
    assert_eq!(rows, vec![Vec::<usize>::new()]);
    let mut vacio = settings;
    vacio.set_overlay_visible(Vec::new());
    assert_eq!(overlay_size(&samples, &vacio), (76.0, 34.0));
}

#[test]
fn draw_overlay_multifila_no_panico_y_respeta_el_alto() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let theme = Theme::dark();
    let samples = todas_las_muestras();
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(METRIC_ORDER.to_vec());
    let (w, h) = overlay_size(&samples, &settings);
    assert!(h > 34.0, "varias filas: alto {h}");
    let target = BitmapTarget::new(w.ceil() as u32 + 8, h.ceil() as u32 + 8).expect("bitmap");
    let mut drawn = 0.0_f32;
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let width = draw_overlay(painter, &theme, &samples, &settings)?;
                drawn = width;
                Ok(())
            })
        })
        .expect("dibujo multifila");
    assert!(drawn > 0.0);
    assert!(drawn <= OVERLAY_MAX_WIDTH + 80.0, "ancho dibujado {drawn}");

    // Una sola fila y el estado sin datos también se dibujan sin pánico.
    let mut una = PerformanceSettings::default();
    let (w1, h1) = overlay_size(&samples, &una);
    assert_eq!(h1, 34.0);
    let target1 = BitmapTarget::new(w1.ceil() as u32 + 8, h1.ceil() as u32 + 8).expect("bitmap");
    target1
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                draw_overlay(painter, &theme, &samples, &una)?;
                Ok(())
            })
        })
        .expect("dibujo una fila");
    una.set_overlay_visible(Vec::new());
    let target0 = BitmapTarget::new(120, 48).expect("bitmap");
    target0
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                draw_overlay(painter, &theme, &samples, &una)?;
                Ok(())
            })
        })
        .expect("dibujo sin datos");
}

#[test]
fn etiquetas_blancas_cambian_color_y_conservan_el_layout() {
    let samples = base_samples();
    let mut normal = PerformanceSettings::default();
    let mut white = PerformanceSettings::default();
    white.set_overlay_labels_white(true);

    let base_fields = overlay_fields(&samples, &normal);
    let white_fields = overlay_fields(&samples, &white);
    assert_eq!(white_fields.len(), base_fields.len());
    assert_eq!(
        overlay_size(&samples, &normal),
        overlay_size(&samples, &white)
    );
    for (plain, blanco) in base_fields.iter().zip(&white_fields) {
        assert_eq!(plain.0, blanco.0);
        assert_eq!(plain.2, blanco.2);
        assert_eq!(plain.3, blanco.3);
        assert_eq!(plain.1.3, LABEL_ALPHA);
        assert_eq!(blanco.1, LABEL_WHITE);
        assert_eq!(blanco.1.3, 230);
        assert_ne!(blanco.1, plain.1);
    }
    // El toggle vuelve al color de cada metrica.
    normal.toggle_overlay_labels_white();
    assert!(normal.overlay_labels_white);
    normal.toggle_overlay_labels_white();
    assert_eq!(overlay_fields(&samples, &normal), base_fields);
}

#[test]
fn draw_overlay_mide_el_ancho_real_de_la_pildora() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let theme = Theme::dark();
    let samples = todas_las_muestras();
    let mut settings = PerformanceSettings::default();

    // 9 metricas por defecto en una fila: el ancho devuelto es el medido con la fuente real.
    let (est_w, est_h) = overlay_size(&samples, &settings);
    assert_eq!(est_h, 34.0);
    let target = BitmapTarget::new(est_w.ceil() as u32 + 40, 120).expect("bitmap");
    let mut drawn = 0.0_f32;
    let mut expected_measured = 0.0_f32;
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                drawn = draw_overlay(painter, &theme, &samples, &settings)?;
                // Mismo calculo medido a mano con la fuente real y los huecos del dibujo.
                let fields = overlay_fields(&samples, &settings);
                let mut total = OVERLAY_PAD_X * 2.0;
                for (i, (label, _, value, unit)) in fields.iter().enumerate() {
                    if i > 0 {
                        total += SEP_GAP * 2.0 + 1.0;
                    }
                    total += painter.measure_text(label, LABEL_SIZE, LABEL_WEIGHT) + 4.0;
                    total += painter.measure_text(value, VALUE_SIZE, VALUE_WEIGHT);
                    if !unit.is_empty() {
                        total += 2.0 + painter.measure_text(unit, UNIT_SIZE, UNIT_WEIGHT);
                    }
                }
                expected_measured = total;
                Ok(())
            })
        })
        .expect("dibujo");
    assert!(
        (drawn - expected_measured).abs() < 0.01,
        "pintado {drawn} vs medido {expected_measured}"
    );
    assert!(drawn <= est_w + 0.01, "la estimacion no se queda corta");
    assert!(
        est_w <= drawn * 1.10,
        "estimacion {est_w} > 10 % del real {drawn}"
    );

    // Sin campos, "Sin datos" mide lo justo (antes la ventana medía 96 DIP).
    let mut vacio = PerformanceSettings::default();
    vacio.set_overlay_visible(Vec::new());
    let (est_vacio, _) = overlay_size(&samples, &vacio);
    assert_eq!(est_vacio, 76.0);
    let mut sin_datos_w = 0.0_f32;
    let target = BitmapTarget::new(160, 48).expect("bitmap");
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                sin_datos_w = draw_overlay(painter, &theme, &samples, &vacio)?;
                Ok(())
            })
        })
        .expect("dibujo sin datos");
    assert!(sin_datos_w < 80.0, "sin datos {sin_datos_w}");
    assert!(
        est_vacio <= sin_datos_w * 1.10,
        "estimacion sin datos {est_vacio} vs {sin_datos_w}"
    );

    // 22 metricas: la estimacion no supera el 15 % del ancho real pintado.
    settings.set_overlay_visible(METRIC_ORDER.to_vec());
    let (est_w22, est_h22) = overlay_size(&samples, &settings);
    assert!(est_h22 > 34.0, "varias filas");
    let target = BitmapTarget::new(est_w22.ceil() as u32 + 80, est_h22.ceil() as u32 + 8)
        .expect("bitmap 22");
    let mut drawn22 = 0.0_f32;
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                drawn22 = draw_overlay(painter, &theme, &samples, &settings)?;
                Ok(())
            })
        })
        .expect("dibujo 22");
    assert!(
        drawn22 <= est_w22 + 0.01,
        "22: pintado {drawn22} <= estimado {est_w22}"
    );
    assert!(
        est_w22 <= drawn22 * 1.15,
        "22: estimado {est_w22} vs real {drawn22}"
    );
    // Con el reparto actual las 22 metricas ocupan dos filas.
    let fields = overlay_fields(&samples, &settings);
    assert_eq!(layout_overlay_rows(&fields, OVERLAY_MAX_WIDTH).len(), 2);
}

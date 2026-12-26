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
    assert_eq!(fields[0].1.3, DARK_PALETTE.label_alpha);
    assert_eq!(
        fields[0].1,
        metric_color(MetricKind::CpuUsage, false).with_alpha(DARK_PALETTE.label_alpha)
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
    let border = DARK_PALETTE.border;
    let sep = DARK_PALETTE.sep;
    let bg = DARK_PALETTE.pill_bg;
    assert_eq!(scaled_alpha(border.3, 0), 0);
    assert_eq!(scaled_alpha(sep.3, 0), 0);
    assert_eq!(scaled_alpha(border.3, 88), border.3);
    assert_eq!(scaled_alpha(sep.3, 88), sep.3);
    assert_eq!(scaled_alpha(border.3, 12), 4);
    assert_eq!(scaled_alpha(sep.3, 12), 4);
    assert!(scaled_alpha(border.3, 50) < border.3);
    assert!(scaled_alpha(sep.3, 50) < sep.3);
    assert!(scaled_alpha(border.3, 100) >= border.3);
    assert!(scaled_alpha(border.3, 100) > scaled_alpha(border.3, 50));
    assert!(scaled_alpha(sep.3, 100) > scaled_alpha(sep.3, 50));
    assert_eq!(scaled_alpha(u8::MAX, 100), 255);
    assert_eq!(bg.with_alpha(overlay_bg_alpha(88)).3, 224);
    assert_eq!(bg.with_alpha(overlay_bg_alpha(100)).3, 255);
    assert_eq!(bg.with_alpha(overlay_bg_alpha(50)).3, 128);
    assert_eq!(bg.with_alpha(overlay_bg_alpha(0)).3, 0);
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
        metric_color(MetricKind::Ping, false).with_alpha(DARK_PALETTE.label_alpha)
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
        assert_eq!(plain.1.3, DARK_PALETTE.label_alpha);
        assert_eq!(blanco.1, DARK_PALETTE.label_white);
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

/// Luminancia relativa sRGB (0 = negro, 1 = blanco) para medir contraste WCAG.
fn hud_luminance(color: Rgba) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.0) + 0.7152 * channel(color.1) + 0.0722 * channel(color.2)
}

fn hud_contrast(a: Rgba, b: Rgba) -> f32 {
    let (la, lb) = (hud_luminance(a), hud_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Compone `fg` (con alfa) sobre un fondo opaco `bg`.
fn hud_over(fg: Rgba, bg: Rgba) -> Rgba {
    let t = fg.3 as f32 / 255.0;
    let mix = |a: u8, b: u8| -> u8 { (a as f32 * t + b as f32 * (1.0 - t)).round() as u8 };
    Rgba(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2), 255)
}

#[test]
fn paletas_del_hud_cambian_con_el_tema() {
    let dark = overlay_palette(&Theme::dark());
    let light = overlay_palette(&Theme::light());
    assert!(!dark.is_light);
    assert!(light.is_light);
    assert_eq!(dark.pill_bg, DARK_PALETTE.pill_bg);
    assert_eq!(light.pill_bg, LIGHT_PALETTE.pill_bg);
    assert_ne!(dark.pill_bg, light.pill_bg);
    // El fondo sigue al tema: oscuro translúcido en oscuro, claro translúcido en claro.
    assert!(hud_luminance(dark.pill_bg) < 0.05);
    assert!(hud_luminance(light.pill_bg) > 0.85);
    assert!((200..=255).contains(&dark.pill_bg.3));
    assert!((200..=255).contains(&light.pill_bg.3));
    // Texto, unidades y trazos cambian de signo entre temas.
    assert!(hud_luminance(dark.value) > 0.8);
    assert!(hud_luminance(light.value) < 0.05);
    assert_ne!(dark.border, light.border);
    assert_ne!(dark.sep, light.sep);
    assert_ne!(dark.unit, light.unit);
    assert_ne!(dark.nodata, light.nodata);
    assert_ne!(dark.label_white, light.label_white);
    assert_ne!(dark.text_shadow, light.text_shadow);
    assert!(dark.label_alpha < 255);
    assert_eq!(light.label_alpha, 255);
    // Cada métrica tiene etiqueta distinta en oscuro y en claro.
    for kind in METRIC_ORDER {
        assert_ne!(
            label_color(kind, dark),
            label_color(kind, light),
            "{kind:?}"
        );
    }
    // Con datos, la etiqueta del tema claro difiere de la oscura; `overlay_fields` sigue
    // devolviendo la paleta oscura (medidas y vista previa de orden).
    let samples = base_samples();
    let settings = PerformanceSettings::default();
    let dark_fields = overlay_fields_with(&samples, &settings, dark);
    assert_eq!(dark_fields, overlay_fields(&samples, &settings));
    let light_fields = overlay_fields_with(&samples, &settings, light);
    assert_eq!(light_fields.len(), dark_fields.len());
    assert_ne!(light_fields[0].1, dark_fields[0].1);
    assert_eq!(light_fields[0].1.3, LIGHT_PALETTE.label_alpha);
    // El interruptor de etiquetas neutras también respeta la paleta.
    let mut neutral = settings.clone();
    neutral.set_overlay_labels_white(true);
    assert_eq!(
        overlay_fields_with(&samples, &neutral, light)[0].1,
        LIGHT_PALETTE.label_white
    );
    assert_eq!(
        overlay_fields_with(&samples, &neutral, dark)[0].1,
        DARK_PALETTE.label_white
    );
}

#[test]
fn texto_del_hud_contrasta_en_ambos_temas() {
    for theme in [Theme::dark(), Theme::light()] {
        let palette = overlay_palette(&theme);
        let nombre = if theme.is_light { "claro" } else { "oscuro" };
        // Peor caso para cada tema: escritorio blanco detrás de la píldora clara y escritorio
        // negro detrás de la oscura (los fondos translúcidos se aclaran u oscurecen con él).
        for desktop in [Rgba(255, 255, 255, 255), Rgba(0, 0, 0, 255)] {
            let bg = hud_over(palette.pill_bg.with_alpha(overlay_bg_alpha(88)), desktop);
            let value = hud_contrast(palette.value, bg);
            assert!(value >= 12.0, "{nombre}: valor {value:.2}");
            let unit = hud_contrast(hud_over(palette.unit, bg), bg);
            assert!(unit >= 4.5, "{nombre}: unidad {unit:.2}");
            let nodata = hud_contrast(hud_over(palette.nodata, bg), bg);
            assert!(nodata >= 4.5, "{nombre}: sin datos {nodata:.2}");
            let neutral = hud_contrast(hud_over(palette.label_white, bg), bg);
            assert!(neutral >= 4.5, "{nombre}: etiqueta neutra {neutral:.2}");
            // Todas las métricas (incluidas las 22 del catálogo) se leen sobre el HUD.
            for kind in METRIC_ORDER {
                let label = hud_over(label_color(kind, palette), bg);
                let contrast = hud_contrast(label, bg);
                assert!(
                    contrast >= 4.5,
                    "{nombre}: etiqueta de {kind:?} con contraste {contrast:.2}"
                );
            }
        }
    }
    // El texto oscuro del HUD claro no vale sobre el HUD oscuro y viceversa: las paletas
    // están pensadas para su tema.
    assert!(hud_contrast(LIGHT_PALETTE.value, DARK_PALETTE.pill_bg) < 1.5);
    assert!(hud_contrast(DARK_PALETTE.value, LIGHT_PALETTE.pill_bg) < 1.5);
}

#[test]
fn unidades_a_11_dip_y_estimacion_coherente() {
    assert_eq!(UNIT_SIZE, 11.0);
    // Las unidades crecen respecto a 10 DIP (~10 %): "%" supera 9 DIP y "M" supera 10 DIP.
    assert!(unit_char_width('%') > 9.0);
    assert!(unit_char_width('M') > 10.0);
    // El ancho estimado de los campos de ejemplo refleja las unidades más grandes pero sigue
    // siendo la cota superior del dibujo (ver `draw_overlay_mide_el_ancho_real_de_la_pildora`).
    let samples = base_samples();
    let settings = PerformanceSettings::default();
    let fields = overlay_fields(&samples, &settings);
    let estimado = estimated_width(&fields);
    assert!(
        (305.0..=309.0).contains(&estimado),
        "estimado de los 4 campos: {estimado}"
    );
    // 22 métricas: dos filas, cada una dentro del máximo, con la estimación actualizada.
    let todas = todas_las_muestras();
    let mut todos = PerformanceSettings::default();
    todos.set_overlay_visible(METRIC_ORDER.to_vec());
    let fields22 = overlay_fields(&todas, &todos);
    let rows = layout_overlay_rows(&fields22, OVERLAY_MAX_WIDTH);
    assert_eq!(rows.len(), 2);
    let (width, height) = overlay_size(&todas, &todos);
    assert!(width <= OVERLAY_MAX_WIDTH + 0.01);
    assert_eq!(height, 72.0);
}

/// Capturas manuales del HUD (oscuro y claro, 9 métricas por defecto y 22 en dos filas) en
/// `capturas-theme-r16/`: `cargo test -p dux-performance captura_hud_tema_r16 -- --ignored`.
#[test]
#[ignore = "genera capturas PNG en capturas-theme-r16"]
fn captura_hud_tema_r16() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let out_dir =
        std::path::PathBuf::from(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-theme-r16");
    std::fs::create_dir_all(&out_dir).expect("crear carpeta de capturas");
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };

    // Datos de ejemplo realistas con las 9 métricas que trae el HUD por defecto.
    let samples = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(23.4), "%"),
        MetricSample::new(MetricKind::CpuTemperature, Some(64.0), "°C"),
        MetricSample::new(MetricKind::CpuPower, Some(41.0), "W"),
        MetricSample::new(MetricKind::GpuUsage, Some(58.0), "%"),
        MetricSample::new(MetricKind::GpuTemperature, Some(61.0), "°C"),
        MetricSample::new(MetricKind::GpuPower, Some(117.0), "W"),
        MetricSample::new(MetricKind::Fps, Some(62.0), "FPS"),
        MetricSample::new(MetricKind::RamUsage, Some(45.6), "%"),
        MetricSample::new(MetricKind::VramUsage, Some(17.0), "%"),
    ];
    let samples22: Vec<MetricSample> = METRIC_ORDER
        .iter()
        .map(|kind| {
            let value = match kind {
                MetricKind::CpuUsage => 23.4,
                MetricKind::CpuTemperature => 64.0,
                MetricKind::CpuPower => 41.0,
                MetricKind::CpuFrequency => 3599.6,
                MetricKind::GpuUsage => 58.0,
                MetricKind::GpuTemperature => 61.0,
                MetricKind::GpuPower => 117.0,
                MetricKind::GpuFan => 45.0,
                MetricKind::GpuClock => 1830.0,
                MetricKind::Fps => 62.0,
                MetricKind::RamUsage => 45.6,
                MetricKind::VramUsage => 17.0,
                MetricKind::SwapUsage => 3.2,
                MetricKind::DiskUsage => 78.0,
                MetricKind::DiskRead => 12.3,
                MetricKind::DiskWrite => 0.85,
                MetricKind::NetDown => 0.85,
                MetricKind::NetUp => 0.05,
                MetricKind::Ping => 12.0,
                MetricKind::ProcessCount => 312.0,
                MetricKind::Battery => 80.0,
                MetricKind::Uptime => 12_000.0,
            };
            MetricSample::new(*kind, Some(value), default_unit(*kind))
        })
        .collect();
    let default_settings = PerformanceSettings::default();
    let mut all_settings = PerformanceSettings::default();
    all_settings.set_overlay_visible(METRIC_ORDER.to_vec());

    let save =
        |name: &str, theme: &Theme, samples: &[MetricSample], settings: &PerformanceSettings| {
            let (w, h) = overlay_size(samples, settings);
            // Margen de 12 DIP alrededor y escala 2× para ver la translucidez y el borde.
            let margin = 12.0_f32;
            let scale = 2.0_f32;
            let width_px = ((w + margin * 2.0) * scale).round() as u32;
            let height_px = ((h + margin * 2.0) * scale).round() as u32;
            let target = BitmapTarget::new(width_px, height_px).expect("bitmap");
            target
                .draw(|rt| {
                    paint_target(rt, &dwrite, scale, |painter| {
                        // Escritorio de mentira para comprobar que el HUD sigue el tema.
                        painter.clear(Rgba(224, 228, 234, 255));
                        painter.with_translate(margin, margin, |painter| {
                            draw_overlay(painter, theme, samples, settings)?;
                            Ok(())
                        })
                    })
                })
                .expect("dibujo de captura");
            target.save_png(&out_dir.join(name)).expect("guardar PNG");
        };

    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        save(
            &format!("hud-{suffix}.png"),
            &theme,
            &samples,
            &default_settings,
        );
        save(
            &format!("hud-22-{suffix}.png"),
            &theme,
            &samples22,
            &all_settings,
        );
    }
}

use super::*;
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
    assert_eq!(width, 96.0);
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
    // overlay_visible puede excluir las nuevas como cualquier otra.
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_visible(vec![MetricKind::NetUp, MetricKind::CpuFrequency]);
    let fields = overlay_fields(&samples, &settings);
    let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
    assert_eq!(labels, vec!["CPU", "NET↑"]);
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

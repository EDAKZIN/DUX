use super::*;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_file(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-performance-{name}-{nanos}"));
    dir.join("performance.json")
}

struct FakeProvider {
    calls: Arc<AtomicUsize>,
    samples: Vec<MetricSample>,
}

impl FakeProvider {
    fn new(calls: Arc<AtomicUsize>, samples: Vec<MetricSample>) -> Self {
        Self { calls, samples }
    }
}

impl MetricsProvider for FakeProvider {
    fn sample(&self) -> Vec<MetricSample> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.samples.clone()
    }
}

fn provider_with(samples: Vec<MetricSample>) -> (Arc<AtomicUsize>, Box<dyn MetricsProvider>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Box::new(FakeProvider::new(calls.clone(), samples));
    (calls, provider)
}

#[test]
fn ajustes_por_defecto() {
    // El orden de la vista sigue siempre al catálogo de contratos (crece con él).
    assert_eq!(METRIC_ORDER.as_slice(), MetricKind::ALL);
    let settings = PerformanceSettings::default();
    assert_eq!(settings.metrics_version, METRICS_VERSION);
    assert_eq!(settings.visible, METRIC_ORDER.to_vec());
    assert!(METRIC_ORDER.len() >= 22);
    assert!(!settings.compact);
    assert_eq!(settings.refresh_ms, 1000);
    assert_eq!(settings.position, None);
    assert_eq!(settings.size, None);
    assert!(!settings.overlay);
    assert_eq!(settings.overlay_anchor, OverlayAnchor::TopCenter);
    // La superposición arranca con el conjunto tipo Afterburner (9 métricas).
    assert_eq!(settings.overlay_visible, default_overlay_visible());
    assert_eq!(settings.overlay_visible.len(), 9);
    assert_eq!(settings.overlay_opacity, 88);
    assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_DEFAULT);
    assert!(!settings.overlay_labels_white);
}

#[test]
fn apariencia_de_la_superposicion_serde_defaults_y_clamps() {
    let path = temp_file("overlay-apariencia");
    fs::create_dir_all(path.parent().unwrap()).unwrap();

    // Ausentes: defaults tolerantes (opacidad 88 = 12 % de transparencia).
    fs::write(&path, r#"{"compact": true}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.overlay_opacity, 88);
    assert_eq!(loaded.overlay_transparency(), 12);
    assert!(!loaded.overlay_labels_white);

    // Valores en rango 0..=100 se respetan; los booleanos también.
    fs::write(
        &path,
        r#"{"overlay_opacity": 5, "overlay_labels_white": true}"#,
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.overlay_opacity, 5);
    assert_eq!(loaded.overlay_transparency(), 95);
    assert!(loaded.overlay_labels_white);

    // El extremo 0 (transparencia 100 %) es válido y se conserva.
    fs::write(&path, r#"{"overlay_opacity": 0}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.overlay_opacity, 0);
    assert_eq!(loaded.overlay_transparency(), 100);

    // Los ajustes guardados antiguos 100/88/70/50 siguen siendo válidos.
    for (opacity, transparency) in [(100, 0), (88, 12), (70, 30), (50, 50)] {
        fs::write(&path, format!(r#"{{"overlay_opacity": {opacity}}}"#)).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.overlay_transparency(), transparency);
    }

    // El antiguo `overlay_clock` se ignora sin invalidar el archivo.
    fs::write(
        &path,
        r#"{"overlay_labels_white": true, "overlay_clock": true}"#,
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert!(loaded.overlay_labels_white);
    assert!(!path.with_file_name("performance.json.bad").exists());

    fs::write(&path, r#"{"overlay_opacity": 250}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.overlay_opacity, OVERLAY_OPACITY_MAX);
    assert!(!loaded.overlay_labels_white);

    // Roundtrip completo con los nombres estables del JSON, sin resucitar el reloj.
    let mut settings = PerformanceSettings::default();
    settings.set_overlay_opacity(70);
    settings.toggle_overlay_labels_white();
    settings.save(&path).unwrap();
    assert_eq!(PerformanceSettings::load(&path), settings);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"overlay_opacity\": 70"));
    assert!(text.contains("\"overlay_labels_white\": true"));
    assert!(!text.contains("overlay_clock"));
}

#[test]
fn setters_de_apariencia_de_la_superposicion() {
    let mut settings = PerformanceSettings::default();
    assert_eq!(settings.overlay_transparency(), 12);

    settings.set_overlay_opacity(10);
    assert_eq!(settings.overlay_opacity, 10);
    assert_eq!(settings.overlay_transparency(), 90);
    settings.set_overlay_opacity(100);
    assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MAX);
    settings.set_overlay_opacity(0);
    assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MIN);
    assert_eq!(settings.overlay_transparency(), 100);
    settings.set_overlay_opacity(64);
    assert_eq!(settings.overlay_opacity, 64);
    settings.set_overlay_opacity(u8::MAX);
    assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MAX);

    // Transparencia visible: 100 = transparente (opacidad 0), 0 = negro sólido (100).
    settings.set_overlay_transparency(0);
    assert_eq!(settings.overlay_transparency(), 0);
    assert_eq!(settings.overlay_opacity, 100);
    settings.set_overlay_transparency(12);
    assert_eq!(settings.overlay_opacity, 88);
    settings.set_overlay_transparency(30);
    assert_eq!(settings.overlay_opacity, 70);
    settings.set_overlay_transparency(50);
    assert_eq!(settings.overlay_opacity, 50);
    settings.set_overlay_transparency(100);
    assert_eq!(settings.overlay_transparency(), 100);
    assert_eq!(settings.overlay_opacity, 0);
    settings.set_overlay_transparency(200);
    assert_eq!(settings.overlay_transparency(), 100);
    assert_eq!(settings.overlay_opacity, 0);

    settings.toggle_overlay_labels_white();
    assert!(settings.overlay_labels_white);
    settings.toggle_overlay_labels_white();
    assert!(!settings.overlay_labels_white);
    settings.set_overlay_labels_white(true);
    assert!(settings.overlay_labels_white);

    // normalize corrige una opacidad manipulada fuera de rango (0 es válido).
    settings.overlay_opacity = 0;
    settings.normalize();
    assert_eq!(settings.overlay_opacity, 0);
    settings.overlay_opacity = 255;
    settings.normalize();
    assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MAX);
}

#[test]
fn overlay_visible_serde_tolerante() {
    let path = temp_file("overlay-visible");
    fs::create_dir_all(path.parent().unwrap()).unwrap();

    // Ausente: por defecto el conjunto tipo Afterburner.
    fs::write(&path, r#"{"compact": true}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.overlay_visible, default_overlay_visible());
    assert_eq!(
        loaded.overlay_visible,
        vec![
            MetricKind::CpuUsage,
            MetricKind::CpuTemperature,
            MetricKind::CpuPower,
            MetricKind::GpuUsage,
            MetricKind::GpuTemperature,
            MetricKind::GpuPower,
            MetricKind::Fps,
            MetricKind::RamUsage,
            MetricKind::VramUsage,
        ]
    );

    // Desconocidas se ignoran; los duplicados se quitan y se conserva el orden de aparición.
    fs::write(
        &path,
        r#"{"overlay_visible": ["vram_usage", "cpu_usage", "desconocida", "cpu_usage"]}"#,
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(
        loaded.overlay_visible,
        vec![MetricKind::VramUsage, MetricKind::CpuUsage]
    );

    // Lista vacia se respeta (no vuelve a las por defecto).
    fs::write(&path, r#"{"overlay_visible": []}"#).unwrap();
    assert!(PerformanceSettings::load(&path).overlay_visible.is_empty());

    // Un JSON antiguo con el orden canónico carga tal cual.
    fs::write(
        &path,
        r#"{"overlay_visible": ["cpu_usage", "fps", "ram_usage", "vram_usage"]}"#,
    )
    .unwrap();
    assert_eq!(
        PerformanceSettings::load(&path).overlay_visible,
        vec![
            MetricKind::CpuUsage,
            MetricKind::Fps,
            MetricKind::RamUsage,
            MetricKind::VramUsage
        ]
    );

    // Roundtrip con nombres estables y orden personalizado.
    let mut settings = PerformanceSettings::default();
    assert!(settings.move_overlay_metric(MetricKind::VramUsage, -40));
    settings.toggle_overlay_metric(MetricKind::RamUsage);
    settings.toggle_overlay_metric(MetricKind::RamUsage);
    settings.set_overlay(true);
    settings.set_overlay_anchor(OverlayAnchor::BottomRight);
    settings.save(&path).unwrap();
    assert_eq!(PerformanceSettings::load(&path), settings);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"overlay_visible\""));
    assert!(!text.contains("RamUsage"));
    let overlay_part = text
        .split("\"overlay_visible\"")
        .nth(1)
        .expect("campo overlay_visible");
    let first = overlay_part.find("\"vram_usage\"").unwrap();
    let second = overlay_part.find("\"cpu_usage\"").unwrap();
    assert!(first < second, "el JSON conserva el orden personalizado");
    let saved = PerformanceSettings::load(&path);
    assert_eq!(
        saved.overlay_visible.first().copied(),
        Some(MetricKind::VramUsage)
    );
    assert_eq!(
        saved.overlay_visible.last().copied(),
        Some(MetricKind::RamUsage)
    );
}

#[test]
fn toggle_y_set_de_metricas_de_superposicion() {
    let mut settings = PerformanceSettings::default();
    let base = default_overlay_visible();
    assert!(settings.is_overlay_visible(MetricKind::RamUsage));

    // Quitar conserva el orden del resto.
    settings.toggle_overlay_metric(MetricKind::RamUsage);
    assert!(!settings.is_overlay_visible(MetricKind::RamUsage));
    assert_eq!(settings.overlay_visible.len(), base.len() - 1);
    assert_eq!(
        settings.overlay_visible,
        base.iter()
            .copied()
            .filter(|kind| *kind != MetricKind::RamUsage)
            .collect::<Vec<_>>()
    );

    // Volver a anadirla la coloca al final, no en su posicion canonica.
    settings.toggle_overlay_metric(MetricKind::RamUsage);
    assert!(settings.is_overlay_visible(MetricKind::RamUsage));
    let mut esperado = base.clone();
    esperado.retain(|kind| *kind != MetricKind::RamUsage);
    esperado.push(MetricKind::RamUsage);
    assert_eq!(settings.overlay_visible, esperado);
    assert_eq!(settings.overlay_visible.last(), Some(&MetricKind::RamUsage));

    // Quitar dos del medio y reanimarlas las anade en el orden en que se pulsan.
    settings.toggle_overlay_metric(MetricKind::Fps);
    settings.toggle_overlay_metric(MetricKind::CpuUsage);
    settings.toggle_overlay_metric(MetricKind::Fps);
    settings.toggle_overlay_metric(MetricKind::CpuUsage);
    let mut esperado = base.clone();
    esperado.retain(|kind| {
        !matches!(
            kind,
            MetricKind::Fps | MetricKind::CpuUsage | MetricKind::RamUsage
        )
    });
    esperado.extend([MetricKind::RamUsage, MetricKind::Fps, MetricKind::CpuUsage]);
    assert_eq!(settings.overlay_visible, esperado);

    // Una metrica fuera del conjunto por defecto tambien se anade al final.
    settings.toggle_overlay_metric(MetricKind::SwapUsage);
    assert!(settings.is_overlay_visible(MetricKind::SwapUsage));
    assert_eq!(
        settings.overlay_visible.last(),
        Some(&MetricKind::SwapUsage)
    );
    settings.toggle_overlay_metric(MetricKind::SwapUsage);
    assert_eq!(settings.overlay_visible, esperado);

    // set_overlay_visible conserva el orden recibido y quita duplicados.
    settings.set_overlay_visible(vec![
        MetricKind::VramUsage,
        MetricKind::CpuUsage,
        MetricKind::VramUsage,
        MetricKind::Fps,
    ]);
    assert_eq!(
        settings.overlay_visible,
        vec![MetricKind::VramUsage, MetricKind::CpuUsage, MetricKind::Fps]
    );
    // set_overlay_order es el mismo contrato.
    settings.set_overlay_order(vec![MetricKind::Fps, MetricKind::VramUsage]);
    assert_eq!(
        settings.overlay_visible,
        vec![MetricKind::Fps, MetricKind::VramUsage]
    );

    // normalize conserva el orden de la superposicion y solo quita duplicados.
    settings.overlay_visible = vec![
        MetricKind::RamUsage,
        MetricKind::CpuUsage,
        MetricKind::RamUsage,
    ];
    settings.normalize();
    assert_eq!(
        settings.overlay_visible,
        vec![MetricKind::RamUsage, MetricKind::CpuUsage]
    );
}

#[test]
fn mover_metricas_de_superposicion_arriba_abajo_y_extremos() {
    let mut settings = PerformanceSettings::default();
    let base = settings.overlay_visible.clone();
    // CPU usage (índice 0) no puede subir más y no cambia nada.
    assert!(!settings.move_overlay_metric(MetricKind::CpuUsage, -1));
    assert_eq!(settings.overlay_visible, base);
    // Vram (última) no puede bajar más.
    assert!(!settings.move_overlay_metric(MetricKind::VramUsage, 1));
    assert_eq!(settings.overlay_visible, base);
    // Un delta grande se acota al extremo.
    assert!(settings.move_overlay_metric(MetricKind::CpuUsage, 99));
    assert_eq!(settings.overlay_visible.last(), Some(&MetricKind::CpuUsage));
    assert_eq!(settings.overlay_visible.len(), base.len());
    assert!(settings.move_overlay_metric(MetricKind::CpuUsage, -99));
    assert_eq!(
        settings.overlay_visible.first(),
        Some(&MetricKind::CpuUsage)
    );

    // Un paso arriba/abajo intercambia con el vecino y conserva el resto.
    assert!(settings.move_overlay_metric(MetricKind::Fps, -1));
    let fps = settings
        .overlay_visible
        .iter()
        .position(|kind| *kind == MetricKind::Fps)
        .unwrap();
    assert_eq!(
        settings.overlay_visible[fps - 1],
        MetricKind::GpuTemperature
    );
    assert_eq!(settings.overlay_visible[fps + 1], MetricKind::GpuPower);
    assert!(settings.move_overlay_metric(MetricKind::Fps, 1));
    assert_eq!(settings.overlay_visible, base);
    // Una métrica que no está en la superposición no se mueve.
    assert!(!settings.move_overlay_metric(MetricKind::Ping, -1));
    assert_eq!(settings.overlay_visible, base);
    // Delta 0 no cambia nada.
    assert!(!settings.move_overlay_metric(MetricKind::Fps, 0));
    assert_eq!(settings.overlay_visible, base);
}

#[test]
fn anclaje_y_superposicion_serde_y_defaults() {
    assert_eq!(OverlayAnchor::default(), OverlayAnchor::TopCenter);
    let text = serde_json::to_string(&OverlayAnchor::BottomRight).unwrap();
    assert_eq!(text, "\"bottom_right\"");
    for (raw, expected) in [
        ("\"top_center\"", OverlayAnchor::TopCenter),
        ("\"TopRight\"", OverlayAnchor::TopRight),
        ("\"bottom-left\"", OverlayAnchor::BottomLeft),
        ("\"desconocido\"", OverlayAnchor::TopCenter),
    ] {
        let parsed: OverlayAnchor = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed, expected, "valor {raw}");
    }

    let path = temp_file("overlay-json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        r#"{"overlay": true, "overlay_anchor": "bottom-left"}"#,
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert!(loaded.overlay);
    assert_eq!(loaded.overlay_anchor, OverlayAnchor::BottomLeft);
    assert_eq!(loaded.visible, METRIC_ORDER.to_vec());
    assert!(!loaded.compact);

    // JSON antiguo sin los campos nuevos: defaults tolerantes.
    fs::write(&path, r#"{"compact": true}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert!(loaded.compact);
    assert!(!loaded.overlay);
    assert_eq!(loaded.overlay_anchor, OverlayAnchor::TopCenter);

    // Anclaje inválido no invalida el archivo.
    fs::write(&path, r#"{"overlay": true, "overlay_anchor": 42}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert!(loaded.overlay);
    assert_eq!(loaded.overlay_anchor, OverlayAnchor::TopCenter);
    assert!(!path.with_file_name("performance.json.bad").exists());

    let mut settings = PerformanceSettings::default();
    settings.set_overlay(true);
    settings.set_overlay_anchor(OverlayAnchor::BottomLeft);
    settings.save(&path).unwrap();
    assert_eq!(PerformanceSettings::load(&path), settings);
}

#[test]
fn toggle_mantiene_orden_canonico() {
    let mut settings = PerformanceSettings::default();

    settings.toggle_metric(MetricKind::GpuUsage);
    assert!(!settings.is_visible(MetricKind::GpuUsage));
    assert_eq!(settings.visible.len(), METRIC_ORDER.len() - 1);

    settings.toggle_metric(MetricKind::GpuUsage);
    assert!(settings.is_visible(MetricKind::GpuUsage));
    assert_eq!(settings.visible, METRIC_ORDER.to_vec());

    let mut solo_ram = PerformanceSettings {
        visible: Vec::new(),
        ..PerformanceSettings::default()
    };
    solo_ram.toggle_metric(MetricKind::VramUsage);
    solo_ram.toggle_metric(MetricKind::CpuUsage);
    solo_ram.toggle_metric(MetricKind::Fps);
    assert_eq!(
        solo_ram.visible,
        vec![MetricKind::CpuUsage, MetricKind::Fps, MetricKind::VramUsage]
    );

    solo_ram.toggle_metric(MetricKind::Fps);
    assert_eq!(
        solo_ram.visible,
        vec![MetricKind::CpuUsage, MetricKind::VramUsage]
    );
}

#[test]
fn setters_y_validacion() {
    let mut settings = PerformanceSettings::default();

    settings.set_compact(true);
    assert!(settings.compact);

    settings.set_refresh_ms(10);
    assert_eq!(settings.refresh_ms, MIN_REFRESH_MS);
    settings.set_refresh_ms(MIN_REFRESH_MS);
    assert_eq!(settings.refresh_ms, MIN_REFRESH_MS);
    settings.set_refresh_ms(1500);
    assert_eq!(settings.refresh_ms, 1500);
    settings.set_refresh_ms(u32::MAX);
    assert_eq!(settings.refresh_ms, MAX_REFRESH_MS);

    settings.set_position(Some((120, -40)));
    assert_eq!(settings.position, Some((120, -40)));
    settings.set_position(None);
    assert_eq!(settings.position, None);

    settings.set_size(Some((320, 180)));
    assert_eq!(settings.size, Some((320, 180)));

    // normalize corrige refresh y visible manipulados directamente.
    settings.refresh_ms = 1;
    settings.visible = vec![
        MetricKind::VramUsage,
        MetricKind::CpuUsage,
        MetricKind::VramUsage,
    ];
    settings.normalize();
    assert_eq!(settings.refresh_ms, MIN_REFRESH_MS);
    assert_eq!(
        settings.visible,
        vec![MetricKind::CpuUsage, MetricKind::VramUsage]
    );
}

#[test]
fn claves_de_metricas_ida_y_vuelta() {
    for kind in METRIC_ORDER {
        let key = metric_key(kind);
        assert_eq!(metric_from_key(key), Some(kind));
        assert!(metric_label_key(kind).starts_with("performance.metric."));
        if matches!(kind, MetricKind::ProcessCount | MetricKind::Uptime) {
            // Los procesos no llevan unidad visible; el uptime va en segundos y se formatea.
            assert_eq!(default_unit(kind), "");
        } else {
            assert!(!default_unit(kind).is_empty());
        }
    }
    assert_eq!(metric_from_key("desconocida"), None);
    assert_eq!(metric_key(MetricKind::CpuUsage), "cpu_usage");
    assert_eq!(metric_key(MetricKind::Fps), "fps");
    assert_eq!(metric_key(MetricKind::VramUsage), "vram_usage");
    for (kind, key, label_key, unit) in [
        (
            MetricKind::CpuFrequency,
            "cpu_frequency",
            "performance.metric.cpu_frequency",
            "MHz",
        ),
        (
            MetricKind::GpuFan,
            "gpu_fan",
            "performance.metric.gpu_fan",
            "%",
        ),
        (
            MetricKind::GpuClock,
            "gpu_clock",
            "performance.metric.gpu_clock",
            "MHz",
        ),
        (
            MetricKind::SwapUsage,
            "swap_usage",
            "performance.metric.swap_usage",
            "%",
        ),
        (
            MetricKind::DiskUsage,
            "disk_usage",
            "performance.metric.disk_usage",
            "%",
        ),
        (
            MetricKind::DiskRead,
            "disk_read",
            "performance.metric.disk_read",
            "MB/s",
        ),
        (
            MetricKind::DiskWrite,
            "disk_write",
            "performance.metric.disk_write",
            "MB/s",
        ),
        (
            MetricKind::NetDown,
            "net_down",
            "performance.metric.net_down",
            "MB/s",
        ),
        (
            MetricKind::NetUp,
            "net_up",
            "performance.metric.net_up",
            "MB/s",
        ),
        (MetricKind::Ping, "ping", "performance.metric.ping", "ms"),
        (
            MetricKind::ProcessCount,
            "process_count",
            "performance.metric.process_count",
            "",
        ),
        (
            MetricKind::Battery,
            "battery",
            "performance.metric.battery",
            "%",
        ),
        (
            MetricKind::Uptime,
            "uptime",
            "performance.metric.uptime",
            "",
        ),
    ] {
        assert_eq!(metric_key(kind), key);
        assert_eq!(metric_from_key(key), Some(kind));
        assert_eq!(metric_label_key(kind), label_key);
        assert_eq!(default_unit(kind), unit);
    }
}

#[test]
fn json_parcial_usa_los_defaults_del_campo_ausente() {
    let path = temp_file("json-parcial");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, r#"{"compact": true, "refresh_ms": 2000}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.visible, METRIC_ORDER.to_vec());
    assert!(loaded.compact);
    assert_eq!(loaded.refresh_ms, 2000);
    assert_eq!(loaded.position, None);
    assert_eq!(loaded.size, None);

    // Un JSON antiguo (sin `metrics_version`) se migra: visible pasa a todo el catálogo.
    fs::write(&path, r#"{"visible": []}"#).unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.visible, METRIC_ORDER.to_vec());
    assert_eq!(loaded.metrics_version, METRICS_VERSION);
    assert!(!loaded.compact);
    assert_eq!(loaded.refresh_ms, PerformanceSettings::DEFAULT_REFRESH_MS);

    // Con la versión actual, una lista vacía se respeta.
    fs::write(
        &path,
        format!(r#"{{"visible": [], "metrics_version": {METRICS_VERSION}}}"#),
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert!(loaded.visible.is_empty());
    assert_eq!(loaded.metrics_version, METRICS_VERSION);
}

#[test]
fn migracion_de_metricas_en_json_antiguos_sin_tocar_el_hud() {
    let path = temp_file("migracion-metricas");
    fs::create_dir_all(path.parent().unwrap()).unwrap();

    // JSON antiguo con 15 visibles (sin las 7 métricas nuevas) y orden de HUD propio.
    let viejas = [
        "cpu_usage",
        "cpu_temperature",
        "cpu_power",
        "cpu_frequency",
        "gpu_usage",
        "gpu_temperature",
        "gpu_power",
        "ram_usage",
        "vram_usage",
        "swap_usage",
        "disk_usage",
        "net_down",
        "net_up",
        "process_count",
        "uptime",
    ];
    assert_eq!(viejas.len(), 15);
    fs::write(
        &path,
        r#"{"visible": ["cpu_usage", "cpu_temperature", "cpu_power", "cpu_frequency", "gpu_usage", "gpu_temperature", "gpu_power", "ram_usage", "vram_usage", "swap_usage", "disk_usage", "net_down", "net_up", "process_count", "uptime"], "overlay_visible": ["vram_usage", "ram_usage", "cpu_usage"]}"#,
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.metrics_version, METRICS_VERSION);
    assert_eq!(loaded.visible, METRIC_ORDER.to_vec(), "las 22 en orden");
    assert_eq!(loaded.visible.len(), 22);
    // El HUD conserva la elección y el orden del usuario.
    assert_eq!(
        loaded.overlay_visible,
        vec![
            MetricKind::VramUsage,
            MetricKind::RamUsage,
            MetricKind::CpuUsage
        ]
    );

    // JSON antiguo con 21 visibles (solo falta Ping): al cargar aparece Ping.
    let sin_ping: Vec<&str> = METRIC_ORDER
        .iter()
        .map(|kind| metric_key(*kind))
        .filter(|key| *key != "ping")
        .collect();
    assert_eq!(sin_ping.len(), 21);
    fs::write(
        &path,
        format!(r#"{{"visible": ["{}"]}}"#, sin_ping.join("\",\"")),
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.visible, METRIC_ORDER.to_vec());
    assert!(loaded.is_visible(MetricKind::Ping));

    // Tras migrar y guardar, ocultar una métrica se conserva en siguientes cargas.
    let mut migrado = loaded;
    migrado.toggle_metric(MetricKind::Ping);
    migrado.save(&path).unwrap();
    let texto = fs::read_to_string(&path).unwrap();
    assert!(
        texto.contains(&format!("\"metrics_version\": {METRICS_VERSION}")),
        "version guardada: {texto}"
    );
    let recargado = PerformanceSettings::load(&path);
    assert_eq!(recargado.metrics_version, METRICS_VERSION);
    assert!(!recargado.is_visible(MetricKind::Ping));
    assert_eq!(recargado.visible.len(), 21);
    assert_eq!(recargado, migrado);
}

#[test]
fn json_actual_con_metrica_oculta_no_se_reanade() {
    let path = temp_file("metrica-oculta-actual");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let visibles: Vec<&str> = METRIC_ORDER
        .iter()
        .filter(|kind| **kind != MetricKind::Ping)
        .map(|kind| metric_key(*kind))
        .collect();
    fs::write(
        &path,
        format!(
            r#"{{"metrics_version": {METRICS_VERSION}, "visible": ["{}"]}}"#,
            visibles.join("\",\"")
        ),
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded.metrics_version, METRICS_VERSION);
    assert_eq!(loaded.visible.len(), 21);
    assert!(!loaded.is_visible(MetricKind::Ping));

    // Round-trip estable: conserva versión y elección del usuario.
    loaded.save(&path).unwrap();
    assert_eq!(PerformanceSettings::load(&path), loaded);

    // Un round-trip de ajustes nuevos conserva también la versión.
    let actuales = PerformanceSettings::default();
    actuales.save(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("\"metrics_version\": {METRICS_VERSION}")));
    assert_eq!(PerformanceSettings::load(&path), actuales);
}

#[test]
fn persistencia_roundtrip() {
    let path = temp_file("roundtrip");
    let mut settings = PerformanceSettings::default();
    settings.toggle_metric(MetricKind::GpuUsage);
    settings.set_compact(true);
    settings.set_refresh_ms(750);
    settings.set_position(Some((10, 20)));
    settings.set_size(Some((280, 160)));
    settings.save(&path).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"cpu_usage\""));
    assert!(text.contains("\"vram_usage\""));
    assert!(!text.contains("GpuUsage"));
    assert!(!path.with_extension("json.tmp").exists());

    assert_eq!(PerformanceSettings::load(&path), settings);
}

#[test]
fn carga_archivo_ausente_o_con_valores_invalidos() {
    let path = temp_file("ausente");
    assert_eq!(
        PerformanceSettings::load(&path),
        PerformanceSettings::default()
    );

    let path = temp_file("parcial");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Con la versión actual del catálogo no se migra: solo se normaliza la lista.
    fs::write(
        &path,
        format!(
            r#"{{
            "metrics_version": {METRICS_VERSION},
            "visible": ["gpu_usage", "cpu_usage", "cpu_usage", "inexistente"],
            "compact": true,
            "refresh_ms": 5,
            "position": [100, 200]
        }}"#
        ),
    )
    .unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(
        loaded.visible,
        vec![MetricKind::CpuUsage, MetricKind::GpuUsage]
    );
    assert!(loaded.compact);
    assert_eq!(loaded.refresh_ms, MIN_REFRESH_MS);
    assert_eq!(loaded.position, Some((100, 200)));
    assert_eq!(loaded.size, None);
}

#[test]
fn archivo_corrupto_se_aparta_y_devuelve_defaults() {
    let path = temp_file("corrupto");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ esto no es json").unwrap();
    let loaded = PerformanceSettings::load(&path);
    assert_eq!(loaded, PerformanceSettings::default());
    let backup = path.with_file_name("performance.json.bad");
    assert!(backup.exists());
    assert!(!path.exists());
}

#[test]
fn tick_respeta_el_refresco() {
    let (calls, provider) = provider_with(Vec::new());
    let mut settings = PerformanceSettings::default();
    settings.set_refresh_ms(500);
    let mut monitor = Monitor::new(provider, settings);

    assert!(monitor.tick(1000));
    assert_eq!(monitor.last_sample_ms(), Some(1000));
    assert!(!monitor.tick(1200));
    assert!(!monitor.tick(1499));
    assert!(monitor.tick(1500));
    assert!(monitor.tick(2000));
    // Un reloj que retrocede no dispara una muestra.
    assert!(!monitor.tick(100));
    assert_eq!(monitor.last_sample_ms(), Some(2000));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn pausa_detiene_el_muestreo_y_reanuda() {
    let (calls, provider) = provider_with(Vec::new());
    let mut monitor = Monitor::new(provider, PerformanceSettings::default());
    assert!(monitor.tick(0));
    assert!(!monitor.tick(500));

    monitor.pause();
    assert!(monitor.is_paused());
    assert!(!monitor.tick(5000));

    monitor.resume();
    assert!(!monitor.is_paused());
    assert!(monitor.tick(5000));
    assert!(monitor.sample().len() == METRIC_ORDER.len());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn sample_filtra_ordena_y_rellena_ausentes() {
    let raw = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(25.5), "%"),
        MetricSample::new(MetricKind::GpuUsage, Some(40.0), "%"),
        MetricSample::new(MetricKind::RamUsage, Some(62.0), "%").with_detail("10 GB / 16 GB"),
        MetricSample::new(MetricKind::VramUsage, None, "%"),
        // Fps no viene: se rellena con None y su unidad por defecto.
    ];
    let (calls, provider) = provider_with(raw);
    let mut settings = PerformanceSettings::default();
    settings.toggle_metric(MetricKind::CpuTemperature);
    let monitor = Monitor::new(provider, settings);

    let samples = monitor.sample();
    let total = METRIC_ORDER.len();
    assert_eq!(samples.len(), total - 1, "se oculto CpuTemperature");
    let kinds: Vec<MetricKind> = samples.iter().map(|sample| sample.kind).collect();
    let expected: Vec<MetricKind> = METRIC_ORDER
        .iter()
        .copied()
        .filter(|kind| *kind != MetricKind::CpuTemperature)
        .collect();
    assert_eq!(kinds, expected);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let by_kind = |kind: MetricKind| samples.iter().find(|sample| sample.kind == kind).unwrap();
    assert_eq!(by_kind(MetricKind::CpuUsage).value, Some(25.5));
    assert_eq!(by_kind(MetricKind::CpuPower).value, None);
    assert_eq!(by_kind(MetricKind::CpuPower).unit, "W");
    assert_eq!(by_kind(MetricKind::CpuFrequency).value, None);
    assert_eq!(by_kind(MetricKind::CpuFrequency).unit, "MHz");
    assert_eq!(by_kind(MetricKind::GpuUsage).value, Some(40.0));
    assert_eq!(by_kind(MetricKind::VramUsage).value, None);
    assert_eq!(by_kind(MetricKind::VramUsage).unit, "%");
    assert_eq!(
        by_kind(MetricKind::RamUsage).detail.as_deref(),
        Some("10 GB / 16 GB")
    );
    let fps = by_kind(MetricKind::Fps);
    assert_eq!(fps.value, None);
    assert_eq!(fps.unit, "FPS");
    assert_eq!(display_value(fps), "N/D");
    // Las nuevas ausentes se rellenan con su unidad por defecto.
    for (kind, unit) in [
        (MetricKind::SwapUsage, "%"),
        (MetricKind::DiskUsage, "%"),
        (MetricKind::DiskRead, "MB/s"),
        (MetricKind::DiskWrite, "MB/s"),
        (MetricKind::NetDown, "MB/s"),
        (MetricKind::NetUp, "MB/s"),
        (MetricKind::Ping, "ms"),
        (MetricKind::ProcessCount, ""),
        (MetricKind::GpuFan, "%"),
        (MetricKind::GpuClock, "MHz"),
        (MetricKind::Battery, "%"),
        (MetricKind::Uptime, ""),
    ] {
        let sample = by_kind(kind);
        assert_eq!(sample.value, None, "{kind:?}");
        assert_eq!(sample.unit, unit, "{kind:?}");
        assert_eq!(display_value(sample), "N/D");
    }
}

#[test]
fn set_settings_normaliza_y_aplica_al_siguiente_tick() {
    let (calls, provider) = provider_with(vec![MetricSample::new(
        MetricKind::RamUsage,
        Some(50.0),
        "%",
    )]);
    let mut monitor = Monitor::new(provider, PerformanceSettings::default());
    assert!(monitor.tick(0));

    let mut settings = PerformanceSettings {
        visible: vec![MetricKind::RamUsage],
        compact: true,
        refresh_ms: 1,
        ..PerformanceSettings::default()
    };
    monitor.set_settings(settings.clone());
    assert_eq!(monitor.settings().refresh_ms, MIN_REFRESH_MS);
    assert_eq!(monitor.settings().visible, vec![MetricKind::RamUsage]);

    // El refresco nuevo es 250 ms.
    assert!(!monitor.tick(249));
    assert!(monitor.tick(250));

    settings.visible.clear();
    monitor.set_settings(settings);
    assert!(monitor.sample().is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn formato_de_valores() {
    let sample = |value: Option<f32>, unit: &'static str| {
        display_value(&MetricSample::new(MetricKind::CpuUsage, value, unit))
    };
    assert_eq!(sample(Some(42.0), "%"), "42%");
    assert_eq!(sample(Some(42.46), "%"), "42.5%");
    assert_eq!(sample(Some(0.0), "%"), "0%");
    assert_eq!(sample(Some(45.0), "°C"), "45°C");
    assert_eq!(sample(Some(45.3), "°C"), "45.3°C");
    assert_eq!(sample(Some(35.26), "W"), "35.3 W");
    assert_eq!(sample(Some(144.4), "FPS"), "144 FPS");
    assert_eq!(sample(Some(60.0), "fps"), "60 FPS");
    // Ping: milisegundos sin decimales y "<1 ms" por debajo de 1.
    assert_eq!(sample(Some(12.0), "ms"), "12 ms");
    assert_eq!(sample(Some(12.6), "ms"), "13 ms");
    assert_eq!(sample(Some(1.0), "ms"), "1 ms");
    assert_eq!(sample(Some(0.4), "ms"), "<1 ms");
    assert_eq!(sample(Some(0.0), "ms"), "<1 ms");
    assert_eq!(sample(None, "ms"), "N/D");
    assert_eq!(
        display_value(&MetricSample::new(MetricKind::Ping, Some(12.0), "ms")),
        "12 ms"
    );
    assert_eq!(format_ping_ms(0.0), "<1 ms");
    assert_eq!(sample(Some(8.24), "GB"), "8.2 GB");
    assert_eq!(sample(Some(512.0), "MB"), "512 MB");
    assert_eq!(sample(Some(-0.01), "%"), "0%");
    // Nuevas unidades: MHz, MB/s (dos decimales bajo 100, uno desde 100) y procesos sin unidad.
    assert_eq!(sample(Some(3599.6), "MHz"), "3600 MHz");
    assert_eq!(sample(Some(3400.0), "MHz"), "3400 MHz");
    assert_eq!(sample(Some(0.0), "MHz"), "0 MHz");
    assert_eq!(sample(Some(0.845), "MB/s"), "0.85 MB/s");
    assert_eq!(sample(Some(12.3), "MB/s"), "12.30 MB/s");
    assert_eq!(sample(Some(99.999), "MB/s"), "100.00 MB/s");
    assert_eq!(sample(Some(100.0), "MB/s"), "100.0 MB/s");
    assert_eq!(sample(Some(123.45), "MB/s"), "123.4 MB/s");
    assert_eq!(sample(Some(-1.0), "MB/s"), "0.00 MB/s");
    assert_eq!(sample(Some(312.0), ""), "312");
    assert_eq!(sample(Some(312.7), ""), "313");
    assert_eq!(sample(Some(-3.0), ""), "0");
    assert_eq!(sample(None, "%"), "N/D");
    assert_eq!(sample(Some(f32::NAN), "%"), "N/D");
    assert_eq!(sample(Some(f32::INFINITY), "W"), "N/D");
    assert_eq!(sample(Some(f32::NAN), "MB/s"), "N/D");
    assert_eq!(sample(None, ""), "N/D");
}

#[test]
fn formato_del_tiempo_encendido() {
    assert_eq!(format_uptime(0.0), "0 min");
    assert_eq!(format_uptime(42.0 * 60.0 + 30.0), "42 min");
    assert_eq!(
        format_uptime(3.0 * 3600.0 + 20.0 * 60.0 + 5.0),
        "3 h 20 min"
    );
    assert_eq!(format_uptime(2.0 * 3600.0), "2 h");
    assert_eq!(
        format_uptime(2.0 * 86_400.0 + 4.0 * 3600.0 + 59.0 * 60.0),
        "2 d 4 h"
    );
    assert_eq!(format_uptime(3.0 * 86_400.0), "3 d");
    // Valores raros se sanean a 0 min.
    assert_eq!(format_uptime(-5.0), "0 min");
    assert_eq!(format_uptime(f32::NAN), "0 min");

    assert_eq!(format_uptime_short(42.0 * 60.0), "42m");
    assert_eq!(format_uptime_short(3.0 * 3600.0 + 20.0 * 60.0), "3h20m");
    assert_eq!(format_uptime_short(2.0 * 3600.0), "2h");
    assert_eq!(
        format_uptime_short(2.0 * 86_400.0 + 4.0 * 3600.0 + 30.0 * 60.0),
        "2d4h"
    );
    assert_eq!(format_uptime_short(3.0 * 86_400.0), "3d");

    // display_value usa el formato largo para Uptime y N/D si falta el dato.
    let sample = MetricSample::new(MetricKind::Uptime, Some(12_000.0), "");
    assert_eq!(display_value(&sample), "3 h 20 min");
    let ausente = MetricSample::new(MetricKind::Uptime, None, "");
    assert_eq!(display_value(&ausente), "N/D");
    let no_finito = MetricSample::new(MetricKind::Uptime, Some(f32::INFINITY), "");
    assert_eq!(display_value(&no_finito), "N/D");
}

#[test]
fn resumen_de_inicio_extrae_los_cinco_indicadores() {
    let samples = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(24.5), "%"),
        MetricSample::new(MetricKind::GpuUsage, Some(18.0), "%"),
        MetricSample::new(MetricKind::CpuTemperature, Some(55.0), "°C"),
        MetricSample::new(MetricKind::RamUsage, Some(72.7), "%").with_detail("11.6 GB / 16 GB"),
        MetricSample::new(MetricKind::DiskUsage, Some(41.2), "%"),
        MetricSample::new(MetricKind::DiskRead, Some(10.5), "MB/s"),
        MetricSample::new(MetricKind::DiskWrite, Some(2.25), "MB/s"),
        MetricSample::new(MetricKind::NetDown, Some(1.2), "MB/s"),
        MetricSample::new(MetricKind::NetUp, Some(0.5), "MB/s"),
        MetricSample::new(MetricKind::Ping, Some(14.0), "ms"),
    ];
    let summary = MetricsSummary::from_samples(&samples);
    assert_eq!(summary.cpu, Some(24.5));
    assert_eq!(summary.ram, Some(72.7));
    assert_eq!(summary.ram_detail.as_deref(), Some("11.6 GB / 16 GB"));
    assert_eq!(summary.disk, Some(41.2));
    assert_eq!(summary.disk_read, Some(10.5));
    assert_eq!(summary.disk_write, Some(2.25));
    assert_eq!(summary.net_down, Some(1.2));
    assert_eq!(summary.net_up, Some(0.5));
    assert_eq!(summary.gpu, Some(18.0));

    // Si una métrica se repite manda la primera muestra.
    let repeated = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(10.0), "%"),
        MetricSample::new(MetricKind::CpuUsage, Some(90.0), "%"),
    ];
    assert_eq!(MetricsSummary::from_samples(&repeated).cpu, Some(10.0));

    // Métricas ausentes, con valor None o no finito quedan en None; el resto se conserva.
    let sparse = vec![
        MetricSample::new(MetricKind::CpuUsage, None, "%"),
        MetricSample::new(MetricKind::RamUsage, Some(f32::NAN), "%"),
        MetricSample::new(MetricKind::GpuUsage, Some(f32::INFINITY), "%"),
        MetricSample::new(MetricKind::NetDown, Some(0.0), "MB/s"),
    ];
    let summary = MetricsSummary::from_samples(&sparse);
    assert_eq!(summary.cpu, None);
    assert_eq!(summary.ram, None);
    assert_eq!(summary.ram_detail, None);
    assert_eq!(summary.disk, None);
    assert_eq!(summary.disk_read, None);
    assert_eq!(summary.disk_write, None);
    assert_eq!(summary.net_down, Some(0.0));
    assert_eq!(summary.net_up, None);
    assert_eq!(summary.gpu, None);

    // Sin muestras todo queda vacío.
    assert_eq!(MetricsSummary::from_samples(&[]), MetricsSummary::default());
}

#[test]
fn captura_de_fps_solo_con_superposicion_y_fps_visible() {
    // Por defecto la superposición está apagada: no se captura.
    let mut settings = PerformanceSettings::default();
    assert!(!settings.wants_fps_capture());
    // Superposición activa: las métricas por defecto incluyen FPS.
    settings.set_overlay(true);
    assert!(settings.is_overlay_visible(MetricKind::Fps));
    assert!(settings.wants_fps_capture());
    // Quitar FPS de las métricas de la superposición detiene la captura.
    settings.toggle_overlay_metric(MetricKind::Fps);
    assert!(!settings.wants_fps_capture());
    // Volver a añadirlo la reactiva.
    settings.toggle_overlay_metric(MetricKind::Fps);
    assert!(settings.wants_fps_capture());
    // Con la superposición apagada no importa que FPS siga marcado.
    settings.set_overlay(false);
    assert!(!settings.wants_fps_capture());
}

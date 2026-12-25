use super::*;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::metrics::MetricsProvider;

use crate::{HISTORY_LEN, MAX_REFRESH_MS};
use dux_core::config::MIN_REFRESH_MS;

struct FakeProvider {
    calls: Arc<AtomicUsize>,
    samples: Vec<MetricSample>,
}

impl MetricsProvider for FakeProvider {
    fn sample(&self) -> Vec<MetricSample> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.samples.clone()
    }
}

fn temp_file(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-performance-panel-{name}-{nanos}"));
    dir.join("performance.json")
}

fn fake_monitor(refresh_ms: u32) -> (Arc<AtomicUsize>, Monitor) {
    let calls = Arc::new(AtomicUsize::new(0));
    let samples = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%"),
        MetricSample::new(MetricKind::GpuUsage, Some(40.0), "%"),
        MetricSample::new(MetricKind::CpuTemperature, None, "°C"),
    ];
    let mut settings = PerformanceSettings::default();
    settings.set_refresh_ms(refresh_ms);
    let monitor = Monitor::new(
        Box::new(FakeProvider {
            calls: Arc::clone(&calls),
            samples,
        }),
        settings,
    );
    (calls, monitor)
}

#[test]
fn muestra_inicial_y_ajustes_persisten() {
    let path = temp_file("ajustes");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (calls, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    assert_eq!(calls.load(Ordering::SeqCst), 1, "muestra inicial");
    assert_eq!(panel.samples().len(), METRIC_ORDER.len());
    assert_eq!(panel.samples()[0].kind, MetricKind::CpuUsage);
    assert_eq!(panel.samples()[0].value, Some(42.0));
    assert_eq!(
        panel.samples()[0].unit,
        "%",
        "el panel no rellena ni cambia unidades"
    );
    assert!(!panel.show_metrics());
    assert!(!panel.hud_popover_open());
    assert!(!panel.overlay_enabled());
    assert_eq!(panel.overlay_anchor(), OverlayAnchor::TopCenter);
    assert_eq!(panel.overlay_transparency(), 12);
    assert_eq!(panel.overlay_opacity(), 88);
    assert!(!panel.is_typing());
    assert_eq!(panel.history().len(MetricKind::CpuUsage), 1);

    // Ocultar una métrica actualiza monitor, muestras y archivo.
    panel.toggle_metric(MetricKind::GpuUsage);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(!panel.settings().is_visible(MetricKind::GpuUsage));
    assert_eq!(panel.samples().len(), METRIC_ORDER.len() - 1);
    assert!(
        panel
            .samples()
            .iter()
            .all(|sample| sample.kind != MetricKind::GpuUsage)
    );
    let saved = PerformanceSettings::load(&path);
    assert_eq!(saved.visible, panel.settings().visible);
    assert!(!saved.is_visible(MetricKind::GpuUsage));
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("ram_usage"));

    // Volver a mostrarla la devuelve en su posición canónica.
    panel.toggle_metric(MetricKind::GpuUsage);
    assert!(panel.settings().is_visible(MetricKind::GpuUsage));
    assert_eq!(panel.samples().len(), METRIC_ORDER.len());
    assert!(PerformanceSettings::load(&path).is_visible(MetricKind::GpuUsage));

    // Vista compacta y de vuelta.
    panel.set_compact(true);
    assert!(panel.settings().compact);
    assert!(PerformanceSettings::load(&path).compact);
    panel.set_compact(true);
    assert!(panel.settings().compact);
    panel.set_compact(false);
    assert!(!panel.settings().compact);
    assert!(!PerformanceSettings::load(&path).compact);
    assert_eq!(PerformanceSettings::load(&path).refresh_ms, MAX_REFRESH_MS);

    // Superposición y anclaje se guardan igual que el resto.
    panel.set_overlay(true);
    assert!(panel.overlay_enabled());
    assert!(PerformanceSettings::load(&path).overlay);
    panel.set_overlay(true);
    panel.set_overlay_anchor(OverlayAnchor::BottomRight);
    assert_eq!(panel.overlay_anchor(), OverlayAnchor::BottomRight);
    assert_eq!(
        PerformanceSettings::load(&path).overlay_anchor,
        OverlayAnchor::BottomRight
    );
    panel.set_overlay_anchor(OverlayAnchor::BottomRight);
    panel.set_overlay(false);
    assert!(!panel.overlay_enabled());
    assert!(!PerformanceSettings::load(&path).overlay);
    assert!(panel.notice.is_none());
}

#[test]
fn clic_en_superposicion_alterna_y_guarda() {
    let path = temp_file("clic-overlay");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    panel
        .hits
        .add(OVERLAY_TOGGLE, Rect::new(10.0, 10.0, 100.0, 30.0), 0);
    assert_eq!(panel.click(20.0, 20.0), None);
    assert!(panel.overlay_enabled());
    assert!(PerformanceSettings::load(&path).overlay);
    // Un clic fuera de las regiones cierra el selector y no cambia la superposición.
    assert_eq!(panel.click(500.0, 500.0), None);
    assert!(panel.overlay_enabled());
    panel
        .hits
        .add(OVERLAY_TOGGLE, Rect::new(10.0, 10.0, 100.0, 30.0), 0);
    panel.click(20.0, 20.0);
    assert!(!panel.overlay_enabled());
    assert!(!PerformanceSettings::load(&path).overlay);
}

#[test]
fn anclajes_de_la_superposicion_en_orden() {
    assert_eq!(
        OVERLAY_ANCHORS,
        [
            OverlayAnchor::TopCenter,
            OverlayAnchor::TopRight,
            OverlayAnchor::BottomRight,
            OverlayAnchor::BottomLeft,
        ]
    );
    let path = temp_file("anclajes");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    for (index, anchor) in OVERLAY_ANCHORS.iter().enumerate() {
        panel.hits.add(
            OVERLAY_ANCHOR,
            Rect::new(10.0, 10.0, 100.0, 26.0),
            index as u64,
        );
        assert_eq!(panel.click(20.0, 20.0), None);
        assert_eq!(panel.overlay_anchor(), *anchor, "indice {index}");
        assert_eq!(PerformanceSettings::load(&path).overlay_anchor, *anchor);
    }
    // Indice fuera de rango: no toca el anclaje actual.
    panel
        .hits
        .add(OVERLAY_ANCHOR, Rect::new(10.0, 10.0, 100.0, 26.0), 9);
    panel.click(20.0, 20.0);
    assert_eq!(panel.overlay_anchor(), OverlayAnchor::BottomLeft);
}

#[test]
fn metricas_de_superposicion_por_clic_y_persistencia() {
    let path = temp_file("overlay-metricas");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());

    // El botón de métricas del HUD (ahora en el popover) abre el selector aunque la
    // superposición esté apagada; un segundo clic lo cierra.
    panel.hits.add(
        OVERLAY_METRICS_BUTTON,
        Rect::new(10.0, 10.0, 120.0, 26.0),
        0,
    );
    panel.click(20.0, 20.0);
    assert!(panel.show_overlay_metrics());
    panel.hits.add(
        OVERLAY_METRICS_BUTTON,
        Rect::new(10.0, 10.0, 120.0, 26.0),
        0,
    );
    panel.click(20.0, 20.0);
    assert!(!panel.show_overlay_metrics());

    // Botón Métricas abre el selector del panel; el del HUD lo cierra y abre el suyo.
    panel.set_overlay(true);
    panel
        .hits
        .add(METRICS_BUTTON, Rect::new(10.0, 10.0, 100.0, 32.0), 0);
    panel.click(20.0, 20.0);
    assert!(panel.show_metrics());
    panel.hits.add(
        OVERLAY_METRICS_BUTTON,
        Rect::new(10.0, 10.0, 120.0, 26.0),
        0,
    );
    panel.click(20.0, 20.0);
    assert!(panel.show_overlay_metrics());
    assert!(!panel.show_metrics());
    assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());

    // El aspa de una métrica usa el índice de METRIC_ORDER y persiste.
    let ram_index = METRIC_ORDER
        .iter()
        .position(|kind| *kind == MetricKind::RamUsage)
        .unwrap() as u64;
    panel.hits.add(
        OVERLAY_METRIC,
        Rect::new(10.0, 40.0, 200.0, 26.0),
        ram_index,
    );
    panel.click(20.0, 50.0);
    assert!(!panel.overlay_visible().contains(&MetricKind::RamUsage));
    assert!(!panel.settings().is_overlay_visible(MetricKind::RamUsage));
    assert!(!PerformanceSettings::load(&path).is_overlay_visible(MetricKind::RamUsage));
    assert!(
        panel.show_overlay_metrics(),
        "el selector sigue abierto tras alternar"
    );

    // Un clic fuera cierra los selectores sin tocar los ajustes.
    assert_eq!(panel.click(500.0, 500.0), None);
    assert!(!panel.show_overlay_metrics());

    // Volver a activarla la reinserta en orden canónico.
    panel.toggle_overlay_metric(MetricKind::RamUsage);
    assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());
    assert!(PerformanceSettings::load(&path).is_overlay_visible(MetricKind::RamUsage));

    // El extra de OVERLAY_METRIC es el índice en METRIC_ORDER: se prueba con métricas que
    // no vienen activas por defecto y con una del conjunto por defecto.
    for kind in [
        MetricKind::GpuFan,
        MetricKind::GpuClock,
        MetricKind::DiskRead,
        MetricKind::DiskWrite,
        MetricKind::CpuFrequency,
        MetricKind::SwapUsage,
        MetricKind::DiskUsage,
        MetricKind::NetDown,
        MetricKind::NetUp,
        MetricKind::Ping,
        MetricKind::ProcessCount,
        MetricKind::Battery,
        MetricKind::Uptime,
    ] {
        let index = METRIC_ORDER.iter().position(|item| *item == kind).unwrap();
        assert_eq!(METRIC_ORDER[index], kind);
        let before = panel.settings().is_overlay_visible(kind);
        panel.hits.add(
            OVERLAY_METRIC,
            Rect::new(10.0, 40.0, 200.0, 26.0),
            index as u64,
        );
        panel.click(20.0, 50.0);
        assert_eq!(
            panel.settings().is_overlay_visible(kind),
            !before,
            "{kind:?}"
        );
        assert_eq!(
            PerformanceSettings::load(&path).is_overlay_visible(kind),
            !before
        );
        panel.hits.add(
            OVERLAY_METRIC,
            Rect::new(10.0, 40.0, 200.0, 26.0),
            index as u64,
        );
        panel.click(20.0, 50.0);
        assert_eq!(
            panel.settings().is_overlay_visible(kind),
            before,
            "{kind:?}"
        );
        assert_eq!(panel.overlay_visible(), crate::default_overlay_visible());
    }

    // Apagar la superposición cierra su selector.
    panel.hits.add(
        OVERLAY_METRICS_BUTTON,
        Rect::new(10.0, 10.0, 120.0, 26.0),
        0,
    );
    panel.click(20.0, 20.0);
    assert!(panel.show_overlay_metrics());
    panel.set_overlay(false);
    assert!(!panel.show_overlay_metrics());
}

#[test]
fn controles_de_apariencia_de_la_superposicion_por_clic() {
    assert_eq!(OVERLAY_TRANSPARENCIES, [0, 12, 30, 50, 100]);
    let path = temp_file("apariencia-overlay");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    assert_eq!(panel.overlay_opacity(), 88);
    assert_eq!(panel.overlay_transparency(), 12);
    assert!(!panel.overlay_labels_white());

    // Interruptor de etiquetas blancas (dentro del popover del HUD).
    panel
        .hits
        .add(OVERLAY_LABELS_WHITE, Rect::new(10.0, 10.0, 140.0, 24.0), 0);
    assert_eq!(panel.click(20.0, 20.0), None);
    assert!(panel.overlay_labels_white());
    assert!(PerformanceSettings::load(&path).overlay_labels_white);
    panel
        .hits
        .add(OVERLAY_LABELS_WHITE, Rect::new(10.0, 10.0, 140.0, 24.0), 0);
    panel.click(20.0, 20.0);
    assert!(!panel.overlay_labels_white());
    assert!(!PerformanceSettings::load(&path).overlay_labels_white);

    // Chips de transparencia: 0→opacidad 100, 12→88, 30→70, 50→50, 100→0; se guarda
    // `overlay_opacity` en el JSON.
    for (index, transparency) in OVERLAY_TRANSPARENCIES.iter().enumerate() {
        let expected_opacity = 100 - *transparency;
        panel.hits.add(
            OVERLAY_TRANSPARENCY,
            Rect::new(10.0, 80.0, 50.0, 24.0),
            index as u64,
        );
        panel.click(20.0, 90.0);
        assert_eq!(
            panel.overlay_transparency(),
            *transparency,
            "indice {index}"
        );
        assert_eq!(panel.overlay_opacity(), expected_opacity, "indice {index}");
        let saved = PerformanceSettings::load(&path);
        assert_eq!(saved.overlay_opacity, expected_opacity);
        assert_eq!(saved.overlay_transparency(), *transparency);
    }

    // Indice fuera de rango: conserva la transparencia actual (100 % = opacidad 0).
    panel
        .hits
        .add(OVERLAY_TRANSPARENCY, Rect::new(10.0, 80.0, 50.0, 24.0), 9);
    panel.click(20.0, 90.0);
    assert_eq!(panel.overlay_transparency(), 100);
    assert_eq!(panel.overlay_opacity(), 0);
    assert!(panel.notice.is_none());

    // Setters directos: opacidad interna 0..=100 y transparencia 0..=100.
    panel.set_overlay_opacity(10);
    assert_eq!(panel.overlay_opacity(), 10);
    assert_eq!(panel.overlay_transparency(), 90);
    assert_eq!(PerformanceSettings::load(&path).overlay_opacity, 10);
    panel.set_overlay_opacity(10);
    assert_eq!(panel.overlay_opacity(), 10);
    panel.set_overlay_transparency(200);
    assert_eq!(panel.overlay_transparency(), 100);
    assert_eq!(panel.overlay_opacity(), 0);
    assert_eq!(PerformanceSettings::load(&path).overlay_opacity, 0);
    panel.set_overlay_transparency(30);
    assert_eq!(panel.overlay_transparency(), 30);
    assert_eq!(panel.overlay_opacity(), 70);
    panel.toggle_overlay_labels_white();
    assert!(panel.overlay_labels_white());
    let saved = PerformanceSettings::load(&path);
    assert_eq!(saved.overlay_opacity, 70);
    assert!(saved.overlay_labels_white);
}

#[test]
fn metricas_con_dato_para_los_selectores() {
    let samples = vec![
        MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%"),
        MetricSample::new(MetricKind::CpuTemperature, None, "°C"),
        MetricSample::new(MetricKind::CpuFrequency, Some(3400.0), "MHz"),
        MetricSample::new(MetricKind::GpuUsage, Some(10.0), "%"),
        MetricSample::new(MetricKind::GpuPower, Some(f32::NAN), "W"),
        MetricSample::new(MetricKind::RamUsage, Some(50.0), "%"),
        MetricSample::new(MetricKind::VramUsage, Some(f32::INFINITY), "%"),
        MetricSample::new(MetricKind::SwapUsage, Some(52.0), "%"),
        MetricSample::new(MetricKind::DiskUsage, Some(90.0), "%"),
        MetricSample::new(MetricKind::NetDown, Some(0.5), "MB/s"),
        MetricSample::new(MetricKind::NetUp, Some(0.0), "MB/s"),
        MetricSample::new(MetricKind::Ping, Some(12.0), "ms"),
        MetricSample::new(MetricKind::ProcessCount, Some(312.0), ""),
        MetricSample::new(MetricKind::GpuFan, Some(45.0), "%"),
        MetricSample::new(MetricKind::GpuClock, Some(1830.0), "MHz"),
        MetricSample::new(MetricKind::DiskRead, Some(12.3), "MB/s"),
        MetricSample::new(MetricKind::DiskWrite, None, "MB/s"),
        MetricSample::new(MetricKind::Battery, Some(80.0), "%"),
        MetricSample::new(MetricKind::Uptime, Some(12_000.0), ""),
    ];
    assert_eq!(
        metrics_with_data(&samples),
        vec![
            MetricKind::CpuUsage,
            MetricKind::CpuFrequency,
            MetricKind::GpuUsage,
            MetricKind::GpuFan,
            MetricKind::GpuClock,
            MetricKind::RamUsage,
            MetricKind::SwapUsage,
            MetricKind::DiskUsage,
            MetricKind::DiskRead,
            MetricKind::NetDown,
            MetricKind::NetUp,
            MetricKind::Ping,
            MetricKind::ProcessCount,
            MetricKind::Battery,
            MetricKind::Uptime,
        ]
    );
    assert!(metrics_with_data(&[]).is_empty());
}

#[test]
fn selector_de_metricas_cabe_en_el_area_embebida() {
    // Área total embebida 628×312; con las sub-pestañas de la app el panel recibe 628×294
    // (se prueba con la cota conservadora 282). La barra mide 32 DIP desde y = 4 y el
    // selector se abre en y = 42 (bar_y + 32 + 6), igual con HUD activo o no.
    let popup_y = 42.0;
    let panel_h = 294.0;
    // 4 columnas × 6 filas = 24 celdas: el catálogo actual tiene 22 métricas (21 previas
    // + Ping; FPS ya estaba) y con las 22 con dato son 6 filas; 23 y 24 también caben.
    // 20 serían 5 filas.
    let layout = metric_popup_layout(20, true, 600.0, popup_y, panel_h);
    assert_eq!(layout.cols, 4);
    assert_eq!(layout.rows, 5);
    assert_eq!(layout.header_h, 34.0);
    assert_eq!(layout.cell_h, 24.0);
    assert_eq!(layout.panel_w, 600.0);
    assert_eq!(layout.panel_h, 34.0 + 5.0 * 24.0 + 6.0);
    assert_eq!(layout.panel_y, popup_y);
    assert!(layout.panel_y + layout.panel_h <= panel_h);
    // Cota conservadora de 282: también cabe.
    let layout = metric_popup_layout(20, true, 600.0, popup_y, 282.0);
    assert_eq!(layout.panel_y, popup_y);
    assert!(layout.panel_y + layout.panel_h <= 282.0);

    // 17 métricas con dato (esta máquina) → 5 filas; 15 → 4 filas.
    let layout = metric_popup_layout(17, true, 600.0, popup_y, panel_h);
    assert_eq!(layout.rows, 5);
    assert_eq!(layout.panel_y, popup_y);
    assert!(layout.panel_y + layout.panel_h <= panel_h);
    let layout = metric_popup_layout(15, true, 600.0, popup_y, panel_h);
    assert_eq!(layout.rows, 4);
    assert!(layout.panel_y + layout.panel_h <= panel_h);

    // El catálogo completo con dato (22/22) llena 22 celdas de las 24 disponibles y cabe.
    let todas: Vec<MetricSample> = MetricKind::ALL
        .iter()
        .map(|kind| MetricSample::new(*kind, Some(1.0), ""))
        .collect();
    let con_dato = metrics_with_data(&todas);
    assert_eq!(con_dato.len(), 22);
    let layout = metric_popup_layout(con_dato.len(), true, 600.0, popup_y, panel_h);
    assert_eq!(layout.rows, 6);
    assert_eq!(layout.panel_y, popup_y);
    assert!(layout.panel_y + layout.panel_h <= 282.0);

    // El catálogo actual (22/22 con dato) y 23/24 caben en 6 filas (máximo 4×6 = 24 celdas).
    assert_eq!(METRIC_ORDER.len(), 22);
    assert_eq!(MetricKind::ALL.len(), 22);
    for count in [METRIC_ORDER.len(), 23, 24] {
        let layout = metric_popup_layout(count, true, 600.0, popup_y, panel_h);
        assert_eq!(layout.cols, 4);
        assert_eq!(layout.rows, 6, "count {count}");
        assert_eq!(layout.panel_h, 34.0 + 6.0 * 24.0 + 6.0, "count {count}");
        assert_eq!(layout.panel_y, popup_y, "count {count}");
        assert!(layout.panel_y + layout.panel_h <= panel_h, "count {count}");
        assert!(
            layout.panel_y + layout.panel_h <= 282.0,
            "count {count} tambien en la cota 282"
        );
    }
    // Incluso 7 filas (más allá de lo previsto) caben bajo la barra en 294 sin scroll.
    let layout = metric_popup_layout(25, true, 600.0, popup_y, panel_h);
    assert_eq!(layout.rows, 7);
    assert!(layout.panel_y + layout.panel_h <= panel_h);

    // Si no cabe abajo se empuja hacia arriba; nunca queda por encima del borde.
    let layout = metric_popup_layout(METRIC_ORDER.len(), true, 600.0, 200.0, 312.0);
    assert_eq!(layout.panel_y, 312.0 - layout.panel_h - 6.0);
    // En ventana: bajo cabecera y barra (82 + 32 + 6 = 120), celdas de 30 DIP, ancho 640.
    let layout = metric_popup_layout(METRIC_ORDER.len(), false, 772.0, 120.0, 560.0);
    assert_eq!(layout.cols, 4);
    assert_eq!(layout.rows, 6);
    assert_eq!(layout.header_h, 56.0);
    assert_eq!(layout.cell_h, 30.0);
    assert_eq!(layout.panel_w, 640.0);
    assert_eq!(layout.panel_y, 120.0);
    assert!(layout.panel_y + layout.panel_h <= 560.0);
    // Si la ventana es baja, el selector se pega arriba en lugar de salirse.
    let layout = metric_popup_layout(METRIC_ORDER.len(), false, 772.0, 120.0, 200.0);
    assert_eq!(layout.panel_y, 0.0);
}

#[test]
fn boton_hud_abre_popover_y_clic_fuera_o_escape_lo_cierra() {
    let path = temp_file("popover-hud");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    assert!(!panel.hud_popover_open());

    // El botón HUD abre el popover (y cierra selectores si estaban abiertos).
    panel
        .hits
        .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
    panel
        .hits
        .add(METRICS_BUTTON, Rect::new(100.0, 10.0, 100.0, 32.0), 0);
    panel.click(20.0, 20.0);
    assert!(panel.hud_popover_open());
    assert!(!panel.show_metrics());
    assert!(!panel.show_overlay_metrics());

    // Un clic dentro del fondo del popover no lo cierra.
    panel
        .hits
        .add(HUD_POPOVER, Rect::new(200.0, 50.0, 300.0, 160.0), 0);
    panel.click(250.0, 100.0);
    assert!(panel.hud_popover_open());

    // Un clic fuera (sobre el botón Métricas de debajo) cierra el popover y NO activa
    // el botón de debajo.
    panel.click(120.0, 20.0);
    assert!(!panel.hud_popover_open());
    assert!(
        !panel.show_metrics(),
        "el clic fuera no debe activar lo de debajo"
    );

    // Volver a abrir con el botón HUD y alternar con otro clic en él.
    panel
        .hits
        .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
    panel.click(20.0, 20.0);
    assert!(panel.hud_popover_open());
    panel
        .hits
        .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
    panel.click(20.0, 20.0);
    assert!(!panel.hud_popover_open());

    // Escape cierra el popover (y el selector) y consume la tecla; sin nada abierto no.
    assert!(!panel.key(0x1B, false, false));
    panel
        .hits
        .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
    panel.click(20.0, 20.0);
    assert!(panel.hud_popover_open());
    assert!(panel.key(0x1B, false, false));
    assert!(!panel.hud_popover_open());
    assert!(!panel.key(0x1B, false, false));
    panel
        .hits
        .add(METRICS_BUTTON, Rect::new(100.0, 10.0, 100.0, 32.0), 0);
    panel.click(120.0, 20.0);
    assert!(panel.show_metrics());
    assert!(panel.key(0x1B, false, false));
    assert!(!panel.show_metrics());
    assert!(!panel.key(0x41, false, false), "otra tecla no se consume");
}

#[test]
fn controles_del_popover_no_lo_cierran_y_mantienen_estado() {
    let path = temp_file("popover-controles");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    panel
        .hits
        .add(HUD_BUTTON, Rect::new(10.0, 10.0, 80.0, 32.0), 0);
    panel.click(20.0, 20.0);
    assert!(panel.hud_popover_open());

    // Interruptor Superposición: cambia overlay y el popover sigue abierto.
    panel
        .hits
        .add(HUD_POPOVER, Rect::new(150.0, 40.0, 400.0, 170.0), 0);
    panel
        .hits
        .add(OVERLAY_TOGGLE, Rect::new(170.0, 52.0, 360.0, 26.0), 0);
    panel.click(200.0, 60.0);
    assert!(panel.overlay_enabled());
    assert!(panel.hud_popover_open());

    // Con el HUD apagado los controles del popover siguen siendo clicables.
    panel.click(200.0, 60.0);
    assert!(!panel.overlay_enabled());
    panel
        .hits
        .add(OVERLAY_ANCHOR, Rect::new(250.0, 86.0, 70.0, 24.0), 2);
    panel.click(260.0, 90.0);
    assert_eq!(panel.overlay_anchor(), OverlayAnchor::BottomRight);
    assert!(panel.hud_popover_open());
    panel
        .hits
        .add(OVERLAY_TRANSPARENCY, Rect::new(420.0, 116.0, 50.0, 24.0), 4);
    panel.click(430.0, 120.0);
    assert_eq!(panel.overlay_transparency(), 100);
    assert_eq!(panel.overlay_opacity(), 0);
    assert!(panel.hud_popover_open());

    // El botón de métricas del HUD cierra el popover y abre el selector del HUD.
    panel.hits.add(
        OVERLAY_METRICS_BUTTON,
        Rect::new(170.0, 170.0, 360.0, 28.0),
        0,
    );
    panel.click(200.0, 180.0);
    assert!(!panel.hud_popover_open());
    assert!(panel.show_overlay_metrics());
}

#[test]
fn rejilla_agrupada_por_familias() {
    // Todas las métricas tienen familia y el orden de bloques es CPU, GPU, Memoria,
    // Sistema y Red.
    for kind in METRIC_ORDER {
        assert!(MetricGroup::ALL.contains(&metric_group(kind)), "{kind:?}");
    }
    assert_eq!(metric_group(MetricKind::CpuUsage), MetricGroup::Cpu);
    assert_eq!(metric_group(MetricKind::CpuTemperature), MetricGroup::Cpu);
    assert_eq!(metric_group(MetricKind::GpuUsage), MetricGroup::Gpu);
    assert_eq!(metric_group(MetricKind::GpuFan), MetricGroup::Gpu);
    assert_eq!(metric_group(MetricKind::GpuClock), MetricGroup::Gpu);
    assert_eq!(metric_group(MetricKind::Fps), MetricGroup::Gpu);
    assert_eq!(metric_group(MetricKind::RamUsage), MetricGroup::Memory);
    assert_eq!(metric_group(MetricKind::VramUsage), MetricGroup::Memory);
    assert_eq!(metric_group(MetricKind::SwapUsage), MetricGroup::Memory);
    assert_eq!(metric_group(MetricKind::DiskUsage), MetricGroup::System);
    assert_eq!(metric_group(MetricKind::ProcessCount), MetricGroup::System);
    assert_eq!(metric_group(MetricKind::Battery), MetricGroup::System);
    assert_eq!(metric_group(MetricKind::Uptime), MetricGroup::System);
    assert_eq!(metric_group(MetricKind::NetDown), MetricGroup::Network);
    assert_eq!(metric_group(MetricKind::NetUp), MetricGroup::Network);
    assert_eq!(metric_group(MetricKind::Ping), MetricGroup::Network);

    let counts: Vec<(MetricGroup, usize)> = MetricGroup::ALL
        .iter()
        .map(|group| {
            (
                *group,
                METRIC_ORDER
                    .iter()
                    .filter(|kind| metric_group(**kind) == *group)
                    .count(),
            )
        })
        .collect();
    // Todos los bloques tienen métricas y el total cubre el catálogo completo.
    assert!(counts.iter().all(|(_, count)| *count >= 2), "{counts:?}");
    assert_eq!(
        counts.iter().map(|(_, count)| *count).sum::<usize>(),
        METRIC_ORDER.len()
    );

    // Vista extendida en 2 columnas con rótulos: una tarjeta por métrica, una cabecera
    // por bloque y cada bloque arranca en su fila; sin huecos por bloques vacíos.
    let plan = plan_grouped_grid(&counts, 2, CARD_H_EXTENDED, true);
    assert_eq!(plan.headers.len(), MetricGroup::ALL.len());
    assert_eq!(plan.cards.len(), METRIC_ORDER.len());
    let mut y = 0.0_f32;
    let mut card_index = 0usize;
    for (position, (group, count)) in counts.iter().enumerate() {
        assert_eq!(plan.headers[position], (*group, y), "{group:?}");
        y += GROUP_LABEL_H;
        let rows = count.div_ceil(2);
        // Primera tarjeta del bloque: columna 0 y justo bajo su cabecera.
        assert_eq!(plan.cards[card_index], (y, 0), "{group:?}");
        for row in 0..rows {
            for col in 0..2 {
                if row * 2 + col < *count {
                    assert_eq!(
                        plan.cards[card_index + row * 2 + col],
                        (y + row as f32 * (CARD_H_EXTENDED + CARD_GAP), col),
                        "{group:?}"
                    );
                }
            }
        }
        card_index += *count;
        y += rows as f32 * CARD_H_EXTENDED + rows.saturating_sub(1) as f32 * CARD_GAP;
        if position + 1 < counts.len() {
            y += GROUP_GAP;
            assert_eq!(plan.headers[position + 1].1, y, "{group:?}");
        }
    }
    assert_eq!(plan.content_h, y);
    assert_eq!(card_index, METRIC_ORDER.len());
    // Orden de bloques fijo: CPU, GPU, Memoria, Sistema, Red.
    let headers: Vec<MetricGroup> = plan.headers.iter().map(|(group, _)| *group).collect();
    assert_eq!(headers, MetricGroup::ALL.to_vec());

    // Vista compacta sin rótulos: mismas tarjetas y menos alto.
    let compact = plan_grouped_grid(&counts, 3, CARD_H_COMPACT, false);
    assert!(compact.headers.is_empty());
    assert_eq!(compact.cards.len(), METRIC_ORDER.len());
    assert!(compact.content_h < plan.content_h);

    // Bloques vacíos no generan cabecera ni hueco.
    let solo_red = [(MetricGroup::Cpu, 0), (MetricGroup::Network, 2)];
    let plan = plan_grouped_grid(&solo_red, 2, CARD_H_EXTENDED, true);
    assert_eq!(plan.headers, vec![(MetricGroup::Network, 0.0)]);
    assert_eq!(plan.cards.len(), 2);
    assert_eq!(plan.content_h, GROUP_LABEL_H + CARD_H_EXTENDED);
    let vacio = [(MetricGroup::Cpu, 0), (MetricGroup::Gpu, 0)];
    let plan = plan_grouped_grid(&vacio, 2, CARD_H_EXTENDED, true);
    assert!(plan.headers.is_empty());
    assert!(plan.cards.is_empty());
    assert_eq!(plan.content_h, 0.0);

    // La red agrupada tiene bajada, subida y ping; el ping queda detrás de las tasas y
    // en 2 columnas ocupa la segunda fila del bloque sin cambiar el código del plan.
    let red: Vec<MetricKind> = METRIC_ORDER
        .iter()
        .copied()
        .filter(|kind| metric_group(*kind) == MetricGroup::Network)
        .collect();
    assert_eq!(
        red,
        vec![MetricKind::NetDown, MetricKind::NetUp, MetricKind::Ping]
    );
    let plan_red_3 = plan_grouped_grid(
        &[
            (MetricGroup::Cpu, 4),
            (MetricGroup::Gpu, 6),
            (MetricGroup::Memory, 3),
            (MetricGroup::System, 6),
            (MetricGroup::Network, 3),
        ],
        2,
        CARD_H_EXTENDED,
        true,
    );
    assert_eq!(plan_red_3.cards.len(), 22);
    assert_eq!(plan_red_3.headers.len(), 5);
    assert!(plan_red_3.content_h > plan.content_h - 1.0);
}

#[test]
fn umbrales_de_aviso_por_metrica() {
    // CPU: > 90 aviso, > 97 peligro.
    assert_eq!(metric_alert(MetricKind::CpuUsage, 89.9), None);
    assert_eq!(metric_alert(MetricKind::CpuUsage, 90.0), None);
    assert_eq!(
        metric_alert(MetricKind::CpuUsage, 90.1),
        Some(MetricAlert::Warning)
    );
    assert_eq!(
        metric_alert(MetricKind::CpuUsage, 97.0),
        Some(MetricAlert::Warning)
    );
    assert_eq!(
        metric_alert(MetricKind::CpuUsage, 97.1),
        Some(MetricAlert::Danger)
    );
    // Temperaturas: > 85 aviso, > 95 peligro.
    assert_eq!(metric_alert(MetricKind::CpuTemperature, 85.0), None);
    assert_eq!(
        metric_alert(MetricKind::CpuTemperature, 85.1),
        Some(MetricAlert::Warning)
    );
    assert_eq!(
        metric_alert(MetricKind::GpuTemperature, 86.0),
        Some(MetricAlert::Warning)
    );
    assert_eq!(
        metric_alert(MetricKind::GpuTemperature, 95.1),
        Some(MetricAlert::Danger)
    );
    // RAM: > 90 aviso, > 97 peligro.
    assert_eq!(metric_alert(MetricKind::RamUsage, 90.0), None);
    assert_eq!(
        metric_alert(MetricKind::RamUsage, 91.0),
        Some(MetricAlert::Warning)
    );
    assert_eq!(
        metric_alert(MetricKind::RamUsage, 97.5),
        Some(MetricAlert::Danger)
    );
    // Disco: > 95 aviso, > 99 peligro.
    assert_eq!(metric_alert(MetricKind::DiskUsage, 95.0), None);
    assert_eq!(
        metric_alert(MetricKind::DiskUsage, 95.5),
        Some(MetricAlert::Warning)
    );
    assert_eq!(
        metric_alert(MetricKind::DiskUsage, 99.5),
        Some(MetricAlert::Danger)
    );
    // El resto de métricas nunca avisa y los valores no finitos tampoco.
    assert_eq!(metric_alert(MetricKind::GpuUsage, 100.0), None);
    assert_eq!(metric_alert(MetricKind::SwapUsage, 99.0), None);
    assert_eq!(metric_alert(MetricKind::CpuUsage, f32::NAN), None);
    assert_eq!(metric_alert(MetricKind::CpuUsage, f32::INFINITY), None);
    // La etiqueta de grupo tiene respaldo en los cinco bloques.
    for group in MetricGroup::ALL {
        assert!(!group.fallback().is_empty());
        assert!(group.label_key().starts_with("performance.group."));
        assert_eq!(group_label(group), group.fallback().to_uppercase());
    }
}

#[test]
fn chips_y_alto_del_popover_caben_en_el_area_embebida() {
    // Popover embebido: ancho 420 dentro de inner_w = 600, área de 628×294 bajo la barra.
    let width = 600.0_f32.min(420.0);
    let inner = width - 24.0;
    let transparency_chip = (inner - POPOVER_TRANSPARENCY_LABEL_W - POPOVER_CHIP_GAP * 4.0) / 5.0;
    assert!(
        transparency_chip >= 24.0,
        "chip de transparencia demasiado estrecho: {transparency_chip}"
    );
    let anchor_chip = (inner - POPOVER_ANCHOR_LABEL_W - POPOVER_CHIP_GAP * 3.0) / 4.0;
    assert!(
        anchor_chip >= 80.0,
        "chip de ancla demasiado estrecho: {anchor_chip}"
    );
    // Alto: pad 12 + 26 + 6 + 24 + 6 + 24 + 6 + 24 + 6 + 28 + 12 = 174.
    let height = 12.0 + 26.0 + 6.0 + 24.0 + 6.0 + 24.0 + 6.0 + 24.0 + 6.0 + 28.0 + 12.0;
    assert_eq!(height, 174.0);
    // Bajo la barra (y = 42 en módulo) cabe de sobra en 294 y también en la cota 282.
    assert!(42.0 + height <= 282.0);
    // Y deja ver la rejilla por debajo: 42 + 174 = 216 < 294.
    assert_eq!(42.0 + height, 216.0);
}

#[test]
fn etiquetas_y_formato_de_las_metricas_nuevas_en_tarjetas() {
    // value_parts da el formato compacto de uptime y las unidades nuevas.
    let uptime = MetricSample::new(MetricKind::Uptime, Some(12_000.0), "");
    assert_eq!(value_parts(&uptime), Some(("3h20m".to_string(), "")));
    assert_eq!(display_value(&uptime), "3 h 20 min");
    let fan = MetricSample::new(MetricKind::GpuFan, Some(45.0), "%");
    assert_eq!(value_parts(&fan), Some(("45".to_string(), "%")));
    let clock = MetricSample::new(MetricKind::GpuClock, Some(1830.0), "MHz");
    assert_eq!(value_parts(&clock), Some(("1830".to_string(), "MHz")));
    let read = MetricSample::new(MetricKind::DiskRead, Some(12.3), "MB/s");
    assert_eq!(value_parts(&read), Some(("12.30".to_string(), "MB/s")));
    let battery = MetricSample::new(MetricKind::Battery, Some(80.0), "%");
    assert_eq!(value_parts(&battery), Some(("80".to_string(), "%")));
    let ping = MetricSample::new(MetricKind::Ping, Some(12.0), "ms");
    assert_eq!(value_parts(&ping), Some(("12".to_string(), "ms")));
    assert_eq!(sample_text(&ping), "12 ms");
    let ping_bajo = MetricSample::new(MetricKind::Ping, Some(0.0), "ms");
    assert_eq!(value_parts(&ping_bajo), Some(("<1".to_string(), "ms")));
    assert_eq!(sample_text(&ping_bajo), "<1 ms");
    // Etiquetas de respaldo (sin i18n cargado) para las métricas nuevas.
    for (kind, label, key) in [
        (
            MetricKind::GpuFan,
            "Ventilador de GPU",
            "performance.metric.gpu_fan",
        ),
        (
            MetricKind::GpuClock,
            "Reloj de GPU",
            "performance.metric.gpu_clock",
        ),
        (
            MetricKind::DiskRead,
            "Disco (lectura)",
            "performance.metric.disk_read",
        ),
        (
            MetricKind::DiskWrite,
            "Disco (escritura)",
            "performance.metric.disk_write",
        ),
        (MetricKind::Battery, "Batería", "performance.metric.battery"),
        (
            MetricKind::Uptime,
            "Tiempo encendido",
            "performance.metric.uptime",
        ),
        (MetricKind::Ping, "Ping", "performance.metric.ping"),
    ] {
        assert_eq!(metric_label_key(kind), key);
        assert_eq!(metric_label(kind), label);
    }
}

#[test]
fn sin_ruta_no_guarda_pero_aplica_los_cambios() {
    let (calls, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, None);
    let initial = calls.load(Ordering::SeqCst);
    panel.toggle_metric(MetricKind::Fps);
    assert!(!panel.settings().is_visible(MetricKind::Fps));
    assert_eq!(calls.load(Ordering::SeqCst), initial + 1);
    panel.set_compact(true);
    assert!(panel.settings().compact);
    panel.set_overlay(true);
    assert!(panel.overlay_enabled());
    assert_eq!(panel.click(1.0, 1.0), None);
    assert!(!panel.key(0x41, false, false));
    assert!(!panel.char_input('a'));
    assert!(!panel.paste("x"));
    assert!(!panel.wheel(-120));
    assert_eq!(panel.copy(), None);
}

#[test]
fn tick_y_advance_respetan_el_refresco() {
    let (calls, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, None);
    let initial = calls.load(Ordering::SeqCst);
    assert_eq!(initial, 1);
    assert!(panel.wants_ticks());
    panel.tick();
    assert_eq!(calls.load(Ordering::SeqCst), initial);
    let last = panel.monitor.last_sample_ms().expect("muestra inicial");
    panel.advance(last + 999);
    assert_eq!(calls.load(Ordering::SeqCst), initial);
    panel.advance(last + MAX_REFRESH_MS as u64);
    assert_eq!(calls.load(Ordering::SeqCst), initial + 1);
    panel.advance(last + MAX_REFRESH_MS as u64 + 10);
    assert_eq!(calls.load(Ordering::SeqCst), initial + 1);
}

#[test]
fn historial_crece_con_cada_muestra_y_se_acota() {
    let (_, monitor) = fake_monitor(MIN_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, None);
    assert_eq!(panel.history().len(MetricKind::CpuUsage), 1);
    let mut now = panel.monitor.last_sample_ms().unwrap();
    for _ in 0..(HISTORY_LEN + 10) {
        now += u64::from(MIN_REFRESH_MS);
        panel.advance(now);
    }
    assert_eq!(panel.history().len(MetricKind::CpuUsage), HISTORY_LEN);
    assert_eq!(
        panel.history().values(MetricKind::CpuUsage).back(),
        Some(&42.0)
    );
    // La métrica sin dato no acumula historial.
    assert!(panel.history().is_empty(MetricKind::CpuTemperature));
}

#[test]
fn archivo_corrupto_no_rompe_el_panel() {
    let path = temp_file("corrupto");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ esto no es json").unwrap();
    let (_, monitor) = fake_monitor(MIN_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, Some(path.clone()));
    panel.set_compact(true);
    assert!(
        panel.notice.is_none(),
        "guardar reemplaza el archivo corrupto"
    );
    assert!(PerformanceSettings::load(&path).compact);
}

#[test]
fn formato_de_valor_con_na_traducido() {
    let percent = MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%");
    assert_eq!(sample_text(&percent), "42%");
    let power = MetricSample::new(MetricKind::CpuPower, Some(35.26), "W");
    assert_eq!(sample_text(&power), "35.3 W");
    let temp = MetricSample::new(MetricKind::CpuTemperature, Some(45.0), "°C");
    assert_eq!(sample_text(&temp), "45°C");
    let fps = MetricSample::new(MetricKind::Fps, Some(144.0), "FPS");
    assert_eq!(sample_text(&fps), "144 FPS");
    let na = tr("performance.na", "N/D");
    assert_eq!(
        sample_text(&MetricSample::new(MetricKind::CpuTemperature, None, "°C")),
        na
    );
    assert_eq!(
        sample_text(&MetricSample::new(MetricKind::Fps, Some(f32::NAN), "FPS")),
        na
    );
    assert_eq!(
        sample_text(&MetricSample::new(
            MetricKind::GpuPower,
            Some(f32::INFINITY),
            "W"
        )),
        na
    );

    // Separación número/unidad para las tarjetas; sin dato no hay partes.
    assert_eq!(value_parts(&percent), Some(("42".into(), "%")));
    assert_eq!(value_parts(&power), Some(("35.3".into(), "W")));
    assert_eq!(value_parts(&temp), Some(("45".into(), "°C")));
    assert_eq!(value_parts(&fps), Some(("144".into(), "FPS")));
    assert_eq!(
        value_parts(&MetricSample::new(
            MetricKind::CpuFrequency,
            Some(3399.6),
            "MHz"
        )),
        Some(("3400".into(), "MHz"))
    );
    assert_eq!(
        value_parts(&MetricSample::new(MetricKind::NetDown, Some(0.845), "MB/s")),
        Some(("0.85".into(), "MB/s"))
    );
    assert_eq!(
        value_parts(&MetricSample::new(MetricKind::NetUp, Some(123.45), "MB/s")),
        Some(("123.4".into(), "MB/s"))
    );
    assert_eq!(
        value_parts(&MetricSample::new(
            MetricKind::ProcessCount,
            Some(312.0),
            ""
        )),
        Some(("312".into(), ""))
    );
    assert_eq!(
        value_parts(&MetricSample::new(MetricKind::SwapUsage, Some(52.34), "%")),
        Some(("52.3".into(), "%"))
    );
    assert_eq!(
        value_parts(&MetricSample::new(MetricKind::DiskUsage, Some(90.01), "%")),
        Some(("90".into(), "%"))
    );
    // Unidad vacía en el contrato usa la unidad por defecto (procesos: sin unidad).
    assert_eq!(
        value_parts(&MetricSample::new(
            MetricKind::ProcessCount,
            Some(282.0),
            ""
        )),
        Some(("282".into(), ""))
    );
    assert_eq!(
        value_parts(&MetricSample::new(MetricKind::CpuTemperature, None, "°C")),
        None
    );
}

#[test]
fn boton_fps_emite_start_stop_y_no_emite_en_curso() {
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, None);
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Inactive);
    assert_eq!(FPS_BUTTON, "performance.fps.toggle");
    assert_eq!(FPS_START_TARGET, "fps:start");
    assert_eq!(FPS_STOP_TARGET, "fps:stop");

    // Inactivo: el clic pasa a Starting y pide arrancar.
    panel
        .hits
        .add(FPS_BUTTON, Rect::new(100.0, 200.0, 110.0, 24.0), 0);
    assert_eq!(
        panel.click(120.0, 210.0),
        Some(PanelAction::Open(FPS_START_TARGET.to_string()))
    );
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Starting);

    // Starting: no emite nada ni sale de Starting (evita dobles clics).
    assert_eq!(panel.click(120.0, 210.0), None);
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Starting);

    // Activo: el clic pasa a Stopping y pide detener.
    panel.set_fps_ui_state(FpsUiState::Active {
        source: Some(FpsSource::FrameView),
    });
    assert_eq!(
        panel.click(120.0, 210.0),
        Some(PanelAction::Open(FPS_STOP_TARGET.to_string()))
    );
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Stopping);

    // Stopping: tampoco emite.
    assert_eq!(panel.click(120.0, 210.0), None);
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Stopping);

    // Fallo: el botón reintenta el arranque.
    panel.set_fps_ui_state(FpsUiState::Failed("access denied".into()));
    assert_eq!(
        panel.click(120.0, 210.0),
        Some(PanelAction::Open(FPS_START_TARGET.to_string()))
    );
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Starting);

    // Un clic fuera del botón no cambia el estado ni emite.
    panel.set_fps_ui_state(FpsUiState::Inactive);
    assert_eq!(panel.click(500.0, 500.0), None);
    assert_eq!(panel.fps_ui_state(), &FpsUiState::Inactive);

    // Recetas de la app: Ok deja Activo con la fuente, Err guarda el mensaje.
    assert_eq!(
        panel.fps_ui_state(),
        &FpsUiState::Inactive,
        "set_fps_ui_state solo cambia el estado"
    );
    assert_eq!(FpsSource::FrameView.label(), "FrameView");
    assert_eq!(FpsSource::PresentMon.label(), "PresentMon");
}

#[test]
fn errores_de_fps_se_mapean_a_claves() {
    // Permisos: access denied, grupo de Performance Log Users, privilegios insuficientes.
    for error in [
        "PresentMon no pudo iniciar la captura: failed to start trace session: access denied",
        "PresentMon terminó al arrancar (código 6): Access is denied",
        "hace falta pertenecer al grupo \"Performance Log Users\"",
        "insufficient privileges",
        "requiere administrador",
    ] {
        assert_eq!(
            fps_error_key(error),
            "performance.fps.requires_admin",
            "{error}"
        );
    }
    // Falta la fuente o el sidecar.
    for error in [
        "no se encontró PresentMon (presentmon/PresentMon.exe); ejecuta scripts/fetch-presentmon.ps1 o revisa la instalación",
        "no se encontró el sidecar de FrameView (frameview/fv-fps.exe); ejecuta scripts/build-fps-helper.ps1 o revisa la instalación",
        "falta PresentMon",
        "no está instalado el componente de captura",
        "no hay fuente de FPS disponible: FrameView SDK no esta instalado (requiere NVIDIA App) y no se encontro PresentMon (vendor/bin/presentmon/PresentMon.exe); PresentMon sin permisos necesita administrador o pertenecer al grupo \"Performance Log Users\"",
    ] {
        assert_eq!(fps_error_key(error), "performance.fps.missing", "{error}");
    }
    // Cualquier otro fallo usa `failed` con el error recortado.
    assert_eq!(
        fps_error_key(
            "PresentMon no pudo iniciar la captura: PresentMon terminó al arrancar (código 6)"
        ),
        "performance.fps.failed"
    );
    assert_eq!(
        fps_error_key(
            "el sidecar de FrameView no confirmó el arranque en 6000 ms (sin respuesta del SDK)"
        ),
        "performance.fps.failed"
    );
    assert_eq!(
        fps_error_key("otro fallo cualquiera"),
        "performance.fps.failed"
    );
    assert_eq!(fps_error_key(""), "performance.fps.failed");

    // Mensajes visibles: los de permisos y falta no llevan `{error}`.
    let admin = fps_failure_text("PresentMon: access denied");
    assert!(admin.to_lowercase().contains("administrador"), "{admin}");
    let missing = fps_failure_text("no se encontró PresentMon");
    assert!(missing.to_lowercase().contains("falta"), "{missing}");
    // `failed`: el error se normaliza, se recorta a 90 caracteres y acaba en elipsis.
    let long = format!("  fallo   raro\n{}  ", "x".repeat(200));
    let failed = fps_failure_text(&long);
    assert!(failed.contains("fallo raro"), "{failed}");
    assert!(!failed.contains('\n'), "{failed}");
    assert!(failed.contains('…'), "{failed}");
    let short = truncate_fps_error("  fallo   raro\n", FPS_ERROR_MAX_CHARS);
    assert_eq!(short, "fallo raro");
    let trimmed = truncate_fps_error(&"y".repeat(200), FPS_ERROR_MAX_CHARS);
    assert_eq!(trimmed.chars().count(), FPS_ERROR_MAX_CHARS);
    assert!(trimmed.ends_with('…'));
    // El texto completo no supera el prefijo + 90 caracteres de error.
    let prefix = failed
        .split_once("fallo raro")
        .map(|(before, _)| before.chars().count())
        .unwrap_or(0);
    assert!(failed.chars().count() <= prefix + FPS_ERROR_MAX_CHARS);
}

#[test]
fn nota_de_sin_datos_omite_fps_solo_con_captura_activa() {
    let hidden = [
        MetricKind::CpuTemperature,
        MetricKind::Fps,
        MetricKind::Battery,
    ];
    assert_eq!(
        note_hidden_kinds(&hidden, false),
        vec![
            MetricKind::CpuTemperature,
            MetricKind::Fps,
            MetricKind::Battery
        ]
    );
    assert_eq!(
        note_hidden_kinds(&hidden, true),
        vec![MetricKind::CpuTemperature, MetricKind::Battery]
    );
    assert_eq!(note_hidden_kinds(&[MetricKind::Fps], true), Vec::new());
}

fn render_panel(
    panel: &mut PerformancePanel,
    theme: &Theme,
    size: (f32, f32),
    embedded: bool,
) -> Option<Vec<Region>> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(size.0 as u32, size.1 as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    let hits = target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                if embedded {
                    panel.draw_embedded(painter, theme, size)
                } else {
                    panel.draw(painter, theme, size)
                }
            })
        })
        .ok()?;
    Some(hits.regions().to_vec())
}

#[test]
fn fila_fps_se_dibuja_en_todos_los_estados_y_vistas() {
    let theme = Theme::dark();
    let (_, monitor) = fake_monitor(MAX_REFRESH_MS);
    let mut panel = PerformancePanel::new(monitor, None);
    let states = [
        (FpsUiState::Inactive, true),
        (FpsUiState::Starting, false),
        (
            FpsUiState::Active {
                source: Some(FpsSource::FrameView),
            },
            true,
        ),
        (
            FpsUiState::Active {
                source: Some(FpsSource::PresentMon),
            },
            true,
        ),
        (FpsUiState::Active { source: None }, true),
        (FpsUiState::Stopping, false),
        (
            FpsUiState::Failed(
                "PresentMon no pudo iniciar la captura: failed to start trace session: access denied"
                    .into(),
            ),
            true,
        ),
        (
            FpsUiState::Failed(format!("fallo largo {}", "z".repeat(240))),
            true,
        ),
    ];
    for (state, button_expected) in states {
        panel.set_fps_ui_state(state.clone());
        for compact in [false, true] {
            panel.set_compact(compact);
            for embedded in [true, false] {
                let size = if embedded {
                    (628.0, 294.0)
                } else {
                    (700.0, 540.0)
                };
                let regions =
                    render_panel(&mut panel, &theme, size, embedded).expect("bitmap de pruebas");
                let buttons: Vec<&Region> = regions.iter().filter(|r| r.id == FPS_BUTTON).collect();
                assert_eq!(
                    !buttons.is_empty(),
                    button_expected,
                    "{state:?} compacta={compact} embebido={embedded}"
                );
                for region in buttons {
                    let r = region.rect;
                    assert!(r.w > 0.0 && r.h > 0.0, "{state:?}");
                    assert!(r.x >= 14.0 && r.x + r.w <= size.0 - 14.0 + 0.5, "{state:?}");
                    assert!(r.y >= 44.0, "la fila de FPS no invade la barra: {state:?}");
                    assert!(r.y + r.h <= size.1 - 2.0 + 0.5, "{state:?}");
                }
            }
        }
    }
    // La vista compacta también conserva el botón (se dibuja igual que la extendida).
    panel.set_compact(true);
    panel.set_fps_ui_state(FpsUiState::Inactive);
    let regions = render_panel(&mut panel, &theme, (628.0, 294.0), true).expect("bitmap");
    assert!(regions.iter().any(|r| r.id == FPS_BUTTON));
    assert!(
        regions
            .iter()
            .any(|r| r.id == VIEW_EXTENDED && r.rect.w > 0.0),
        "la barra superior sigue presente"
    );
}

use super::*;

#[test]
fn muestra_ausente_y_con_detalle() {
    let ausente = MetricSample::new(MetricKind::GpuTemperature, None, "°C");
    assert_eq!(ausente.value, None);
    assert_eq!(ausente.unit, "°C");
    assert!(ausente.detail.is_none());

    let con_detalle = MetricSample::new(MetricKind::GpuUsage, Some(42.0), "%").with_detail("GPU 0");
    assert_eq!(con_detalle.value, Some(42.0));
    assert_eq!(con_detalle.detail.as_deref(), Some("GPU 0"));
}

#[test]
fn catalogo_completo_en_orden_canonico() {
    // 20 variantes previas + Ping = 21.
    assert_eq!(MetricKind::ALL.len(), 21);
    let mut vistos = Vec::new();
    for kind in MetricKind::ALL {
        assert!(!vistos.contains(kind), "duplicada: {kind:?}");
        vistos.push(*kind);
    }
    assert_eq!(MetricKind::ALL[2], MetricKind::CpuFrequency);
    assert_eq!(MetricKind::ALL[6], MetricKind::GpuFan);
    assert_eq!(MetricKind::ALL[7], MetricKind::GpuClock);
    assert_eq!(MetricKind::ALL[11], MetricKind::SwapUsage);
    assert_eq!(MetricKind::ALL[12], MetricKind::DiskUsage);
    assert_eq!(MetricKind::ALL[13], MetricKind::DiskRead);
    assert_eq!(MetricKind::ALL[14], MetricKind::DiskWrite);
    assert_eq!(MetricKind::ALL[15], MetricKind::NetDown);
    assert_eq!(MetricKind::ALL[16], MetricKind::NetUp);
    assert_eq!(MetricKind::ALL[17], MetricKind::Ping);
    assert_eq!(MetricKind::ALL[18], MetricKind::ProcessCount);
    assert_eq!(MetricKind::ALL[19], MetricKind::Battery);
    assert_eq!(MetricKind::ALL[20], MetricKind::Uptime);
}

use super::*;

#[test]
fn muestra_ausente_y_con_detalle() {
    let ausente = MetricSample::new(MetricKind::CpuTemperature, None, "°C");
    assert_eq!(ausente.value, None);
    assert_eq!(ausente.unit, "°C");
    assert!(ausente.detail.is_none());

    let con_detalle = MetricSample::new(MetricKind::GpuUsage, Some(42.0), "%").with_detail("GPU 0");
    assert_eq!(con_detalle.value, Some(42.0));
    assert_eq!(con_detalle.detail.as_deref(), Some("GPU 0"));
}

#[test]
fn catalogo_completo_en_orden_canonico() {
    // 21 variantes previas + Ping = 22.
    assert_eq!(MetricKind::ALL.len(), 22);
    let mut vistos = Vec::new();
    for kind in MetricKind::ALL {
        assert!(!vistos.contains(kind), "duplicada: {kind:?}");
        vistos.push(*kind);
    }
    assert_eq!(MetricKind::ALL[3], MetricKind::CpuFrequency);
    assert_eq!(MetricKind::ALL[7], MetricKind::GpuFan);
    assert_eq!(MetricKind::ALL[8], MetricKind::GpuClock);
    assert_eq!(MetricKind::ALL[12], MetricKind::SwapUsage);
    assert_eq!(MetricKind::ALL[13], MetricKind::DiskUsage);
    assert_eq!(MetricKind::ALL[14], MetricKind::DiskRead);
    assert_eq!(MetricKind::ALL[15], MetricKind::DiskWrite);
    assert_eq!(MetricKind::ALL[16], MetricKind::NetDown);
    assert_eq!(MetricKind::ALL[17], MetricKind::NetUp);
    assert_eq!(MetricKind::ALL[18], MetricKind::Ping);
    assert_eq!(MetricKind::ALL[19], MetricKind::ProcessCount);
    assert_eq!(MetricKind::ALL[20], MetricKind::Battery);
    assert_eq!(MetricKind::ALL[21], MetricKind::Uptime);
}

use super::*;
use dux_contracts::metrics::MetricKind;

#[test]
fn muestra_real_cubre_todas_las_metricas() {
    let sensors = WindowsSensors::new().expect("sensores");
    let first = sensors.sample();
    assert_eq!(first.len(), MetricKind::ALL.len());
    for (sample, kind) in first.iter().zip(MetricKind::ALL) {
        assert_eq!(sample.kind, *kind);
        if let Some(value) = sample.value {
            assert!(value.is_finite(), "{:?} no finito: {value}", sample.kind);
            assert!(value >= 0.0, "{:?} negativo: {value}", sample.kind);
            if matches!(
                sample.kind,
                MetricKind::CpuUsage
                    | MetricKind::GpuUsage
                    | MetricKind::RamUsage
                    | MetricKind::VramUsage
                    | MetricKind::SwapUsage
                    | MetricKind::DiskUsage
            ) {
                assert!(value <= 100.0, "{:?} fuera de rango: {value}", sample.kind);
            }
            if sample.kind == MetricKind::ProcessCount {
                assert!(value >= 1.0, "procesos: {value}");
            }
        }
    }

    // Segunda muestra: ejercita el delta de CPU y la reutilización del query PDH.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let second = sensors.sample();
    assert_eq!(second.len(), MetricKind::ALL.len());
    let by_kind = |kind: MetricKind| {
        second
            .iter()
            .find(|sample| sample.kind == kind)
            .expect("muestra presente")
    };
    assert!(matches!(
        by_kind(MetricKind::CpuUsage).value,
        Some(value) if (0.0..=100.0).contains(&value)
    ));
    // Sin driver de kernel esta métrica sigue sin dato.
    assert_eq!(by_kind(MetricKind::CpuPower).value, None);
    // Sin captura de FPS activa esta métrica sigue sin dato.
    assert_eq!(by_kind(MetricKind::Fps).value, None);
    // Ping: siempre presente; 0 ms por defecto y RTT real en ms solo si el primer plano lo expone.
    let ping = by_kind(MetricKind::Ping)
        .value
        .expect("ping siempre presente");
    assert!(
        ping.is_finite() && ping >= 0.0,
        "ping fuera de rango: {ping}"
    );
    // GPU: con NVML hay temperatura, potencia, ventilador y reloj; sin NVML quedan en N/D.
    for kind in [
        MetricKind::GpuTemperature,
        MetricKind::GpuPower,
        MetricKind::GpuFan,
        MetricKind::GpuClock,
    ] {
        if let Some(value) = by_kind(kind).value {
            assert!(value.is_finite() && value >= 0.0, "{kind:?}: {value}");
        }
    }
    if let Some(fan) = by_kind(MetricKind::GpuFan).value {
        assert!(fan <= 100.0, "ventilador fuera de rango: {fan}");
    }
    if let Some(clock) = by_kind(MetricKind::GpuClock).value {
        assert!(clock > 0.0, "reloj invalido: {clock}");
    }
    // Batería: 0..=100 si existe; en sobremesa es N/D.
    if let Some(battery) = by_kind(MetricKind::Battery).value {
        assert!((0.0..=100.0).contains(&battery));
    }
    // Uptime: segundos desde el arranque, siempre presente y creciente.
    let uptime = by_kind(MetricKind::Uptime).value.expect("uptime presente");
    assert!(uptime.is_finite() && uptime > 0.0);
    let uptime_later = sensors
        .sample()
        .into_iter()
        .find(|sample| sample.kind == MetricKind::Uptime)
        .and_then(|sample| sample.value)
        .expect("uptime presente");
    assert!(uptime_later >= uptime);
    // E/S de disco: si el sistema expone IOCTL_DISK_PERFORMANCE hay tasas no negativas.
    for kind in [MetricKind::DiskRead, MetricKind::DiskWrite] {
        let sample = by_kind(kind);
        assert_eq!(sample.unit, "MB/s");
        if let Some(value) = sample.value {
            assert!(value.is_finite() && value >= 0.0, "{kind:?}: {value}");
        }
    }

    let ram = by_kind(MetricKind::RamUsage);
    assert!(ram.value.is_some());
    assert!(ram.detail.is_some());

    // Sensores ampliados con sysinfo: finitos, no negativos y con detalle donde aplica.
    for kind in [
        MetricKind::NetDown,
        MetricKind::NetUp,
        MetricKind::ProcessCount,
    ] {
        let sample = by_kind(kind);
        let value = sample.value.expect("tasa o conteo presentes");
        assert!(value.is_finite() && value >= 0.0, "{kind:?}: {value}");
    }
    assert!(by_kind(MetricKind::ProcessCount).value.unwrap() >= 1.0);
    if let Some(value) = by_kind(MetricKind::CpuFrequency).value {
        assert!(value > 0.0 && value.is_finite());
    }
    let swap = by_kind(MetricKind::SwapUsage);
    if let Some(value) = swap.value {
        assert!((0.0..=100.0).contains(&value));
        assert!(swap.detail.is_some());
    } else {
        assert!(swap.detail.is_none());
    }
    let disk = by_kind(MetricKind::DiskUsage);
    if let Some(value) = disk.value {
        assert!((0.0..=100.0).contains(&value));
        assert!(disk.detail.is_some());
    }
    assert_eq!(by_kind(MetricKind::NetDown).unit, "MB/s");
    assert_eq!(by_kind(MetricKind::NetUp).unit, "MB/s");
    assert_eq!(by_kind(MetricKind::ProcessCount).unit, "");
    assert_eq!(by_kind(MetricKind::CpuFrequency).unit, "MHz");
    assert_eq!(by_kind(MetricKind::GpuFan).unit, "%");
    assert_eq!(by_kind(MetricKind::GpuClock).unit, "MHz");
    assert_eq!(by_kind(MetricKind::Battery).unit, "%");
    assert_eq!(by_kind(MetricKind::Uptime).unit, "");
    assert_eq!(by_kind(MetricKind::Ping).unit, "ms");
}

#[test]
fn muestra_resumen_solo_metricas_de_inicio() {
    let sensors = WindowsSensors::new().expect("sensores");
    let samples = sensors.sample_summary();
    let esperadas = [
        MetricKind::CpuUsage,
        MetricKind::GpuUsage,
        MetricKind::RamUsage,
        MetricKind::DiskUsage,
        MetricKind::DiskRead,
        MetricKind::DiskWrite,
        MetricKind::NetDown,
        MetricKind::NetUp,
    ];
    let kinds: Vec<MetricKind> = samples.iter().map(|sample| sample.kind).collect();
    assert_eq!(kinds, esperadas);
    // Segunda muestra: ejercita los deltas de disco y red sin la instantánea de procesos.
    let second = sensors.sample_summary();
    let kinds: Vec<MetricKind> = second.iter().map(|sample| sample.kind).collect();
    assert_eq!(kinds, esperadas);
    for sample in &second {
        if let Some(value) = sample.value {
            assert!(
                value.is_finite() && value >= 0.0,
                "{:?}: {value}",
                sample.kind
            );
        }
    }
    let ram = second
        .iter()
        .find(|sample| sample.kind == MetricKind::RamUsage)
        .expect("ram");
    assert!(ram.detail.is_some());
}

//! Contrato de métricas del sistema (CPU, GPU, RAM, VRAM, disco, red, procesos, FPS, temperaturas y consumo).

/// Métrica que puede muestrear un proveedor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetricKind {
    CpuUsage,
    CpuTemperature,
    CpuPower,
    CpuFrequency,
    GpuUsage,
    GpuTemperature,
    GpuPower,
    Fps,
    RamUsage,
    VramUsage,
    SwapUsage,
    DiskUsage,
    NetDown,
    NetUp,
    ProcessCount,
}

impl MetricKind {
    pub const ALL: &'static [MetricKind] = &[
        MetricKind::CpuUsage,
        MetricKind::CpuTemperature,
        MetricKind::CpuPower,
        MetricKind::CpuFrequency,
        MetricKind::GpuUsage,
        MetricKind::GpuTemperature,
        MetricKind::GpuPower,
        MetricKind::Fps,
        MetricKind::RamUsage,
        MetricKind::VramUsage,
        MetricKind::SwapUsage,
        MetricKind::DiskUsage,
        MetricKind::NetDown,
        MetricKind::NetUp,
        MetricKind::ProcessCount,
    ];
}

/// Muestra de una métrica. `value: None` significa "no disponible" (se muestra N/D), nunca un error.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricSample {
    pub kind: MetricKind,
    pub value: Option<f32>,
    /// Unidad visible: `"%"`, `"°C"`, `"W"`, `"MHz"`, `"MB/s"`, `"MB"`, `"fps"` o `""` sin unidad.
    pub unit: &'static str,
    /// Detalle opcional (por ejemplo, el sensor o la GPU concretos).
    pub detail: Option<String>,
}

impl MetricSample {
    pub fn new(kind: MetricKind, value: Option<f32>, unit: &'static str) -> Self {
        Self {
            kind,
            value,
            unit,
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// Proveedor de métricas. Debe degradar a `None` por métrica en vez de fallar.
pub trait MetricsProvider: Send + Sync {
    fn sample(&self) -> Vec<MetricSample>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muestra_ausente_y_con_detalle() {
        let ausente = MetricSample::new(MetricKind::CpuTemperature, None, "°C");
        assert_eq!(ausente.value, None);
        assert_eq!(ausente.unit, "°C");
        assert!(ausente.detail.is_none());

        let con_detalle =
            MetricSample::new(MetricKind::GpuUsage, Some(42.0), "%").with_detail("GPU 0");
        assert_eq!(con_detalle.value, Some(42.0));
        assert_eq!(con_detalle.detail.as_deref(), Some("GPU 0"));
    }

    #[test]
    fn catalogo_completo_en_orden_canonico() {
        assert_eq!(MetricKind::ALL.len(), 15);
        let mut vistos = Vec::new();
        for kind in MetricKind::ALL {
            assert!(!vistos.contains(kind), "duplicada: {kind:?}");
            vistos.push(*kind);
        }
        assert_eq!(MetricKind::ALL[3], MetricKind::CpuFrequency);
        assert_eq!(MetricKind::ALL[10], MetricKind::SwapUsage);
        assert_eq!(MetricKind::ALL[11], MetricKind::DiskUsage);
        assert_eq!(MetricKind::ALL[12], MetricKind::NetDown);
        assert_eq!(MetricKind::ALL[13], MetricKind::NetUp);
        assert_eq!(MetricKind::ALL[14], MetricKind::ProcessCount);
    }
}

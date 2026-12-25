//! Contrato de métricas del sistema (CPU, GPU, RAM, VRAM, FPS, temperaturas y consumo).

/// Métrica que puede muestrear un proveedor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetricKind {
    CpuUsage,
    CpuTemperature,
    CpuPower,
    GpuUsage,
    GpuTemperature,
    GpuPower,
    RamUsage,
    VramUsage,
    Fps,
}

impl MetricKind {
    pub const ALL: &'static [MetricKind] = &[
        MetricKind::CpuUsage,
        MetricKind::CpuTemperature,
        MetricKind::CpuPower,
        MetricKind::GpuUsage,
        MetricKind::GpuTemperature,
        MetricKind::GpuPower,
        MetricKind::RamUsage,
        MetricKind::VramUsage,
        MetricKind::Fps,
    ];
}

/// Muestra de una métrica. `value: None` significa "no disponible" (se muestra N/D), nunca un error.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricSample {
    pub kind: MetricKind,
    pub value: Option<f32>,
    /// Unidad visible: `"%"`, `"°C"`, `"W"`, `"MB"`, `"fps"`.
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
        assert_eq!(MetricKind::ALL.len(), 9);
    }
}

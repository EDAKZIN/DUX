//! Contrato de métricas del sistema (CPU, GPU, RAM, VRAM, disco, red, ping, procesos, batería y tiempo encendido).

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
    GpuFan,
    GpuClock,
    Fps,
    RamUsage,
    VramUsage,
    SwapUsage,
    DiskUsage,
    DiskRead,
    DiskWrite,
    NetDown,
    NetUp,
    Ping,
    ProcessCount,
    Battery,
    Uptime,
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
        MetricKind::GpuFan,
        MetricKind::GpuClock,
        MetricKind::Fps,
        MetricKind::RamUsage,
        MetricKind::VramUsage,
        MetricKind::SwapUsage,
        MetricKind::DiskUsage,
        MetricKind::DiskRead,
        MetricKind::DiskWrite,
        MetricKind::NetDown,
        MetricKind::NetUp,
        MetricKind::Ping,
        MetricKind::ProcessCount,
        MetricKind::Battery,
        MetricKind::Uptime,
    ];
}

/// Muestra de una métrica. `value: None` significa "no disponible" (se muestra N/D), nunca un error.
#[derive(Clone, Debug, PartialEq)]
pub struct MetricSample {
    pub kind: MetricKind,
    pub value: Option<f32>,
    /// Unidad visible: `"%"`, `"°C"`, `"W"`, `"MHz"`, `"MB/s"`, `"MB"`, `"fps"`, `"ms"` o `""` sin unidad.
    /// El tiempo encendido (`Uptime`) va en segundos con unidad `""`.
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
#[path = "../tests/unit/metrics_tests.rs"]
mod tests;

//! Paleta por métrica del panel de Rendimiento y de la superposición.

use dux_contracts::metrics::MetricKind;
use dux_ui::theme::{Rgba, Theme};

/// Colores oscuros (base) de cada métrica.
pub const CPU: Rgba = Rgba(125, 211, 252, 255);
pub const GPU: Rgba = Rgba(134, 239, 172, 255);
pub const FPS: Rgba = Rgba(253, 230, 138, 255);
pub const RAM: Rgba = Rgba(196, 181, 253, 255);
pub const VRAM: Rgba = Rgba(249, 168, 212, 255);
pub const CPU_TEMP: Rgba = Rgba(253, 186, 116, 255);
pub const GPU_TEMP: Rgba = Rgba(254, 215, 170, 255);
pub const CPU_POWER: Rgba = Rgba(252, 211, 77, 255);
pub const GPU_POWER: Rgba = Rgba(253, 224, 71, 255);

/// Variantes oscurecidas para el tema claro (mejor contraste sobre blanco).
pub const CPU_LIGHT: Rgba = Rgba(8, 145, 178, 255);
pub const GPU_LIGHT: Rgba = Rgba(101, 163, 13, 255);
pub const FPS_LIGHT: Rgba = Rgba(161, 98, 7, 255);
pub const RAM_LIGHT: Rgba = Rgba(124, 58, 237, 255);
pub const VRAM_LIGHT: Rgba = Rgba(190, 24, 93, 255);
pub const CPU_TEMP_LIGHT: Rgba = Rgba(194, 65, 12, 255);
pub const GPU_TEMP_LIGHT: Rgba = Rgba(154, 52, 18, 255);
pub const CPU_POWER_LIGHT: Rgba = Rgba(180, 83, 9, 255);
pub const GPU_POWER_LIGHT: Rgba = Rgba(146, 64, 14, 255);

/// Color de una métrica; en tema claro devuelve la variante oscurecida.
pub fn metric_color(kind: MetricKind, light: bool) -> Rgba {
    match (kind, light) {
        (MetricKind::CpuUsage, false) => CPU,
        (MetricKind::CpuUsage, true) => CPU_LIGHT,
        (MetricKind::CpuTemperature, false) => CPU_TEMP,
        (MetricKind::CpuTemperature, true) => CPU_TEMP_LIGHT,
        (MetricKind::CpuPower, false) => CPU_POWER,
        (MetricKind::CpuPower, true) => CPU_POWER_LIGHT,
        (MetricKind::GpuUsage, false) => GPU,
        (MetricKind::GpuUsage, true) => GPU_LIGHT,
        (MetricKind::GpuTemperature, false) => GPU_TEMP,
        (MetricKind::GpuTemperature, true) => GPU_TEMP_LIGHT,
        (MetricKind::GpuPower, false) => GPU_POWER,
        (MetricKind::GpuPower, true) => GPU_POWER_LIGHT,
        (MetricKind::Fps, false) => FPS,
        (MetricKind::Fps, true) => FPS_LIGHT,
        (MetricKind::RamUsage, false) => RAM,
        (MetricKind::RamUsage, true) => RAM_LIGHT,
        (MetricKind::VramUsage, false) => VRAM,
        (MetricKind::VramUsage, true) => VRAM_LIGHT,
    }
}

/// Color de una métrica según el tema activo.
pub fn metric_rgba(kind: MetricKind, theme: &Theme) -> Rgba {
    metric_color(kind, theme.is_light)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::METRIC_ORDER;

    #[test]
    fn todas_las_metricas_tienen_color_y_opaco() {
        for kind in METRIC_ORDER {
            let dark = metric_color(kind, false);
            let light = metric_color(kind, true);
            assert_eq!(dark.3, 255);
            assert_eq!(light.3, 255);
            assert_ne!(dark, light, "la variante clara debe diferir de la oscura");
        }
        assert_eq!(metric_color(MetricKind::CpuUsage, false), CPU);
        assert_eq!(metric_color(MetricKind::VramUsage, true), VRAM_LIGHT);
    }
}

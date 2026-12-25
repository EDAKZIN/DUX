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
pub const CPU_FREQUENCY: Rgba = Rgba(147, 197, 253, 255);
pub const SWAP: Rgba = Rgba(165, 180, 252, 255);
pub const DISK: Rgba = Rgba(252, 211, 77, 255);
pub const NET_DOWN: Rgba = Rgba(134, 239, 172, 255);
pub const NET_UP: Rgba = Rgba(253, 230, 138, 255);
pub const PROCESS_COUNT: Rgba = Rgba(203, 213, 225, 255);
pub const GPU_FAN: Rgba = Rgba(153, 246, 228, 255);
pub const GPU_CLOCK: Rgba = Rgba(186, 230, 253, 255);
pub const DISK_READ: Rgba = Rgba(254, 202, 202, 255);
pub const DISK_WRITE: Rgba = Rgba(233, 213, 255, 255);
pub const BATTERY: Rgba = Rgba(190, 242, 100, 255);
pub const UPTIME: Rgba = Rgba(214, 211, 209, 255);
pub const PING: Rgba = Rgba(125, 211, 252, 255);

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
pub const CPU_FREQUENCY_LIGHT: Rgba = Rgba(37, 99, 235, 255);
pub const SWAP_LIGHT: Rgba = Rgba(79, 70, 229, 255);
pub const DISK_LIGHT: Rgba = Rgba(180, 83, 9, 255);
pub const NET_DOWN_LIGHT: Rgba = Rgba(21, 128, 61, 255);
pub const NET_UP_LIGHT: Rgba = Rgba(133, 77, 14, 255);
pub const PROCESS_COUNT_LIGHT: Rgba = Rgba(71, 85, 105, 255);
pub const GPU_FAN_LIGHT: Rgba = Rgba(15, 118, 110, 255);
pub const GPU_CLOCK_LIGHT: Rgba = Rgba(3, 105, 161, 255);
pub const DISK_READ_LIGHT: Rgba = Rgba(185, 28, 28, 255);
pub const DISK_WRITE_LIGHT: Rgba = Rgba(126, 34, 206, 255);
pub const BATTERY_LIGHT: Rgba = Rgba(77, 124, 15, 255);
pub const UPTIME_LIGHT: Rgba = Rgba(87, 83, 78, 255);
pub const PING_LIGHT: Rgba = Rgba(3, 105, 161, 255);

/// Color de una métrica; en tema claro devuelve la variante oscurecida.
pub fn metric_color(kind: MetricKind, light: bool) -> Rgba {
    match (kind, light) {
        (MetricKind::CpuUsage, false) => CPU,
        (MetricKind::CpuUsage, true) => CPU_LIGHT,
        (MetricKind::CpuTemperature, false) => CPU_TEMP,
        (MetricKind::CpuTemperature, true) => CPU_TEMP_LIGHT,
        (MetricKind::CpuPower, false) => CPU_POWER,
        (MetricKind::CpuPower, true) => CPU_POWER_LIGHT,
        (MetricKind::CpuFrequency, false) => CPU_FREQUENCY,
        (MetricKind::CpuFrequency, true) => CPU_FREQUENCY_LIGHT,
        (MetricKind::GpuUsage, false) => GPU,
        (MetricKind::GpuUsage, true) => GPU_LIGHT,
        (MetricKind::GpuTemperature, false) => GPU_TEMP,
        (MetricKind::GpuTemperature, true) => GPU_TEMP_LIGHT,
        (MetricKind::GpuPower, false) => GPU_POWER,
        (MetricKind::GpuPower, true) => GPU_POWER_LIGHT,
        (MetricKind::GpuFan, false) => GPU_FAN,
        (MetricKind::GpuFan, true) => GPU_FAN_LIGHT,
        (MetricKind::GpuClock, false) => GPU_CLOCK,
        (MetricKind::GpuClock, true) => GPU_CLOCK_LIGHT,
        (MetricKind::Fps, false) => FPS,
        (MetricKind::Fps, true) => FPS_LIGHT,
        (MetricKind::RamUsage, false) => RAM,
        (MetricKind::RamUsage, true) => RAM_LIGHT,
        (MetricKind::VramUsage, false) => VRAM,
        (MetricKind::VramUsage, true) => VRAM_LIGHT,
        (MetricKind::SwapUsage, false) => SWAP,
        (MetricKind::SwapUsage, true) => SWAP_LIGHT,
        (MetricKind::DiskUsage, false) => DISK,
        (MetricKind::DiskUsage, true) => DISK_LIGHT,
        (MetricKind::DiskRead, false) => DISK_READ,
        (MetricKind::DiskRead, true) => DISK_READ_LIGHT,
        (MetricKind::DiskWrite, false) => DISK_WRITE,
        (MetricKind::DiskWrite, true) => DISK_WRITE_LIGHT,
        (MetricKind::NetDown, false) => NET_DOWN,
        (MetricKind::NetDown, true) => NET_DOWN_LIGHT,
        (MetricKind::NetUp, false) => NET_UP,
        (MetricKind::NetUp, true) => NET_UP_LIGHT,
        (MetricKind::ProcessCount, false) => PROCESS_COUNT,
        (MetricKind::ProcessCount, true) => PROCESS_COUNT_LIGHT,
        (MetricKind::Battery, false) => BATTERY,
        (MetricKind::Battery, true) => BATTERY_LIGHT,
        (MetricKind::Uptime, false) => UPTIME,
        (MetricKind::Uptime, true) => UPTIME_LIGHT,
        (MetricKind::Ping, false) => PING,
        (MetricKind::Ping, true) => PING_LIGHT,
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

    fn luminance(color: Rgba) -> f32 {
        fn channel(value: u8) -> f32 {
            let c = f32::from(value) / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(color.0) + 0.7152 * channel(color.1) + 0.0722 * channel(color.2)
    }

    fn contrast_on_white(color: Rgba) -> f32 {
        1.05 / (luminance(color) + 0.05)
    }

    #[test]
    fn todas_las_metricas_tienen_color_y_opaco() {
        for kind in METRIC_ORDER {
            let dark = metric_color(kind, false);
            let light = metric_color(kind, true);
            assert_eq!(dark.3, 255);
            assert_eq!(light.3, 255);
            assert_ne!(dark, light, "la variante clara debe diferir de la oscura");
            // La variante clara es más oscura que la base y mantiene contraste sobre blanco.
            assert!(
                luminance(light) < luminance(dark),
                "{kind:?}: la clara debe oscurecerse"
            );
            let contrast = contrast_on_white(light);
            assert!(
                contrast >= 3.0,
                "{kind:?}: contraste {contrast:.2} insuficiente sobre blanco"
            );
        }
        assert_eq!(metric_color(MetricKind::CpuUsage, false), CPU);
        assert_eq!(metric_color(MetricKind::VramUsage, true), VRAM_LIGHT);
    }

    #[test]
    fn metricas_nuevas_con_colores_apagados_y_variantes_claras() {
        for (kind, dark, light) in [
            (
                MetricKind::CpuFrequency,
                Rgba(147, 197, 253, 255),
                CPU_FREQUENCY_LIGHT,
            ),
            (MetricKind::SwapUsage, Rgba(165, 180, 252, 255), SWAP_LIGHT),
            (MetricKind::DiskUsage, Rgba(252, 211, 77, 255), DISK_LIGHT),
            (
                MetricKind::NetDown,
                Rgba(134, 239, 172, 255),
                NET_DOWN_LIGHT,
            ),
            (MetricKind::NetUp, Rgba(253, 230, 138, 255), NET_UP_LIGHT),
            (
                MetricKind::ProcessCount,
                Rgba(203, 213, 225, 255),
                PROCESS_COUNT_LIGHT,
            ),
            (MetricKind::GpuFan, GPU_FAN, GPU_FAN_LIGHT),
            (MetricKind::GpuClock, GPU_CLOCK, GPU_CLOCK_LIGHT),
            (MetricKind::DiskRead, DISK_READ, DISK_READ_LIGHT),
            (MetricKind::DiskWrite, DISK_WRITE, DISK_WRITE_LIGHT),
            (MetricKind::Battery, BATTERY, BATTERY_LIGHT),
            (MetricKind::Uptime, UPTIME, UPTIME_LIGHT),
            (MetricKind::Ping, Rgba(125, 211, 252, 255), PING_LIGHT),
        ] {
            assert_eq!(metric_color(kind, false), dark, "{kind:?} oscuro");
            assert_eq!(metric_color(kind, true), light, "{kind:?} claro");
            let contrast = contrast_on_white(light);
            assert!(contrast >= 4.5, "{kind:?}: contraste {contrast:.2}");
        }
    }
}

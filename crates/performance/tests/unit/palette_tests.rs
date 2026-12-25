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

//! Formato legible de tamaños, duraciones y velocidades. Usa punto decimal y base 1024.

const BYTE_UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];

/// Tamaño legible en base 1024 con un decimal redondeado y sin `.0` innecesario: `"1.5 MB"`.
pub fn human_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let mut rounded = (value * 10.0).round() / 10.0;
    if rounded >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        rounded = (rounded / 1024.0 * 10.0).round() / 10.0;
        unit += 1;
    }
    if (rounded.fract()).abs() < f64::EPSILON {
        format!("{rounded:.0} {}", BYTE_UNITS[unit])
    } else {
        format!("{rounded:.1} {}", BYTE_UNITS[unit])
    }
}

/// Duración legible redondeada al segundo: `"1 h 02 min"`, `"3 min 05 s"`, `"12 s"`.
/// Con horas se omiten los segundos; los valores negativos o no finitos se muestran como `"0 s"`.
pub fn human_duration(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours} h {minutes:02} min")
    } else if minutes > 0 {
        format!("{minutes} min {secs:02} s")
    } else {
        format!("{secs} s")
    }
}

/// Velocidad legible en bytes por segundo: `"2.4 MB/s"`. Los valores negativos o no finitos dan `"0 B/s"`.
pub fn human_speed(bytes_per_sec: f64) -> String {
    let value = if bytes_per_sec.is_finite() && bytes_per_sec > 0.0 {
        bytes_per_sec.round() as u64
    } else {
        0
    };
    format!("{}/s", human_bytes(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_legibles() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1023), "1023 B");
        assert_eq!(human_bytes(1024), "1 KB");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(1_572_864), "1.5 MB");
        assert_eq!(human_bytes(1_500_000), "1.4 MB");
        assert_eq!(human_bytes(10 * 1024 * 1024), "10 MB");
        assert_eq!(human_bytes(1024 * 1024 - 1), "1 MB");
        assert_eq!(human_bytes(1024 * 1024 * 1024), "1 GB");
        assert_eq!(human_bytes(1024 * 1024 * 1024 * 1024), "1 TB");
        assert_eq!(human_bytes(1024 * 1024 * 1024 * 1024 * 1024), "1 PB");
        assert_eq!(human_bytes(u64::MAX), "16 EB");
    }

    #[test]
    fn duraciones_legibles() {
        assert_eq!(human_duration(0.0), "0 s");
        assert_eq!(human_duration(-5.0), "0 s");
        assert_eq!(human_duration(f64::NAN), "0 s");
        assert_eq!(human_duration(12.0), "12 s");
        assert_eq!(human_duration(59.4), "59 s");
        assert_eq!(human_duration(59.6), "1 min 00 s");
        assert_eq!(human_duration(60.0), "1 min 00 s");
        assert_eq!(human_duration(65.0), "1 min 05 s");
        assert_eq!(human_duration(185.0), "3 min 05 s");
        assert_eq!(human_duration(3600.0), "1 h 00 min");
        assert_eq!(human_duration(3725.0), "1 h 02 min");
        assert_eq!(human_duration(90061.0), "25 h 01 min");
    }

    #[test]
    fn velocidades_legibles() {
        assert_eq!(human_speed(0.0), "0 B/s");
        assert_eq!(human_speed(-1.0), "0 B/s");
        assert_eq!(human_speed(f64::INFINITY), "0 B/s");
        assert_eq!(human_speed(512.0), "512 B/s");
        assert_eq!(human_speed(1536.0), "1.5 KB/s");
        assert_eq!(human_speed(2_500_000.0), "2.4 MB/s");
    }
}

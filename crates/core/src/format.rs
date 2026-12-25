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
#[path = "../tests/unit/format_tests.rs"]
mod tests;

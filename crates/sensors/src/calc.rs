//! Cálculos puros de métricas, separados de las llamadas Win32 para poder probarlos.

use std::collections::HashMap;

/// Tiempos acumulados de CPU devueltos por `GetSystemTimes` (unidades de 100 ns).
/// En Windows el tiempo de kernel incluye el tiempo inactivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

/// Porcentaje de uso de CPU entre dos lecturas.
/// Devuelve `None` si no hubo tiempo transcurrido o si los contadores retroceden.
pub fn cpu_percent(prev: CpuTimes, curr: CpuTimes) -> Option<f32> {
    let idle = curr.idle.checked_sub(prev.idle)?;
    let kernel = curr.kernel.checked_sub(prev.kernel)?;
    let user = curr.user.checked_sub(prev.user)?;
    let total = kernel.checked_add(user)?;
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle);
    Some((busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0) as f32)
}

/// Porcentaje `used / total` acotado a 0..100. `None` si el total es cero.
pub fn ratio_percent(used: u64, total: u64) -> Option<f32> {
    if total == 0 {
        return None;
    }
    Some((used as f64 / total as f64 * 100.0).clamp(0.0, 100.0) as f32)
}

/// Convierte milivatios (NVML `nvmlDeviceGetPowerUsage`) a vatios.
pub fn milliwatts_to_watts(milliwatts: u32) -> f32 {
    milliwatts as f32 / 1000.0
}

/// Porcentaje de memoria física en uso a partir del total y el disponible.
pub fn memory_percent(total: u64, available: u64) -> Option<f32> {
    ratio_percent(total.saturating_sub(available), total)
}

/// Porcentaje usado de un disco a partir del espacio total y el disponible.
pub fn disk_usage_percent(total: u64, available: u64) -> Option<f32> {
    memory_percent(total, available)
}

/// Media en MHz de las frecuencias de núcleo no nulas; `None` si todas son cero.
pub fn average_frequency_mhz<I: IntoIterator<Item = u64>>(frequencies: I) -> Option<f32> {
    let mut sum = 0u64;
    let mut count = 0u32;
    for frequency in frequencies {
        if frequency > 0 {
            sum = sum.saturating_add(frequency);
            count += 1;
        }
    }
    (count > 0).then(|| sum as f32 / count as f32)
}

/// Tasa en MB/s decimales (1 MB = 1_000_000 bytes) a partir de un delta de bytes y su intervalo.
/// `None` si el intervalo no es positivo o no es finito.
pub fn bytes_delta_to_mb_s(delta_bytes: u64, dt_secs: f64) -> Option<f32> {
    if !dt_secs.is_finite() || dt_secs <= 0.0 {
        return None;
    }
    Some((delta_bytes as f64 / 1_000_000.0 / dt_secs) as f32)
}

/// Suma los deltas de bytes recibidos y transmitidos de las interfaces presentes en ambas
/// lecturas. Ignora contadores que retroceden y satura la suma total.
pub fn network_delta_bytes<'a, I>(previous: &HashMap<String, (u64, u64)>, current: I) -> (u64, u64)
where
    I: IntoIterator<Item = (&'a str, (u64, u64))>,
{
    let mut down = 0u64;
    let mut up = 0u64;
    for (name, (received, transmitted)) in current {
        let Some((prev_received, prev_transmitted)) = previous.get(name) else {
            continue;
        };
        if let Some(delta) = received.checked_sub(*prev_received) {
            down = down.saturating_add(delta);
        }
        if let Some(delta) = transmitted.checked_sub(*prev_transmitted) {
            up = up.saturating_add(delta);
        }
    }
    (down, up)
}

/// Rango plausible de una temperatura de CPU en °C (descarta lecturas rotas como 0 K).
pub const CPU_TEMP_MIN_C: f32 = -40.0;
pub const CPU_TEMP_MAX_C: f32 = 150.0;

fn plausible_celsius(celsius: f32) -> Option<f32> {
    (celsius.is_finite() && (CPU_TEMP_MIN_C..=CPU_TEMP_MAX_C).contains(&celsius)).then_some(celsius)
}

/// Convierte Kelvin a °C (PDH `\Thermal Zone Information(*)\Temperature`); `None` si no es
/// finito o queda fuera del rango plausible.
pub fn kelvin_to_celsius(kelvin: f32) -> Option<f32> {
    plausible_celsius(kelvin - 273.15)
}

/// Convierte décimas de Kelvin a °C (WMI `MSAcpi_ThermalZoneTemperature.CurrentTemperature`);
/// `None` si queda fuera del rango plausible.
pub fn tenths_kelvin_to_celsius(tenths: u32) -> Option<f32> {
    plausible_celsius(tenths as f32 / 10.0 - 273.15)
}

/// Temperatura más alta de una lista de zonas ya en °C; `None` si no hay valores plausibles.
pub fn hottest_celsius<I: IntoIterator<Item = f32>>(temps: I) -> Option<f32> {
    temps
        .into_iter()
        .filter_map(plausible_celsius)
        .reduce(f32::max)
}

/// Porcentaje de batería a partir de `GetSystemPowerStatus` (`BatteryFlag`, `BatteryLifePercent`).
/// `None` si no hay batería, si el estado es desconocido o si el porcentaje no es válido.
pub fn battery_percent_from_status(flag: u8, percent: u8) -> Option<f32> {
    // 255 = desconocido; bit 128 = sin batería de sistema (sobremesa).
    if flag == 255 || flag & 128 != 0 || percent > 100 {
        return None;
    }
    Some(percent as f32)
}

/// Milisegundos de `GetTickCount64` (tiempo encendido) a segundos.
pub fn millis_to_seconds(millis: u64) -> f32 {
    (millis as f64 / 1000.0) as f32
}

/// Tasa de lectura y escritura de disco en MB/s a partir de contadores acumulados de bytes.
/// Un contador que retrocede o un intervalo no válido dan 0.0 en esa dirección.
pub fn disk_delta_to_mb_s(previous: (u64, u64), current: (u64, u64), dt_secs: f64) -> (f32, f32) {
    let rate = |now: u64, before: u64| {
        now.checked_sub(before)
            .and_then(|delta| bytes_delta_to_mb_s(delta, dt_secs))
            .unwrap_or(0.0)
    };
    (rate(current.0, previous.0), rate(current.1, previous.1))
}

/// Tipo de motor a partir del nombre de instancia de PDH:
/// `pid_123_luid_0x0_0x0_phys_0_eng_0_engtype_3D` -> `Some("3D")`.
pub fn parse_engine_type(instance: &str) -> Option<&str> {
    instance
        .rsplit_once("_engtype_")
        .map(|(_, engine)| engine)
        .filter(|engine| !engine.is_empty())
}

/// Agrega las instancias de `\GPU Engine(*)\Utilization Percentage`.
/// Si hay motores `3D` se suman solo esas instancias (una por proceso y motor 3D),
/// evitando contar copia, vídeo o cómputo por duplicado; si no hay, se suma todo.
/// El resultado se acota a 0..100. Ignora valores no finitos y devuelve `None` si no hay lecturas.
pub fn aggregate_gpu_usage<I, S>(instances: I) -> Option<f32>
where
    I: IntoIterator<Item = (S, f64)>,
    S: AsRef<str>,
{
    let mut total_3d = 0.0_f64;
    let mut total_all = 0.0_f64;
    let mut has_3d = false;
    let mut readings = 0usize;

    for (name, value) in instances {
        if !value.is_finite() {
            continue;
        }
        let value = value.max(0.0);
        readings += 1;
        total_all += value;
        let is_3d = parse_engine_type(name.as_ref())
            .is_some_and(|engine| engine.eq_ignore_ascii_case("3D"));
        if is_3d {
            has_3d = true;
            total_3d += value;
        }
    }

    if readings == 0 {
        return None;
    }
    let sum = if has_3d { total_3d } else { total_all };
    Some(sum.clamp(0.0, 100.0) as f32)
}

#[cfg(test)]
#[path = "../tests/unit/calc_tests.rs"]
mod tests;


//! Cálculos puros de métricas, separados de las llamadas Win32 para poder probarlos.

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
mod tests {
    use super::*;

    fn times(idle: u64, kernel: u64, user: u64) -> CpuTimes {
        CpuTimes { idle, kernel, user }
    }

    #[test]
    fn cpu_uso_entre_dos_lecturas() {
        // kernel incluye idle: total = 100 + 100 = 200, ocupado = 200 - 75 = 125.
        let value = cpu_percent(times(0, 0, 0), times(75, 100, 100)).unwrap();
        assert!((value - 62.5).abs() < 0.001);
    }

    #[test]
    fn cpu_limites_y_casos_invalidos() {
        assert_eq!(cpu_percent(times(10, 20, 30), times(10, 20, 30)), None);
        assert_eq!(cpu_percent(times(100, 100, 100), times(0, 100, 100)), None);
        // Todo inactivo.
        assert_eq!(cpu_percent(times(0, 0, 0), times(50, 50, 0)), Some(0.0));
        // Todo ocupado.
        assert_eq!(cpu_percent(times(0, 0, 0), times(0, 100, 100)), Some(100.0));
        // Idle mayor que el total por una lectura inconsistente: se acota a 0.
        assert_eq!(cpu_percent(times(0, 0, 0), times(500, 100, 100)), Some(0.0));
    }

    #[test]
    fn porcentajes_de_ratio_y_memoria() {
        assert_eq!(ratio_percent(50, 100), Some(50.0));
        assert_eq!(ratio_percent(0, 100), Some(0.0));
        assert_eq!(ratio_percent(150, 100), Some(100.0));
        assert_eq!(ratio_percent(1, 0), None);

        assert_eq!(memory_percent(16 * 1024, 4 * 1024), Some(75.0));
        assert_eq!(memory_percent(0, 0), None);
        // VRAM: uso / presupuesto.
        assert_eq!(ratio_percent(3 * 1024, 12 * 1024), Some(25.0));
    }

    #[test]
    fn potencia_de_miliwatios_a_vatios() {
        assert_eq!(milliwatts_to_watts(0), 0.0);
        assert!((milliwatts_to_watts(41_000) - 41.0).abs() < 0.001);
        assert!((milliwatts_to_watts(117_500) - 117.5).abs() < 0.001);
        assert!((milliwatts_to_watts(12_345) - 12.345).abs() < 0.001);
    }

    #[test]
    fn vram_de_nvml_porcentaje_y_limites() {
        let total = 12 * 1024 * 1024 * 1024u64;
        let used = 3 * 1024 * 1024 * 1024u64;
        assert_eq!(ratio_percent(used, total), Some(25.0));
        assert_eq!(ratio_percent(0, total), Some(0.0));
        // Un uso inconsistente mayor que el total se acota a 100.
        assert_eq!(ratio_percent(total + 1, total), Some(100.0));
        assert_eq!(ratio_percent(1, 0), None);
    }

    #[test]
    fn tipo_de_motor_desde_la_instancia() {
        let instance = "pid_7348_luid_0x00000000_0x0000F0E1_phys_0_eng_0_engtype_3D";
        assert_eq!(parse_engine_type(instance), Some("3D"));
        assert_eq!(
            parse_engine_type("pid_1_luid_0x0_0x0_phys_0_eng_1_engtype_Copy"),
            Some("Copy")
        );
        assert_eq!(parse_engine_type("pid_1_sin_tipo"), None);
        assert_eq!(parse_engine_type("pid_1_engtype_"), None);
    }

    #[test]
    fn gpu_suma_solo_motores_3d_si_existen() {
        let instances = [
            ("pid_1_luid_0x0_0x0_phys_0_eng_0_engtype_3D", 30.0),
            ("pid_2_luid_0x0_0x0_phys_0_eng_0_engtype_3D", 25.5),
            ("pid_3_luid_0x0_0x0_phys_0_eng_1_engtype_Copy", 60.0),
            ("pid_4_luid_0x0_0x0_phys_0_eng_2_engtype_VideoDecode", 40.0),
        ];
        let value = aggregate_gpu_usage(instances).unwrap();
        assert!((value - 55.5).abs() < 0.001);
    }

    #[test]
    fn gpu_acota_a_cien_y_usa_la_suma_si_no_hay_3d() {
        let instances = [
            ("pid_1_luid_0x0_0x0_phys_0_eng_0_engtype_3D", 80.0),
            ("pid_2_luid_0x0_0x0_phys_0_eng_1_engtype_3D", 70.0),
        ];
        assert_eq!(aggregate_gpu_usage(instances), Some(100.0));

        let sin_3d = [
            ("pid_1_luid_0x0_0x0_phys_0_eng_0_engtype_Copy", 45.0),
            ("pid_2_luid_0x0_0x0_phys_0_eng_0_engtype_Compute", 20.0),
        ];
        assert_eq!(aggregate_gpu_usage(sin_3d), Some(65.0));

        let exceso = [
            ("pid_1_luid_0x0_0x0_phys_0_eng_0_engtype_Copy", 90.0),
            ("pid_2_luid_0x0_0x0_phys_0_eng_0_engtype_Compute", 90.0),
        ];
        assert_eq!(aggregate_gpu_usage(exceso), Some(100.0));
    }

    #[test]
    fn gpu_sin_lecturas_o_con_valores_invalidos() {
        let vacio: [(&str, f64); 0] = [];
        assert_eq!(aggregate_gpu_usage(vacio), None);

        let invalidos = [
            ("pid_1_engtype_3D", f64::NAN),
            ("pid_2_engtype_Copy", f64::INFINITY),
        ];
        assert_eq!(aggregate_gpu_usage(invalidos), None);

        let ceros = [("pid_1_engtype_3D", 0.0)];
        assert_eq!(aggregate_gpu_usage(ceros), Some(0.0));

        // Un 3D a cero y un Copy alto: manda el 3D porque existe.
        let mezcla = [("pid_1_engtype_3D", 0.0), ("pid_2_engtype_Copy", 80.0)];
        assert_eq!(aggregate_gpu_usage(mezcla), Some(0.0));
    }
}

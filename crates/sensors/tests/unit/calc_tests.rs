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
fn swap_y_disco_porcentaje_desde_total_y_disponible() {
    assert_eq!(disk_usage_percent(1000, 250), Some(75.0));
    assert_eq!(disk_usage_percent(1000, 0), Some(100.0));
    assert_eq!(disk_usage_percent(1000, 1000), Some(0.0));
    // Available inconsistente mayor que el total: se acota a 0.
    assert_eq!(disk_usage_percent(1000, 2000), Some(0.0));
    assert_eq!(disk_usage_percent(0, 0), None);
    assert_eq!(ratio_percent(0, 0), None);
}

#[test]
fn frecuencia_media_ignora_ceros_y_vacios() {
    assert_eq!(
        average_frequency_mhz([3600, 3400, 3600]),
        Some(10600.0 / 3.0)
    );
    assert_eq!(average_frequency_mhz([0, 0]), None);
    assert_eq!(average_frequency_mhz([0, 2800]), Some(2800.0));
    let vacio: [u64; 0] = [];
    assert_eq!(average_frequency_mhz(vacio), None);
}

#[test]
fn tasa_de_red_desde_delta_y_tiempo() {
    assert_eq!(bytes_delta_to_mb_s(1_000_000, 1.0), Some(1.0));
    let value = bytes_delta_to_mb_s(500_000, 0.5).unwrap();
    assert!((value - 1.0).abs() < 0.001);
    assert_eq!(bytes_delta_to_mb_s(0, 1.0), Some(0.0));
    assert_eq!(bytes_delta_to_mb_s(1000, 0.0), None);
    assert_eq!(bytes_delta_to_mb_s(1000, -1.0), None);
    assert_eq!(bytes_delta_to_mb_s(1000, f64::NAN), None);
    assert_eq!(bytes_delta_to_mb_s(1000, f64::INFINITY), None);
}

#[test]
fn red_suma_deltas_por_interfaz_e_ignora_nuevas_o_retrocesos() {
    let mut previous = HashMap::new();
    previous.insert("Ethernet".to_string(), (1_000_000u64, 2_000_000u64));
    previous.insert("Wi-Fi".to_string(), (500_000u64, 100_000u64));
    let current = [
        ("Ethernet", (1_500_000u64, 2_250_000u64)),
        ("Wi-Fi", (500_000u64, 50_000u64)),
        ("Nueva", (9_999_999u64, 9_999_999u64)),
    ];
    let (down, up) = network_delta_bytes(&previous, current);
    // Ethernet: +500_000 / +250_000; Wi-Fi: 0 / retroceso ignorado; Nueva: sin previa.
    assert_eq!(down, 500_000);
    assert_eq!(up, 250_000);
    let rate = bytes_delta_to_mb_s(down, 0.25).unwrap();
    assert!((rate - 2.0).abs() < 0.001);

    let vacio: [(&str, (u64, u64)); 0] = [];
    assert_eq!(network_delta_bytes(&previous, vacio), (0, 0));
}

#[test]
fn temperatura_de_kelvin_a_celsius_y_plausibilidad() {
    assert_eq!(kelvin_to_celsius(333.15), Some(60.0));
    let value = kelvin_to_celsius(300.0).unwrap();
    assert!((value - 26.85).abs() < 0.001);
    // Valores rotos o fuera de rango se descartan.
    assert_eq!(kelvin_to_celsius(0.0), None);
    assert_eq!(kelvin_to_celsius(f32::NAN), None);
    assert_eq!(kelvin_to_celsius(f32::INFINITY), None);
    assert_eq!(kelvin_to_celsius(500.0), None);

    // WMI: décimas de Kelvin (75 °C = 348.15 K -> 3481.5, se redondea a 3482).
    let value = tenths_kelvin_to_celsius(3482).unwrap();
    assert!((value - 75.05).abs() < 0.001);
    assert_eq!(tenths_kelvin_to_celsius(0), None);
    assert_eq!(tenths_kelvin_to_celsius(u32::MAX), None);

    // Varias zonas: manda la más caliente y se ignoran las no plausibles.
    assert_eq!(hottest_celsius([45.0, 72.5, 60.0]), Some(72.5));
    assert_eq!(hottest_celsius([45.0, f32::NAN, 300.0]), Some(45.0));
    let vacio: [f32; 0] = [];
    assert_eq!(hottest_celsius(vacio), None);
}

#[test]
fn bateria_desde_el_estado_de_energia() {
    assert_eq!(battery_percent_from_status(1, 80), Some(80.0));
    assert_eq!(battery_percent_from_status(8, 100), Some(100.0));
    assert_eq!(battery_percent_from_status(0, 0), Some(0.0));
    // Sobremesa sin batería, estado desconocido o porcentaje inválido.
    assert_eq!(battery_percent_from_status(128, 100), None);
    assert_eq!(battery_percent_from_status(255, 50), None);
    assert_eq!(battery_percent_from_status(1, 255), None);
    assert_eq!(battery_percent_from_status(1, 101), None);
}

#[test]
fn uptime_de_milisegundos_a_segundos() {
    assert_eq!(millis_to_seconds(0), 0.0);
    assert_eq!(millis_to_seconds(3_600_000), 3600.0);
    assert_eq!(millis_to_seconds(1234), 1.234);
}

#[test]
fn disco_delta_a_mb_s() {
    let (read, write) = disk_delta_to_mb_s((1_000_000, 5_000_000), (3_000_000, 6_000_000), 0.5);
    assert!((read - 4.0).abs() < 0.001);
    assert!((write - 2.0).abs() < 0.001);
    // Contador que retrocede o intervalo nulo: cero en lugar de negativo.
    assert_eq!(disk_delta_to_mb_s((10, 10), (5, 10), 1.0), (0.0, 0.0));
    assert_eq!(
        disk_delta_to_mb_s((0, 0), (1_000_000, 1_000_000), 0.0),
        (0.0, 0.0)
    );
    assert_eq!(disk_delta_to_mb_s((7, 7), (7, 7), 1.0), (0.0, 0.0));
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

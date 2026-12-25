use super::*;

fn fake(pid: u32, name: &str, memory_bytes: u64, cpu_percent: f32) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: 0,
        name: name.to_string(),
        memory_bytes,
        cpu_percent,
        disk_bytes_per_sec: 0,
    }
}

#[test]
fn calcula_tasa_de_disco_con_delta_tiempo_y_saturacion() {
    // 1 MB de E/S en 1 s = 1 MB/s exacto en bytes.
    assert_eq!(disk_rate(1_000, 1_048_576 + 1_000, 1.0), 1_048_576);
    // El tiempo real medido se respeta: 1000 B en 0.5 s = 2000 B/s.
    assert_eq!(disk_rate(0, 1_000, 0.5), 2_000);
    // Sin avance, contador que retrocede o tiempo no positivo: 0.
    assert_eq!(disk_rate(500, 500, 1.0), 0);
    assert_eq!(disk_rate(500, 100, 1.0), 0);
    assert_eq!(disk_rate(0, 1_000, 0.0), 0);
    assert_eq!(disk_rate(0, 1_000, -1.0), 0);
    assert_eq!(disk_rate(0, 1_000, f64::NAN), 0);
    assert_eq!(disk_rate(0, 1_000, f64::INFINITY), 0);
    // Delta enorme en un intervalo muy corto se satura en u64::MAX.
    assert_eq!(disk_rate(0, u64::MAX, 1e-9), u64::MAX);
    assert_eq!(disk_rate(0, u64::MAX, 1e-300), u64::MAX);
}

#[test]
fn calcula_porcentaje_de_cpu_con_valores_conocidos() {
    // 1 s de CPU en 1 s con 4 procesadores = 25 %.
    assert_eq!(cpu_percent(0, 10_000_000, 1.0, 4), 25.0);
    // 0.2 s de CPU en 0.5 s con 2 procesadores = 20 %.
    assert!((cpu_percent(1_000_000, 3_000_000, 0.5, 2) - 20.0).abs() < 1e-3);
    // Sin incremento, tiempo cero, reloj invertido o cero procesadores: 0 %.
    assert_eq!(cpu_percent(100, 100, 1.0, 4), 0.0);
    assert_eq!(cpu_percent(0, 10_000_000, 0.0, 4), 0.0);
    assert_eq!(cpu_percent(0, 10_000_000, -1.0, 4), 0.0);
    assert_eq!(cpu_percent(0, 10_000_000, 1.0, 0), 0.0);
    assert_eq!(cpu_percent(500, 100, 1.0, 4), 0.0);
    assert_eq!(cpu_percent(0, 10_000_000, f64::NAN, 4), 0.0);
    // Se limita al 100 %.
    assert_eq!(cpu_percent(0, 40_000_000, 0.5, 2), 100.0);
}

#[test]
fn combina_partes_de_filetime() {
    assert_eq!(combine_ticks(0, 1), 1u64 << 32);
    assert_eq!(combine_ticks(5, 0), 5);
    assert_eq!(combine_ticks(0xFFFF_FFFF, 0xFFFF_FFFF), u64::MAX);
}

#[test]
fn ordena_por_cpu_memoria_y_nombre() {
    let mut list = vec![
        fake(10, "alfa.exe", 300, 5.0),
        fake(20, "beta.exe", 100, 50.0),
        fake(30, "gamma.exe", 500, 5.0),
        fake(40, "delta.exe", 900, 0.0),
    ];
    sort_processes(&mut list, ProcessSort::Cpu);
    let pids: Vec<u32> = list.iter().map(|p| p.pid).collect();
    assert_eq!(pids, vec![20, 30, 10, 40]);

    let mut by_memory = list.clone();
    sort_processes(&mut by_memory, ProcessSort::Memory);
    let pids: Vec<u32> = by_memory.iter().map(|p| p.pid).collect();
    assert_eq!(pids, vec![40, 30, 10, 20]);

    let mut by_name = list.clone();
    sort_processes(&mut by_name, ProcessSort::Name);
    let names: Vec<&str> = by_name.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["alfa.exe", "beta.exe", "delta.exe", "gamma.exe"]
    );
}

#[test]
fn la_muestra_real_incluye_el_proceso_actual() {
    let mut sampler = ProcessSampler::new();
    assert!(sampler.cpu_count() >= 1);
    let first = sampler.sample();
    assert!(!first.is_empty(), "deberia enumerar procesos");
    let me = std::process::id();
    let current = first
        .iter()
        .find(|process| process.pid == me)
        .expect("el proceso actual debe estar en la muestra");
    assert!(!current.name.is_empty());
    assert!(!current.name.contains('\\'));
    assert!(current.memory_bytes > 0);
    assert_eq!(current.cpu_percent, 0.0, "la primera muestra no tiene CPU");
    assert!(
        first.iter().all(|process| process.disk_bytes_per_sec == 0),
        "la primera muestra no tiene tasa de disco"
    );
    // Orden natural: CPU descendente.
    assert!(
        first
            .windows(2)
            .all(|pair| pair[0].cpu_percent >= pair[1].cpu_percent)
    );
    // La segunda muestra ya calcula CPU dentro de rango.
    let second = sampler.sample();
    let current = second
        .iter()
        .find(|process| process.pid == me)
        .expect("el proceso actual sigue en la muestra");
    assert!((0.0..=100.0).contains(&current.cpu_percent));
    assert!(
        second
            .iter()
            .all(|p| (0.0..=100.0).contains(&p.cpu_percent))
    );
    // La ruta del propio ejecutable se puede consultar.
    let path = process_image_path(me).expect("ruta del proceso actual");
    assert!(path.to_lowercase().ends_with(".exe"));
}

#[test]
fn mide_la_tasa_de_disco_del_proceso_actual() {
    let mut sampler = ProcessSampler::new();
    let first = sampler.sample();
    assert!(!first.is_empty());
    // Escritura real para que el contador de E/S del proceso avance entre muestras.
    let path = std::env::temp_dir().join(format!("dux-disk-rate-{}.bin", std::process::id()));
    let block = vec![0x5Au8; 256 * 1024];
    std::fs::write(&path, &block).expect("escritura temporal");
    let _ = std::fs::remove_file(&path);
    let second = sampler.sample();
    let me = std::process::id();
    let current = second
        .iter()
        .find(|process| process.pid == me)
        .expect("el proceso actual sigue en la muestra");
    assert!(
        current.disk_bytes_per_sec > 0,
        "el proceso que escribio debe mostrar E/S de disco"
    );
    // Los mapas de muestras conservan solo PIDs de la ultima pasada.
    assert!(sampler.io.len() <= second.len());
    assert!(sampler.previous.len() <= second.len());
}

#[test]
fn no_permite_terminar_procesos_protegidos_ni_el_propio() {
    let sampler = ProcessSampler::new();
    let own = std::process::id();
    for pid in [0, 4, own] {
        let error = sampler.terminate(pid).expect_err("debe rechazar el PID");
        assert!(error.contains("PID"), "mensaje claro: {error}");
    }
}

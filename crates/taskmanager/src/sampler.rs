//! Muestreo de procesos de Windows (Toolhelp + psapi) y terminación de procesos.

use std::collections::HashMap;
use std::mem::size_of;
use std::time::Instant;

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};

/// Datos de un proceso en una muestra.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    /// Nombre del ejecutable tal como lo da Toolhelp (por ejemplo `"explorer.exe"`).
    pub name: String,
    /// Memoria de trabajo (working set) en bytes; 0 si no se pudo consultar.
    pub memory_bytes: u64,
    /// Porcentaje de CPU desde la muestra anterior (0.0 en la primera muestra).
    pub cpu_percent: f32,
}

/// Criterio de ordenación para la lista de procesos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessSort {
    Cpu,
    Memory,
    Name,
}

/// Ordena la lista in situ. Empates: CPU desempata por memoria y nombre; memoria por CPU.
pub fn sort_processes(processes: &mut [ProcessInfo], sort: ProcessSort) {
    processes.sort_by(|a, b| match sort {
        ProcessSort::Cpu => b
            .cpu_percent
            .total_cmp(&a.cpu_percent)
            .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.pid.cmp(&b.pid)),
        ProcessSort::Memory => b
            .memory_bytes
            .cmp(&a.memory_bytes)
            .then_with(|| b.cpu_percent.total_cmp(&a.cpu_percent))
            .then_with(|| a.pid.cmp(&b.pid)),
        ProcessSort::Name => a
            .name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.pid.cmp(&b.pid)),
    });
}

/// Combina la parte baja y alta de un `FILETIME` en un contador de ticks de 100 ns.
pub fn combine_ticks(low: u32, high: u32) -> u64 {
    ((high as u64) << 32) | low as u64
}

/// Porcentaje de CPU de un proceso a partir de ticks de 100 ns (kernel + usuario) y del
/// tiempo transcurrido entre muestras. `cpu_count` es el número de procesadores lógicos.
/// El resultado se limita a `[0, 100]`.
pub fn cpu_percent(prev_ticks: u64, curr_ticks: u64, elapsed_secs: f64, cpu_count: u32) -> f32 {
    if cpu_count == 0 || !elapsed_secs.is_finite() || elapsed_secs <= 0.0 {
        return 0.0;
    }
    let delta_ticks = curr_ticks.saturating_sub(prev_ticks) as f64;
    let delta_secs = delta_ticks * 1e-7;
    let percent = delta_secs / (elapsed_secs * cpu_count as f64) * 100.0;
    percent.clamp(0.0, 100.0) as f32
}

fn tr(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

fn wide_to_string(buffer: &[u16]) -> String {
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

struct PreviousCpu {
    ticks: u64,
    at: Instant,
}

fn processor_count() -> u32 {
    let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: GetSystemInfo rellena una estructura propia válida.
    unsafe { GetSystemInfo(&mut info) };
    info.dwNumberOfProcessors.max(1)
}

/// Lee memoria de trabajo y ticks de CPU (kernel + usuario). Devuelve `(ticks, bytes)`;
/// `ticks` es `None` si no se pudieron leer los tiempos.
fn query_process(pid: u32) -> (Option<u64>, u64) {
    // SAFETY: handle abierto y cerrado en la misma función; estructuras inicializadas.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (None, 0);
        };
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let memory_bytes = if GetProcessMemoryInfo(handle, &mut counters, counters.cb).is_ok() {
            counters.WorkingSetSize as u64
        } else {
            0
        };
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ticks =
            if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() {
                Some(
                    combine_ticks(kernel.dwLowDateTime, kernel.dwHighDateTime)
                        .saturating_add(combine_ticks(user.dwLowDateTime, user.dwHighDateTime)),
                )
            } else {
                None
            };
        let _ = CloseHandle(handle);
        (ticks, memory_bytes)
    }
}

/// Muestreador de procesos sin hilo permanente: se crea al abrir el panel y se libera al
/// cerrarlo. La primera muestra devuelve CPU 0.0 para todos; hacen falta dos muestras para
/// calcular el porcentaje de CPU por diferencia de tiempos.
pub struct ProcessSampler {
    cpu_count: u32,
    previous: HashMap<u32, PreviousCpu>,
}

impl Default for ProcessSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessSampler {
    pub fn new() -> Self {
        Self {
            cpu_count: processor_count(),
            previous: HashMap::new(),
        }
    }

    pub fn cpu_count(&self) -> u32 {
        self.cpu_count
    }

    /// Enumera los procesos y devuelve la lista ordenada por CPU descendente (empate por
    /// memoria y nombre). No falla: si no hay instantánea devuelve una lista vacía.
    pub fn sample(&mut self) -> Vec<ProcessInfo> {
        let now = Instant::now();
        // SAFETY: la instantánea y los handles se cierran antes de salir.
        let snapshot = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) } {
            Ok(handle) => handle,
            Err(_) => return Vec::new(),
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut processes = Vec::new();
        let mut previous = HashMap::new();
        // SAFETY: recorrido estándar de la instantánea con un búfer local por entrada.
        unsafe {
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let pid = entry.th32ProcessID;
                    let parent_pid = entry.th32ParentProcessID;
                    let name = wide_to_string(&entry.szExeFile);
                    let (ticks, memory_bytes) = query_process(pid);
                    let cpu_percent = match (ticks, self.previous.get(&pid)) {
                        (Some(ticks), Some(old)) => {
                            let elapsed = now.saturating_duration_since(old.at).as_secs_f64();
                            cpu_percent(old.ticks, ticks, elapsed, self.cpu_count)
                        }
                        _ => 0.0,
                    };
                    if let Some(ticks) = ticks {
                        previous.insert(pid, PreviousCpu { ticks, at: now });
                    }
                    processes.push(ProcessInfo {
                        pid,
                        parent_pid,
                        name,
                        memory_bytes,
                        cpu_percent,
                    });
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
        self.previous = previous;
        sort_processes(&mut processes, ProcessSort::Cpu);
        processes
    }

    /// Termina un proceso. Rechaza los PID de sistema (0 y 4) y el propio proceso.
    pub fn terminate(&self, pid: u32) -> Result<(), String> {
        if pid == 0 || pid == 4 {
            return Err(format!(
                "{} (PID {pid})",
                tr(
                    "taskmanager.error.protected_process",
                    "No se puede terminar un proceso del sistema"
                )
            ));
        }
        if pid == std::process::id() {
            return Err(format!(
                "{} (PID {pid})",
                tr(
                    "taskmanager.error.self_process",
                    "No se puede terminar el propio proceso de DUX"
                )
            ));
        }
        // SAFETY: handle con acceso de terminación, cerrado tras la llamada.
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.map_err(|error| {
            let code = (error.code().0 & 0xFFFF) as u32;
            let reason = match code {
                5 => tr(
                    "taskmanager.error.access_denied",
                    "Acceso denegado al terminar el proceso",
                ),
                87 => tr("taskmanager.error.not_found", "El proceso ya no existe"),
                _ => format!(
                    "{}: {error}",
                    tr(
                        "taskmanager.error.terminate_failed",
                        "No se pudo terminar el proceso"
                    )
                ),
            };
            format!("{reason} (PID {pid})")
        })?;
        let result = unsafe { TerminateProcess(handle, 1) };
        let _ = unsafe { CloseHandle(handle) };
        result.map_err(|error| {
            format!(
                "{} (PID {pid}: {error})",
                tr(
                    "taskmanager.error.terminate_failed",
                    "No se pudo terminar el proceso"
                )
            )
        })
    }
}

/// Ruta completa del ejecutable de un proceso (utilidad para la UI; `None` si no se puede leer).
pub fn process_image_path(pid: u32) -> Option<String> {
    // SAFETY: handle y búfer locales liberados en la función.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            windows::Win32::System::Threading::PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(pid: u32, name: &str, memory_bytes: u64, cpu_percent: f32) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: 0,
            name: name.to_string(),
            memory_bytes,
            cpu_percent,
        }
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
    fn no_permite_terminar_procesos_protegidos_ni_el_propio() {
        let sampler = ProcessSampler::new();
        let own = std::process::id();
        for pid in [0, 4, own] {
            let error = sampler.terminate(pid).expect_err("debe rechazar el PID");
            assert!(error.contains("PID"), "mensaje claro: {error}");
        }
    }
}

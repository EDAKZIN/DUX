//! Sensores adicionales: swap, disco (espacio y E/S), red, procesos y batería con `sysinfo`
//! y Win32, y frecuencia de CPU con `CallNtPowerInformation` (la misma fuente que usa
//! sysinfo, sin refrescar su query PDH).
//!
//! Cada lectura es independiente: si un dato no está disponible devuelve `None` (o 0.0 en las
//! tasas de red) sin afectar al resto. La CPU de uso sigue viniendo de `GetSystemTimes`.

use std::collections::HashMap;
use std::mem::size_of;
use std::path::Path;
use std::time::Instant;

use dux_core::format::human_bytes;
use sysinfo::{
    Disk, DiskRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind,
    ProcessesToUpdate, System,
};
use windows::Win32::System::Power::{
    CallNtPowerInformation, GetSystemPowerStatus, PROCESSOR_POWER_INFORMATION,
    ProcessorInformation, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemInformation::{GetSystemInfo, GetTickCount64, SYSTEM_INFO};

use crate::calc::{
    average_frequency_mhz, battery_percent_from_status, bytes_delta_to_mb_s, disk_delta_to_mb_s,
    disk_usage_percent, millis_to_seconds, network_delta_bytes, ratio_percent,
};

/// Lectura del grupo de sensores adicionales.
pub(crate) struct ExtraReading {
    pub cpu_frequency_mhz: Option<f32>,
    pub swap_percent: Option<f32>,
    pub swap_detail: Option<String>,
    pub disk_percent: Option<f32>,
    pub disk_detail: Option<String>,
    pub disk_read_mbps: Option<f32>,
    pub disk_write_mbps: Option<f32>,
    pub net_down_mbps: f32,
    pub net_up_mbps: f32,
    pub process_count: Option<f32>,
    pub battery_percent: Option<f32>,
    pub uptime_seconds: f32,
}

pub(crate) struct ExtraSensors {
    system: System,
    disks: Disks,
    networks: Networks,
    /// Totales acumulados por interfaz de la lectura anterior; `None` hasta la primera.
    prev_net: Option<HashMap<String, (u64, u64)>>,
    last_net: Option<Instant>,
    /// Totales acumulados (lectura, escritura) del disco del sistema de la lectura anterior.
    prev_disk: Option<(u64, u64)>,
    last_disk: Option<Instant>,
}

impl ExtraSensors {
    pub(crate) fn new() -> Self {
        // Solo almacenamiento: no abre el dispositivo para tipo ni E/S (evita coste por disco).
        let disk_kind = DiskRefreshKind::nothing().with_storage();
        Self {
            system: System::new(),
            disks: Disks::new_with_refreshed_list_specifics(disk_kind),
            networks: Networks::new(),
            prev_net: None,
            last_net: None,
            prev_disk: None,
            last_disk: None,
        }
    }

    /// Si `include_processes` es falso se salta la instantánea de procesos (lo más caro),
    /// que el resumen de Inicio no necesita.
    pub(crate) fn sample(&mut self, include_processes: bool) -> ExtraReading {
        // Frecuencia actual media de los núcleos; se consulta directo a powrprof (la misma
        // fuente que usa sysinfo) para no refrescar su query PDH de CPU en cada muestra.
        let cpu_frequency_mhz = cpu_frequency_mhz();

        // Swap: solo el contador de swap (la RAM ya se lee con GlobalMemoryStatusEx).
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_swap());
        let swap_total = self.system.total_swap();
        let swap_used = self.system.used_swap();
        let swap_percent = ratio_percent(swap_used, swap_total);
        let swap_detail = swap_percent
            .map(|_| format!("{} / {}", human_bytes(swap_used), human_bytes(swap_total)));

        let now = Instant::now();

        // Disco del sistema (o el primer disco fijo con espacio como respaldo). La E/S usa
        // los totales acumulados de `IOCTL_DISK_PERFORMANCE`; si el sistema no los da
        // (ambos totales a cero), las tasas quedan en N/D.
        self.disks.refresh_specifics(
            true,
            DiskRefreshKind::nothing().with_storage().with_io_usage(),
        );
        let disk = system_disk(&self.disks);
        let disk_percent =
            disk.and_then(|disk| disk_usage_percent(disk.total_space(), disk.available_space()));
        let disk_detail = disk.filter(|_| disk_percent.is_some()).map(|disk| {
            format!(
                "{} / {}",
                human_bytes(disk.total_space().saturating_sub(disk.available_space())),
                human_bytes(disk.total_space())
            )
        });
        let disk_totals = disk.map(|disk| {
            let usage = disk.usage();
            (usage.total_read_bytes, usage.total_written_bytes)
        });
        let disk_totals = disk_totals.filter(|&(read, written)| read > 0 || written > 0);
        let (disk_read_mbps, disk_write_mbps) = match (self.prev_disk, self.last_disk, disk_totals)
        {
            (Some(previous), Some(last), Some(current)) => {
                let dt_secs = now.duration_since(last).as_secs_f64();
                let (read, written) = disk_delta_to_mb_s(previous, current, dt_secs);
                (Some(read), Some(written))
            }
            // La primera lectura solo fija la referencia; se informa 0 MB/s.
            (_, _, Some(_)) => (Some(0.0), Some(0.0)),
            _ => (None, None),
        };
        self.prev_disk = disk_totals;
        self.last_disk = disk_totals.map(|_| now);

        // Red: tasa por delta de totales acumulados entre muestras; la primera muestra es 0.0
        // y solo fija la referencia.
        self.networks.refresh(true);
        let current = network_totals(&self.networks);
        let (net_down_mbps, net_up_mbps) = match (&self.prev_net, self.last_net) {
            (Some(previous), Some(last)) => {
                let dt_secs = now.duration_since(last).as_secs_f64();
                let (down_bytes, up_bytes) = network_delta_bytes(
                    previous,
                    current
                        .iter()
                        .map(|(name, counters)| (name.as_str(), *counters)),
                );
                (
                    bytes_delta_to_mb_s(down_bytes, dt_secs).unwrap_or(0.0),
                    bytes_delta_to_mb_s(up_bytes, dt_secs).unwrap_or(0.0),
                )
            }
            _ => (0.0, 0.0),
        };
        self.prev_net = Some(current);
        self.last_net = Some(now);

        // Procesos: instantánea de Toolhelp sin abrir handles ni pedir CPU/memoria por proceso.
        let process_count = if include_processes {
            self.system.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing(),
            );
            let count = self.system.processes().len();
            (count > 0).then_some(count as f32)
        } else {
            None
        };

        let battery_percent = battery_percent();
        let uptime_seconds = millis_to_seconds(unsafe { GetTickCount64() });

        ExtraReading {
            cpu_frequency_mhz,
            swap_percent,
            swap_detail,
            disk_percent,
            disk_detail,
            disk_read_mbps,
            disk_write_mbps,
            net_down_mbps,
            net_up_mbps,
            process_count,
            battery_percent,
            uptime_seconds,
        }
    }
}

/// Carga de la batería (%) por `GetSystemPowerStatus`; `None` en equipos sin batería.
fn battery_percent() -> Option<f32> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    battery_percent_from_status(status.BatteryFlag, status.BatteryLifePercent)
}

/// Frecuencia actual media en MHz de los procesadores lógicos (`ProcessorInformation` de
/// `CallNtPowerInformation`, la misma lectura que expone `sysinfo::Cpu::frequency`).
fn cpu_frequency_mhz() -> Option<f32> {
    let mut info = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&mut info) };
    // GetSystemInfo cubre el grupo actual; se acota para no reservar de más.
    let count = (info.dwNumberOfProcessors as usize).clamp(1, 1024);
    let mut buffer = vec![PROCESSOR_POWER_INFORMATION::default(); count];
    let bytes = (count * size_of::<PROCESSOR_POWER_INFORMATION>()) as u32;
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(buffer.as_mut_ptr().cast()),
            bytes,
        )
    };
    if status.is_err() {
        return None;
    }
    average_frequency_mhz(
        buffer
            .iter()
            .map(|processor| u64::from(processor.CurrentMhz)),
    )
}

fn is_loopback_name(name: &str) -> bool {
    name.to_ascii_lowercase().contains("loopback")
}

fn network_totals(networks: &Networks) -> HashMap<String, (u64, u64)> {
    networks
        .list()
        .iter()
        .filter(|(name, _)| !is_loopback_name(name))
        .map(|(name, data)| {
            (
                name.clone(),
                (data.total_received(), data.total_transmitted()),
            )
        })
        .collect()
}

fn normalize_mount(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

/// Disco del sistema (`SystemDrive`, normalmente `C:`) o, si no aparece, el primer disco
/// fijo con espacio total válido.
fn system_disk(disks: &Disks) -> Option<&Disk> {
    let system_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    let list = disks.list();
    list.iter()
        .find(|disk| normalize_mount(disk.mount_point()) == system_drive)
        .or_else(|| {
            list.iter()
                .find(|disk| !disk.is_removable() && disk.total_space() > 0)
        })
        .or_else(|| list.iter().find(|disk| disk.total_space() > 0))
}

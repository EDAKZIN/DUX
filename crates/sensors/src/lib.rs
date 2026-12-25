//! Sensores del sistema: CPU, RAM, GPU, VRAM, disco (espacio y E/S), red, ping, procesos,
//! batería, tiempo encendido, temperatura de CPU y FPS.
//!
//! La GPU NVIDIA se lee por NVML cargado dinámicamente (temperatura, potencia, ventilador,
//! reloj, uso y VRAM); si no hay `nvml.dll` se cae a PDH/DXGI como antes. Frecuencia de CPU,
//! swap, disco, red, procesos, batería y uptime salen de `sysinfo` y Win32 (ver `extra`).
//! El ping ICMP a `1.1.1.1` corre en el hilo `dux-ping` (ver `ping`). La temperatura de CPU
//! se intenta por WMI ACPI y PDH Thermal Zone (hilo aparte, ver `thermal`), y si el firmware
//! no expone zonas, por el archivo que escribe el helper elevado opcional
//! `vendor/bin/lhm/cpu-temp.exe` (LibreHardwareMonitorLib + PawnIO; ver `helper`). Los FPS
//! salen de NVIDIA FrameView SDK (`vendor/bin/frameview/fv-fps.exe`, sin administrador si
//! NVIDIA App está instalado) como fuente primaria y de PresentMon
//! (`vendor/bin/presentmon`, ETW directo) como respaldo (ver `fps`), solo si la app inicia la
//! captura con `start_fps_capture()`; si no, quedan en `None` (N/D). La potencia de CPU
//! requiere driver de kernel y también queda en `None` (N/D) sin tratar el caso como error.

/// Actividad reciente de los sensores: los hilos de fondo (ping, WMI térmico) solo
/// consultan el sistema si `sample()` se ha pedido en los últimos segundos.
mod activity {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    /// Margen sin muestras tras el cual los hilos de fondo dejan de consultar.
    pub(crate) const IDLE_AFTER: Duration = Duration::from_secs(15);
    /// Cadencia de sondeo de la marca mientras los hilos están inactivos.
    pub(crate) const IDLE_POLL: Duration = Duration::from_millis(500);

    static EPOCH: OnceLock<Instant> = OnceLock::new();
    static ACTIVE_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

    fn now_ms() -> u64 {
        EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
    }

    fn is_recent(active_until_ms: u64, now_ms: u64) -> bool {
        now_ms <= active_until_ms
    }

    /// Marca que `sample()` se acaba de pedir.
    pub(crate) fn touch() {
        let until = now_ms().saturating_add(IDLE_AFTER.as_millis() as u64);
        ACTIVE_UNTIL_MS.store(until, Ordering::Relaxed);
    }

    /// `true` si hubo una muestra hace menos de [`IDLE_AFTER`].
    pub(crate) fn recent() -> bool {
        is_recent(ACTIVE_UNTIL_MS.load(Ordering::Relaxed), now_ms())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn marca_de_actividad_expira() {
            assert!(!is_recent(0, 1));
            assert!(is_recent(15_000, 0));
            assert!(is_recent(15_000, 15_000));
            assert!(!is_recent(15_000, 15_001));
        }
    }
}

mod calc;
mod extra;
mod fps;
mod helper;
mod nvml;
mod ping;
mod thermal;

pub use calc::{
    CpuTimes, aggregate_gpu_usage, battery_percent_from_status, cpu_percent, disk_delta_to_mb_s,
    hottest_celsius, kelvin_to_celsius, memory_percent, milliwatts_to_watts, parse_engine_type,
    ratio_percent, tenths_kelvin_to_celsius,
};
pub use fps::{
    FPS_FRAMEVIEW_DIR, FPS_FRAMEVIEW_EXE, FPS_SESSION_NAME, FPS_SIDECAR_DIR, FPS_SIDECAR_EXE,
    FpsBackend, cached_fps, fps_backend, fps_capture_running, frameview_path,
    frameview_sdk_available, presentmon_path, start_fps_capture, stop_fps_capture,
};
pub use helper::{
    CPU_TEMP_HELPER_DIR, CPU_TEMP_HELPER_EXE, cpu_temp_driver_available, cpu_temp_helper_path,
    cpu_temp_helper_running, start_cpu_temp_helper,
};
pub use ping::{
    PING_PAYLOAD_LEN, PING_TARGET, PING_TIMEOUT_MS, cached_rtt_ms, echo_payload, ipv4_to_in_addr,
    ping_once, rtt_from_reply,
};

use std::mem::size_of;
use std::sync::Mutex;

use dux_contracts::metrics::{MetricKind, MetricSample, MetricsProvider};
use dux_core::format::human_bytes;
use dux_core::logging;
use extra::ExtraSensors;
use nvml::{Nvml, NvmlReading};
use thermal::ThermalWmi;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3, IDXGIFactory4,
};
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{Interface, PCWSTR, w};

/// Condición que PDH añade a la bandera de formato para no recortar cada instancia a 100.
const PDH_FMT_NOCAP100: u32 = 0x8000;
const MAX_PDH_BUFFER_BYTES: u32 = 16 * 1024 * 1024;
/// Motores de GPU: PDH usa nombres de instancia en inglés aunque Windows esté en español.
const GPU_ENGINE_COUNTER: PCWSTR = w!("\\GPU Engine(*)\\Utilization Percentage");
/// Uso dedicado de todos los procesos por adaptador; se empareja con DXGI por LUID.
const GPU_MEMORY_COUNTER: PCWSTR = w!("\\GPU Adapter Memory(*)\\Dedicated Usage");
/// Temperatura de las zonas térmicas del firmware en Kelvin (puede no existir).
const THERMAL_ZONE_COUNTER: PCWSTR = w!("\\Thermal Zone Information(*)\\Temperature");

struct PdhSensors {
    query: PDH_HQUERY,
    engine: Option<PDH_HCOUNTER>,
    vram_usage: Option<PDH_HCOUNTER>,
    thermal: Option<PDH_HCOUNTER>,
}

// Los handles PDH se usan siempre bajo el Mutex de `WindowsSensors`; el contrato exige Send + Sync.
unsafe impl Send for PdhSensors {}
unsafe impl Sync for PdhSensors {}

impl Drop for PdhSensors {
    fn drop(&mut self) {
        if !self.query.0.is_null() {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

struct PdhReadings {
    gpu: Option<f32>,
    vram: Option<Vec<(String, u64)>>,
    cpu_temp_c: Option<f32>,
}

/// Proveedor real de métricas con `GetSystemTimes`, `GlobalMemoryStatusEx`, PDH, DXGI,
/// NVML dinámico para la GPU NVIDIA y WMI/PDH para la temperatura de CPU.
pub struct WindowsSensors {
    prev_cpu: Mutex<Option<CpuTimes>>,
    pdh: Mutex<Option<PdhSensors>>,
    nvml: Mutex<Option<Nvml>>,
    extra: Mutex<ExtraSensors>,
    thermal_wmi: ThermalWmi,
}

impl WindowsSensors {
    /// Abre los contadores disponibles. Si alguno falla, esa métrica queda en N/D.
    pub fn new() -> Result<WindowsSensors, String> {
        let pdh = open_pdh();
        if pdh.is_none() {
            logging::warn(
                "sensores: no se pudieron abrir los contadores PDH; se usara NVML o DXGI si esta disponible",
            );
        }
        // El ping ICMP corre en su propio hilo; la primera muestra puede salir N/D si aún
        // no ha llegado la primera respuesta.
        ping::start();
        Ok(WindowsSensors {
            prev_cpu: Mutex::new(None),
            pdh: Mutex::new(pdh),
            nvml: Mutex::new(Nvml::open()),
            extra: Mutex::new(ExtraSensors::new()),
            thermal_wmi: ThermalWmi::start(),
        })
    }

    fn sample_cpu(&self) -> Option<f32> {
        let current = read_cpu_times()?;
        let mut prev = self.prev_cpu.lock().unwrap_or_else(|p| p.into_inner());
        let value = match *prev {
            // La primera lectura solo sirve de referencia; se informa 0 hasta tener delta.
            None => 0.0,
            Some(previous) => cpu_percent(previous, current)?,
        };
        *prev = Some(current);
        Some(value)
    }

    /// Una sola recogida PDH por muestra: los contadores de tasa necesitan intervalos reales.
    fn sample_pdh(&self) -> PdhReadings {
        let mut guard = self.pdh.lock().unwrap_or_else(|p| p.into_inner());
        let Some(pdh) = guard.as_mut() else {
            return PdhReadings {
                gpu: None,
                vram: None,
                cpu_temp_c: None,
            };
        };
        let status = unsafe { PdhCollectQueryData(pdh.query) };
        if status != 0 {
            return PdhReadings {
                gpu: None,
                vram: None,
                cpu_temp_c: None,
            };
        }
        let gpu = pdh
            .engine
            .and_then(|counter| unsafe { read_counter_array(counter) })
            .and_then(aggregate_gpu_usage);
        let vram = pdh
            .vram_usage
            .and_then(|counter| unsafe { read_counter_array(counter) })
            .map(|items| {
                items
                    .into_iter()
                    .filter(|(_, value)| *value >= 0.0)
                    .map(|(name, value)| (name, value.round() as u64))
                    .collect()
            });
        // `\Thermal Zone Information(*)\Temperature` llega en Kelvin; se elige la zona más caliente.
        let cpu_temp_c = pdh
            .thermal
            .and_then(|counter| unsafe { read_counter_array(counter) })
            .and_then(|items| {
                hottest_celsius(
                    items
                        .into_iter()
                        .filter_map(|(_, value)| kelvin_to_celsius(value as f32)),
                )
            });
        PdhReadings {
            gpu,
            vram,
            cpu_temp_c,
        }
    }

    /// Lectura NVML de la GPU NVIDIA; todo `None` si el driver no ofrece NVML.
    fn sample_nvml(&self) -> NvmlReading {
        let guard = self
            .nvml
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_ref() {
            Some(nvml) => nvml.sample(),
            None => NvmlReading::default(),
        }
    }
}

impl MetricsProvider for WindowsSensors {
    fn sample(&self) -> Vec<MetricSample> {
        activity::touch();
        let readings = self.sample_pdh();
        let gpu = self.sample_nvml();
        let cpu = self.sample_cpu();
        let ram = read_ram();
        let extra = self
            .extra
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .sample();
        // NVML manda para la GPU NVIDIA; si no está, se mantiene PDH/DXGI.
        let gpu_usage = gpu.gpu_usage.or(readings.gpu);
        // Temperatura de CPU: WMI (en caché) o PDH; si ninguno da valor, archivo del helper.
        let cpu_temp = match (self.thermal_wmi.celsius(), readings.cpu_temp_c) {
            (Some(wmi), Some(pdh)) => Some(wmi.max(pdh)),
            (Some(wmi), None) => Some(wmi),
            (None, Some(pdh)) => Some(pdh),
            (None, None) => thermal::read_helper_celsius(),
        };
        let vram = gpu
            .vram
            .as_ref()
            .map(|vram| VramReading {
                percent: vram.percent,
                current: vram.used,
                budget: vram.total,
                adapter: gpu.name.clone().unwrap_or_else(|| "GPU".to_string()),
            })
            .or_else(|| read_vram(readings.vram.as_deref()));

        let mut ram_sample = MetricSample::new(
            MetricKind::RamUsage,
            ram.as_ref().map(|reading| reading.percent),
            "%",
        );
        if let Some(reading) = &ram {
            ram_sample = ram_sample.with_detail(format!(
                "{} / {}",
                human_bytes(reading.used),
                human_bytes(reading.total)
            ));
        }

        let mut vram_sample = MetricSample::new(
            MetricKind::VramUsage,
            vram.as_ref().map(|reading| reading.percent),
            "%",
        );
        if let Some(reading) = &vram {
            vram_sample = vram_sample.with_detail(format!(
                "{} / {} - {}",
                human_bytes(reading.current),
                human_bytes(reading.budget),
                reading.adapter
            ));
        }

        let swap_sample = {
            let sample = MetricSample::new(MetricKind::SwapUsage, extra.swap_percent, "%");
            match extra.swap_detail {
                Some(detail) if extra.swap_percent.is_some() => sample.with_detail(detail),
                _ => sample,
            }
        };
        let disk_sample = {
            let sample = MetricSample::new(MetricKind::DiskUsage, extra.disk_percent, "%");
            match extra.disk_detail {
                Some(detail) if extra.disk_percent.is_some() => sample.with_detail(detail),
                _ => sample,
            }
        };

        let gpu_name = gpu.name.as_deref();
        // Mismo orden que MetricKind::ALL.
        vec![
            MetricSample::new(MetricKind::CpuUsage, cpu, "%"),
            // WMI ACPI / PDH Thermal Zone / archivo del helper; N/D sin ninguna fuente.
            MetricSample::new(MetricKind::CpuTemperature, cpu_temp, "°C"),
            // Requiere driver de kernel: no hay lectura fiable sin privilegios.
            MetricSample::new(MetricKind::CpuPower, None, "W"),
            MetricSample::new(MetricKind::CpuFrequency, extra.cpu_frequency_mhz, "MHz"),
            MetricSample::new(MetricKind::GpuUsage, gpu_usage, "%"),
            gpu_sample(
                MetricKind::GpuTemperature,
                gpu.temperature_c,
                "°C",
                gpu_name,
            ),
            gpu_sample(MetricKind::GpuPower, gpu.power_w, "W", gpu_name),
            gpu_sample(MetricKind::GpuFan, gpu.fan_percent, "%", gpu_name),
            gpu_sample(MetricKind::GpuClock, gpu.clock_mhz, "MHz", gpu_name),
            // Captura opcional con PresentMon; N/D si no está activa o sin datos frescos.
            MetricSample::new(MetricKind::Fps, fps::cached_fps(), "FPS"),
            ram_sample,
            vram_sample,
            swap_sample,
            disk_sample,
            MetricSample::new(MetricKind::DiskRead, extra.disk_read_mbps, "MB/s"),
            MetricSample::new(MetricKind::DiskWrite, extra.disk_write_mbps, "MB/s"),
            MetricSample::new(MetricKind::NetDown, Some(extra.net_down_mbps), "MB/s"),
            MetricSample::new(MetricKind::NetUp, Some(extra.net_up_mbps), "MB/s"),
            // Último RTT ICMP en ms (hilo `dux-ping`); N/D si falló la última petición.
            MetricSample::new(MetricKind::Ping, ping::cached_rtt_ms(), "ms"),
            MetricSample::new(MetricKind::ProcessCount, extra.process_count, ""),
            MetricSample::new(MetricKind::Battery, extra.battery_percent, "%"),
            // Segundos desde el arranque; el formato ("3 h 20 min") lo pone la UI.
            MetricSample::new(MetricKind::Uptime, Some(extra.uptime_seconds), ""),
        ]
    }
}

/// Muestra de GPU con el nombre del adaptador como detalle solo si hay valor.
fn gpu_sample(
    kind: MetricKind,
    value: Option<f32>,
    unit: &'static str,
    name: Option<&str>,
) -> MetricSample {
    let sample = MetricSample::new(kind, value, unit);
    match (value, name) {
        (Some(_), Some(name)) => sample.with_detail(name),
        _ => sample,
    }
}

fn open_pdh() -> Option<PdhSensors> {
    let mut query = PDH_HQUERY::default();
    let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
    if status != 0 {
        logging::warn(&format!("sensores: PdhOpenQueryW fallo ({status})"));
        return None;
    }
    let engine = add_counter(query, GPU_ENGINE_COUNTER, "GPU Engine");
    let vram_usage = add_counter(query, GPU_MEMORY_COUNTER, "GPU Adapter Memory");
    // La temperatura por PDH es opcional: en muchos equipos el contador no existe.
    let thermal = add_optional_counter(query, THERMAL_ZONE_COUNTER);
    if engine.is_none() && vram_usage.is_none() && thermal.is_none() {
        unsafe {
            PdhCloseQuery(query);
        }
        return None;
    }
    let pdh = PdhSensors {
        query,
        engine,
        vram_usage,
        thermal,
    };
    // Primera recogida para que los contadores de tasa tengan una referencia; si falla,
    // las siguientes llamadas a sample() lo reintentan.
    let status = unsafe { PdhCollectQueryData(pdh.query) };
    if status != 0 {
        logging::warn(&format!("sensores: primera recogida PDH fallo ({status})"));
    }
    Some(pdh)
}

fn add_counter(query: PDH_HQUERY, path: PCWSTR, label: &str) -> Option<PDH_HCOUNTER> {
    let mut counter = PDH_HCOUNTER::default();
    let status = unsafe { PdhAddEnglishCounterW(query, path, 0, &mut counter) };
    if status != 0 {
        logging::warn(&format!(
            "sensores: no se pudo abrir el contador PDH {label} ({status})"
        ));
        return None;
    }
    Some(counter)
}

/// Añade un contador opcional sin avisar si no existe (por ejemplo, zonas térmicas).
fn add_optional_counter(query: PDH_HQUERY, path: PCWSTR) -> Option<PDH_HCOUNTER> {
    let mut counter = PDH_HCOUNTER::default();
    let status = unsafe { PdhAddEnglishCounterW(query, path, 0, &mut counter) };
    (status == 0).then_some(counter)
}

/// Lee un contador PDH con varias instancias (formato double) como pares nombre/valor.
unsafe fn read_counter_array(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    let format = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
    let mut buffer_size = 0u32;
    let mut item_count = 0u32;
    let mut status = unsafe {
        PdhGetFormattedCounterArrayW(counter, format, &mut buffer_size, &mut item_count, None)
    };
    let mut buffer: Vec<usize> = Vec::new();

    for _ in 0..3 {
        if status != PDH_MORE_DATA {
            return None;
        }
        if buffer_size == 0 || item_count == 0 || buffer_size > MAX_PDH_BUFFER_BYTES {
            return None;
        }
        // Vector de usize para garantizar la alineacion de los elementos que escribe PDH.
        buffer.clear();
        buffer.resize((buffer_size as usize).div_ceil(size_of::<usize>()), 0);
        let mut size = buffer_size;
        let mut count = item_count;
        status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                format,
                &mut size,
                &mut count,
                Some(buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>()),
            )
        };
        if status == PDH_MORE_DATA {
            buffer_size = size;
            item_count = count;
            continue;
        }
        if status != 0 {
            return None;
        }
        let items = unsafe {
            std::slice::from_raw_parts(
                buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                count as usize,
            )
        };
        let mut readings = Vec::with_capacity(items.len());
        for item in items {
            if item.szName.is_null() {
                continue;
            }
            let cstatus = item.FmtValue.CStatus;
            if cstatus != PDH_CSTATUS_VALID_DATA && cstatus != PDH_CSTATUS_NEW_DATA {
                continue;
            }
            let Ok(name) = (unsafe { item.szName.to_string() }) else {
                continue;
            };
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            if value.is_finite() {
                readings.push((name, value));
            }
        }
        return Some(readings);
    }
    None
}

fn read_cpu_times() -> Option<CpuTimes> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    Some(CpuTimes {
        idle: filetime_to_u64(idle),
        kernel: filetime_to_u64(kernel),
        user: filetime_to_u64(user),
    })
}

fn filetime_to_u64(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | u64::from(time.dwLowDateTime)
}

struct RamReading {
    percent: f32,
    used: u64,
    total: u64,
}

fn read_ram() -> Option<RamReading> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    let percent = memory_percent(status.ullTotalPhys, status.ullAvailPhys)?;
    Some(RamReading {
        percent,
        used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys),
        total: status.ullTotalPhys,
    })
}

struct VramReading {
    percent: f32,
    current: u64,
    budget: u64,
    adapter: String,
}

/// VRAM del primer adaptador hardware con descripcion y presupuesto validos.
/// Si DXGI falla (controlador antiguo o sin adaptador), la metrica queda en N/D.
fn read_vram(pdh_usage: Option<&[(String, u64)]>) -> Option<VramReading> {
    let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory1() }.ok()?;
    for index in 0..16u32 {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(_) => break,
        };
        if let Some(reading) = vram_from_adapter(&adapter, pdh_usage) {
            return Some(reading);
        }
    }
    None
}

fn vram_from_adapter(
    adapter: &IDXGIAdapter1,
    pdh_usage: Option<&[(String, u64)]>,
) -> Option<VramReading> {
    let desc = unsafe { adapter.GetDesc1() }.ok()?;
    if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
        return None;
    }
    let adapter_name = String::from_utf16_lossy(&desc.Description);
    let adapter_name = adapter_name.trim_matches('\0').trim();
    if adapter_name.is_empty() {
        return None;
    }
    let adapter3: IDXGIAdapter3 = adapter.cast().ok()?;
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    unsafe {
        adapter3
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
            .ok()?
    };
    if info.Budget == 0 {
        return None;
    }
    // QueryVideoMemoryInfo da el presupuesto del sistema pero el uso del proceso actual
    // (0 B para DUX). El uso real del sistema sale del contador PDH, emparejado por LUID;
    // si PDH no lo ofrece, queda el uso de DXGI como respaldo.
    let mut current = info.CurrentUsage;
    if let Some(readings) = pdh_usage {
        let luid_prefix = format!(
            "luid_0x{:08x}_0x{:08x}_",
            desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
        );
        if let Some((_, bytes)) = readings.iter().find(|(instance, _)| {
            instance
                .get(..luid_prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(&luid_prefix))
        }) {
            current = *bytes;
        } else if readings.len() == 1 {
            current = readings[0].1;
        }
    }
    let percent = ratio_percent(current, info.Budget)?;
    Some(VramReading {
        percent,
        current,
        budget: info.Budget,
        adapter: adapter_name.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_contracts::metrics::MetricKind;

    #[test]
    fn muestra_real_cubre_todas_las_metricas() {
        let sensors = WindowsSensors::new().expect("sensores");
        let first = sensors.sample();
        assert_eq!(first.len(), MetricKind::ALL.len());
        for (sample, kind) in first.iter().zip(MetricKind::ALL) {
            assert_eq!(sample.kind, *kind);
            if let Some(value) = sample.value {
                assert!(value.is_finite(), "{:?} no finito: {value}", sample.kind);
                assert!(value >= 0.0, "{:?} negativo: {value}", sample.kind);
                if matches!(
                    sample.kind,
                    MetricKind::CpuUsage
                        | MetricKind::GpuUsage
                        | MetricKind::RamUsage
                        | MetricKind::VramUsage
                        | MetricKind::SwapUsage
                        | MetricKind::DiskUsage
                ) {
                    assert!(value <= 100.0, "{:?} fuera de rango: {value}", sample.kind);
                }
                if sample.kind == MetricKind::ProcessCount {
                    assert!(value >= 1.0, "procesos: {value}");
                }
            }
        }

        // Segunda muestra: ejercita el delta de CPU y la reutilización del query PDH.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let second = sensors.sample();
        assert_eq!(second.len(), MetricKind::ALL.len());
        let by_kind = |kind: MetricKind| {
            second
                .iter()
                .find(|sample| sample.kind == kind)
                .expect("muestra presente")
        };
        assert!(matches!(
            by_kind(MetricKind::CpuUsage).value,
            Some(value) if (0.0..=100.0).contains(&value)
        ));
        // Sin driver de kernel esta métrica sigue sin dato.
        assert_eq!(by_kind(MetricKind::CpuPower).value, None);
        // Sin captura de FPS activa esta métrica sigue sin dato.
        assert_eq!(by_kind(MetricKind::Fps).value, None);
        // Ping: N/D si falló la última petición; si hay dato, RTT plausible en ms.
        if let Some(rtt) = by_kind(MetricKind::Ping).value {
            assert!(rtt.is_finite() && (0.0..=PING_TIMEOUT_MS as f32).contains(&rtt));
        }
        // Temperatura de CPU: si el firmware expone zonas (WMI/PDH), valor plausible; si no, N/D.
        if let Some(value) = by_kind(MetricKind::CpuTemperature).value {
            assert!(value.is_finite() && (-40.0..=150.0).contains(&value));
        }
        // GPU: con NVML hay temperatura, potencia, ventilador y reloj; sin NVML quedan en N/D.
        for kind in [
            MetricKind::GpuTemperature,
            MetricKind::GpuPower,
            MetricKind::GpuFan,
            MetricKind::GpuClock,
        ] {
            if let Some(value) = by_kind(kind).value {
                assert!(value.is_finite() && value >= 0.0, "{kind:?}: {value}");
            }
        }
        if let Some(fan) = by_kind(MetricKind::GpuFan).value {
            assert!(fan <= 100.0, "ventilador fuera de rango: {fan}");
        }
        if let Some(clock) = by_kind(MetricKind::GpuClock).value {
            assert!(clock > 0.0, "reloj invalido: {clock}");
        }
        // Batería: 0..=100 si existe; en sobremesa es N/D.
        if let Some(battery) = by_kind(MetricKind::Battery).value {
            assert!((0.0..=100.0).contains(&battery));
        }
        // Uptime: segundos desde el arranque, siempre presente y creciente.
        let uptime = by_kind(MetricKind::Uptime).value.expect("uptime presente");
        assert!(uptime.is_finite() && uptime > 0.0);
        let uptime_later = sensors
            .sample()
            .into_iter()
            .find(|sample| sample.kind == MetricKind::Uptime)
            .and_then(|sample| sample.value)
            .expect("uptime presente");
        assert!(uptime_later >= uptime);
        // E/S de disco: si el sistema expone IOCTL_DISK_PERFORMANCE hay tasas no negativas.
        for kind in [MetricKind::DiskRead, MetricKind::DiskWrite] {
            let sample = by_kind(kind);
            assert_eq!(sample.unit, "MB/s");
            if let Some(value) = sample.value {
                assert!(value.is_finite() && value >= 0.0, "{kind:?}: {value}");
            }
        }

        let ram = by_kind(MetricKind::RamUsage);
        assert!(ram.value.is_some());
        assert!(ram.detail.is_some());

        // Sensores ampliados con sysinfo: finitos, no negativos y con detalle donde aplica.
        for kind in [
            MetricKind::NetDown,
            MetricKind::NetUp,
            MetricKind::ProcessCount,
        ] {
            let sample = by_kind(kind);
            let value = sample.value.expect("tasa o conteo presentes");
            assert!(value.is_finite() && value >= 0.0, "{kind:?}: {value}");
        }
        assert!(by_kind(MetricKind::ProcessCount).value.unwrap() >= 1.0);
        if let Some(value) = by_kind(MetricKind::CpuFrequency).value {
            assert!(value > 0.0 && value.is_finite());
        }
        let swap = by_kind(MetricKind::SwapUsage);
        if let Some(value) = swap.value {
            assert!((0.0..=100.0).contains(&value));
            assert!(swap.detail.is_some());
        } else {
            assert!(swap.detail.is_none());
        }
        let disk = by_kind(MetricKind::DiskUsage);
        if let Some(value) = disk.value {
            assert!((0.0..=100.0).contains(&value));
            assert!(disk.detail.is_some());
        }
        assert_eq!(by_kind(MetricKind::NetDown).unit, "MB/s");
        assert_eq!(by_kind(MetricKind::NetUp).unit, "MB/s");
        assert_eq!(by_kind(MetricKind::ProcessCount).unit, "");
        assert_eq!(by_kind(MetricKind::CpuFrequency).unit, "MHz");
        assert_eq!(by_kind(MetricKind::GpuFan).unit, "%");
        assert_eq!(by_kind(MetricKind::GpuClock).unit, "MHz");
        assert_eq!(by_kind(MetricKind::Battery).unit, "%");
        assert_eq!(by_kind(MetricKind::Uptime).unit, "");
        assert_eq!(by_kind(MetricKind::Ping).unit, "ms");
    }
}

//! Lectura opcional de la GPU mediante NVML (`nvml.dll` del driver NVIDIA), cargada en
//! tiempo de ejecución para no enlazarla ni depender de ella. Si no está o falla, todo
//! queda en `None` y los sensores siguen con PDH/DXGI.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows::Win32::Foundation::{FARPROC, FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCSTR, s, w};

use crate::calc::{milliwatts_to_watts, ratio_percent};

const NVML_SUCCESS: i32 = 0;
/// Temperatura del núcleo de la GPU (`NVML_TEMPERATURE_GPU`).
const NVML_TEMPERATURE_GPU: u32 = 0;
/// Tamaño del buffer de `nvmlDeviceGetName`.
const DEVICE_NAME_LEN: usize = 96;

type NvmlInit = unsafe extern "C" fn() -> i32;
type NvmlShutdown = unsafe extern "C" fn() -> i32;
type NvmlGetCount = unsafe extern "C" fn(*mut u32) -> i32;
type NvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlGetTemperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type NvmlGetPowerUsage = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type NvmlGetUtilization = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type NvmlGetMemory = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;
type NvmlGetName = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;

/// `nvmlUtilization_t`: porcentajes de uso del núcleo y de la memoria.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)] // La API C rellena ambos campos; `memory` no se muestra.
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

/// `nvmlMemory_t`: memoria de dispositivo total, libre y usada en bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)] // La API C rellena los tres campos; `free` no se usa.
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

struct Api {
    init: NvmlInit,
    shutdown: NvmlShutdown,
    get_count: NvmlGetCount,
    get_handle: NvmlGetHandle,
    get_temperature: NvmlGetTemperature,
    get_power: NvmlGetPowerUsage,
    get_utilization: NvmlGetUtilization,
    get_memory: NvmlGetMemory,
    get_name: Option<NvmlGetName>,
}

/// VRAM de la GPU NVIDIA.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct NvmlVram {
    pub percent: f32,
    pub used: u64,
    pub total: u64,
}

/// Valores que NVML haya podido leer; el resto queda en `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct NvmlReading {
    pub name: Option<String>,
    pub gpu_usage: Option<f32>,
    pub temperature_c: Option<f32>,
    pub power_w: Option<f32>,
    pub vram: Option<NvmlVram>,
}

/// Biblioteca NVML cargada e inicializada sobre la primera GPU.
pub(super) struct Nvml {
    module: HMODULE,
    device: *mut c_void,
    name: Option<String>,
    shutdown: NvmlShutdown,
    get_temperature: NvmlGetTemperature,
    get_power: NvmlGetPowerUsage,
    get_utilization: NvmlGetUtilization,
    get_memory: NvmlGetMemory,
}

// El handle se usa siempre desde el Mutex de `WindowsSensors`.
unsafe impl Send for Nvml {}

impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
            let _ = FreeLibrary(self.module);
        }
    }
}

/// Busca un símbolo y lo convierte al tipo de función esperado.
unsafe fn symbol<T: Copy>(module: HMODULE, name: PCSTR) -> Option<T> {
    if size_of::<T>() != size_of::<FARPROC>() {
        return None;
    }
    // GetProcAddress devuelve `FARPROC` (Option); `?` desempaqueta la dirección.
    let address = unsafe { GetProcAddress(module, name) }?;
    Some(unsafe { std::mem::transmute_copy::<_, T>(&address) })
}

fn resolve(module: HMODULE) -> Option<Api> {
    unsafe {
        Some(Api {
            init: symbol(module, s!("nvmlInit_v2"))?,
            shutdown: symbol(module, s!("nvmlShutdown"))?,
            get_count: symbol(module, s!("nvmlDeviceGetCount_v2"))?,
            get_handle: symbol(module, s!("nvmlDeviceGetHandleByIndex_v2"))?,
            get_temperature: symbol(module, s!("nvmlDeviceGetTemperature"))?,
            get_power: symbol(module, s!("nvmlDeviceGetPowerUsage"))?,
            get_utilization: symbol(module, s!("nvmlDeviceGetUtilizationRates"))?,
            get_memory: symbol(module, s!("nvmlDeviceGetMemoryInfo"))?,
            get_name: symbol(module, s!("nvmlDeviceGetName")),
        })
    }
}

fn read_name(get_name: NvmlGetName, device: *mut c_void) -> Option<String> {
    let mut buffer = [0u8; DEVICE_NAME_LEN];
    let status = unsafe { get_name(device, buffer.as_mut_ptr(), buffer.len() as u32) };
    if status != NVML_SUCCESS {
        return None;
    }
    let end = buffer
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(buffer.len());
    let name = String::from_utf8_lossy(&buffer[..end]).trim().to_string();
    (!name.is_empty()).then_some(name)
}

impl Nvml {
    /// Carga `nvml.dll` y toma la GPU 0. `None` si el driver no está o no responde.
    pub(super) fn open() -> Option<Self> {
        let module = unsafe { LoadLibraryW(w!("nvml.dll")) }.ok()?;
        let Some(api) = resolve(module) else {
            unsafe {
                let _ = FreeLibrary(module);
            }
            return None;
        };
        if unsafe { (api.init)() } != NVML_SUCCESS {
            unsafe {
                let _ = FreeLibrary(module);
            }
            return None;
        }
        let device = (|| {
            let mut count = 0u32;
            if unsafe { (api.get_count)(&mut count) } != NVML_SUCCESS || count == 0 {
                return None;
            }
            let mut device = ptr::null_mut();
            if unsafe { (api.get_handle)(0, &mut device) } != NVML_SUCCESS || device.is_null() {
                return None;
            }
            Some(device)
        })();
        let Some(device) = device else {
            unsafe {
                (api.shutdown)();
                let _ = FreeLibrary(module);
            }
            return None;
        };
        let name = api
            .get_name
            .and_then(|get_name| read_name(get_name, device));
        Some(Self {
            module,
            device,
            name,
            shutdown: api.shutdown,
            get_temperature: api.get_temperature,
            get_power: api.get_power,
            get_utilization: api.get_utilization,
            get_memory: api.get_memory,
        })
    }

    fn temperature(&self) -> Option<u32> {
        let mut value = 0u32;
        let status =
            unsafe { (self.get_temperature)(self.device, NVML_TEMPERATURE_GPU, &mut value) };
        (status == NVML_SUCCESS).then_some(value)
    }

    fn power_mw(&self) -> Option<u32> {
        let mut value = 0u32;
        let status = unsafe { (self.get_power)(self.device, &mut value) };
        (status == NVML_SUCCESS).then_some(value)
    }

    fn utilization(&self) -> Option<NvmlUtilization> {
        let mut value = NvmlUtilization::default();
        let status = unsafe { (self.get_utilization)(self.device, &mut value) };
        (status == NVML_SUCCESS).then_some(value)
    }

    fn memory(&self) -> Option<NvmlMemory> {
        let mut value = NvmlMemory::default();
        let status = unsafe { (self.get_memory)(self.device, &mut value) };
        (status == NVML_SUCCESS).then_some(value)
    }

    /// Lee temperatura, potencia, uso y VRAM de la GPU.
    pub(super) fn sample(&self) -> NvmlReading {
        let temperature_c = self.temperature().map(|value| value as f32);
        let power_w = self.power_mw().map(milliwatts_to_watts);
        let gpu_usage = self.utilization().map(|value| value.gpu.min(100) as f32);
        let vram = self.memory().and_then(|memory| {
            let percent = ratio_percent(memory.used, memory.total)?;
            Some(NvmlVram {
                percent,
                used: memory.used,
                total: memory.total,
            })
        });
        NvmlReading {
            name: self.name.clone(),
            gpu_usage,
            temperature_c,
            power_w,
            vram,
        }
    }
}

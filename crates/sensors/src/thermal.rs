//! Temperatura de CPU por tres vías:
//! - WMI `root\WMI` -> `MSAcpi_ThermalZoneTemperature` (`CurrentTemperature` en décimas de
//!   Kelvin), consultado en un hilo propio cada 3 s y cacheado en un atómico; `sample()` no bloquea.
//! - PDH `\Thermal Zone Information(*)\Temperature` (Kelvin), que se recoge junto al resto de
//!   contadores PDH en `sample()`.
//! - Archivo del helper elevado `vendor/bin/lhm/cpu-temp.exe` (`<datos>\data\cpu_temp.txt`),
//!   que lee la CPU con LibreHardwareMonitorLib + PawnIO. Solo se acepta si el archivo se
//!   modificó en los últimos 10 s y el valor es plausible.
//!
//! Si hay varias zonas se toma la más caliente. En equipos cuyo firmware no expone zonas
//! térmicas ACPI (habitual en sobremesa AMD), WMI/PDH devuelven `None`; entonces se usa el
//! archivo del helper. `CpuPower` y `Fps` siguen sin fuente fiable.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use dux_core::logging;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, COLE_DEFAULT_PRINCIPAL, CoCreateInstance,
    CoInitializeEx, CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_DEFAULT,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NAME};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4, VT_UI4, VariantClear, VariantInit};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemContext, IWbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE, WbemLocator,
};
use windows::core::{BSTR, IUnknown, w};

use crate::calc::{hottest_celsius, tenths_kelvin_to_celsius};

/// Intervalo de refresco del hilo WMI.
const WMI_POLL_MS: u32 = 3000;
/// Espera entre comprobaciones de parada mientras el hilo duerme.
const WMI_SLICE_MS: u32 = 200;
const WMI_TICKS: u32 = WMI_POLL_MS / WMI_SLICE_MS;
/// Sentinela de "sin dato" en el atómico (centésimas de °C).
const NO_VALUE: i32 = i32::MIN;

/// Nombre del archivo que el helper publica dentro de `<datos>\data`.
pub(crate) const HELPER_TEMP_FILE: &str = "cpu_temp.txt";
/// Antigüedad máxima del archivo del helper: más viejo significa que el helper ya no escribe.
const HELPER_MAX_AGE: Duration = Duration::from_secs(10);
/// Rango plausible de temperatura de CPU en °C (descarta 0 de sensores sin driver, etc.).
const HELPER_MIN_C: f32 = -40.0;
const HELPER_MAX_C: f32 = 150.0;

/// Ruta del archivo de temperatura del helper (`<data_dir>/cpu_temp.txt`).
pub(crate) fn helper_temp_path() -> PathBuf {
    dux_core::paths::Paths::from_env()
        .data_dir()
        .join(HELPER_TEMP_FILE)
}

/// Interpreta el contenido del archivo del helper (`"64.9\n"`; admite coma decimal) y
/// descarta valores no finitos o fuera de rango plausible.
pub(crate) fn parse_helper_celsius(text: &str) -> Option<f32> {
    let line = text.lines().next()?.trim();
    let celsius = line.replace(',', ".").parse::<f32>().ok()?;
    plausible_helper_celsius(celsius)
}

fn plausible_helper_celsius(celsius: f32) -> Option<f32> {
    (celsius.is_finite() && (HELPER_MIN_C..=HELPER_MAX_C).contains(&celsius)).then_some(celsius)
}

/// Temperatura del helper si el archivo es fresco (modificado hace <= 10 s) y plausible.
pub(crate) fn read_helper_celsius_at(path: &Path, now: SystemTime) -> Option<f32> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    // Un mtime posterior a `now` (desajuste de reloj) se trata como recién escrito.
    let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
    if age > HELPER_MAX_AGE {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    parse_helper_celsius(&text)
}

/// Última temperatura publicada por el helper elevado, o `None` si no está activo.
pub(crate) fn read_helper_celsius() -> Option<f32> {
    read_helper_celsius_at(&helper_temp_path(), SystemTime::now())
}

fn encode_celsius(celsius: f32) -> i32 {
    (celsius * 100.0).round() as i32
}

fn decode_celsius(raw: i32) -> Option<f32> {
    (raw != NO_VALUE).then(|| raw as f32 / 100.0)
}

/// Fuente WMI en hilo aparte. Al soltarse detiene y une el hilo (la espera se trocea en
/// porciones de 200 ms para no retrasar el cierre).
pub(crate) struct ThermalWmi {
    celsius_hundredths: Arc<AtomicI32>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl ThermalWmi {
    pub(crate) fn start() -> Self {
        let celsius_hundredths = Arc::new(AtomicI32::new(NO_VALUE));
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::clone(&celsius_hundredths);
        let flag = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("dux-thermal".to_string())
            .spawn(move || wmi_worker(&state, &flag))
            .map_err(|error| {
                logging::warn(&format!(
                    "sensores: no se pudo lanzar el hilo de temperatura WMI: {error}"
                ));
                error
            })
            .ok();
        Self {
            celsius_hundredths,
            stop,
            worker,
        }
    }

    /// Última temperatura WMI válida en °C, sin bloquear.
    pub(crate) fn celsius(&self) -> Option<f32> {
        decode_celsius(self.celsius_hundredths.load(Ordering::Relaxed))
    }
}

impl Drop for ThermalWmi {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Inicializa COM en el hilo y lo libera al salir.
struct ComScope;

impl ComScope {
    fn init() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        hr.is_ok().then_some(Self)
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn wmi_worker(state: &AtomicI32, stop: &AtomicBool) {
    let Some(_com) = ComScope::init() else {
        logging::warn("sensores: CoInitializeEx fallo en el hilo de temperatura WMI");
        return;
    };
    loop {
        // Sin muestras recientes no se consulta WMI (la isla en reposo no gasta nada).
        while !crate::activity::recent() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(crate::activity::IDLE_POLL);
        }
        match query_thermal_zone_tenths() {
            Ok(readings) => {
                let celsius =
                    hottest_celsius(readings.into_iter().filter_map(tenths_kelvin_to_celsius));
                let Some(celsius) = celsius else {
                    // Sin zonas ACPI o sin valores válidos: no se insiste más.
                    logging::info(
                        "sensores: WMI MSAcpi_ThermalZoneTemperature no expone zonas validas; temperatura de CPU en N/D",
                    );
                    return;
                };
                state.store(encode_celsius(celsius), Ordering::Relaxed);
            }
            Err(error) => {
                logging::info(&format!(
                    "sensores: consulta WMI de temperatura fallo ({error}); temperatura de CPU en N/D"
                ));
                return;
            }
        }
        for _ in 0..WMI_TICKS {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_millis(u64::from(WMI_SLICE_MS)));
        }
    }
}

/// Consulta las zonas térmicas ACPI por WMI y devuelve `CurrentTemperature` en décimas de K.
fn query_thermal_zone_tenths() -> Result<Vec<u32>, String> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
                .map_err(|error| format!("CoCreateInstance(WbemLocator): {error}"))?;
        let services = locator
            .ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None::<&IWbemContext>,
            )
            .map_err(|error| format!("ConnectServer(ROOT\\WMI): {error}"))?;
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NAME,
            COLE_DEFAULT_PRINCIPAL,
            RPC_C_AUTHN_LEVEL_DEFAULT,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .map_err(|error| format!("CoSetProxyBlanket: {error}"))?;
        let enumerator = services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None::<&IWbemContext>,
            )
            .map_err(|error| format!("ExecQuery: {error}"))?;
        let mut readings = Vec::new();
        loop {
            let mut objects: [Option<IWbemClassObject>; 1] = [None];
            let mut returned = 0u32;
            let _ = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
            if returned == 0 {
                break;
            }
            let Some(object) = objects[0].take() else {
                break;
            };
            if let Some(tenths) = read_current_temperature(&object) {
                readings.push(tenths);
            }
        }
        Ok(readings)
    }
}

/// Lee `CurrentTemperature` de una instancia WMI (puede llegar como I4, UI4 o texto).
unsafe fn read_current_temperature(object: &IWbemClassObject) -> Option<u32> {
    let mut value = unsafe { VariantInit() };
    let status = unsafe { object.Get(w!("CurrentTemperature"), 0, &mut value, None, None) };
    if status.is_err() {
        return None;
    }
    let tenths = unsafe { variant_to_tenths(&value) };
    let _ = unsafe { VariantClear(&mut value as *mut VARIANT) };
    tenths
}

/// Interpreta el VARIANT devuelto por WMI como entero sin signo (décimas de Kelvin).
unsafe fn variant_to_tenths(value: &VARIANT) -> Option<u32> {
    let inner = unsafe { &value.Anonymous.Anonymous };
    if inner.vt == VT_I4 {
        let raw = unsafe { inner.Anonymous.lVal };
        u32::try_from(raw).ok()
    } else if inner.vt == VT_UI4 {
        Some(unsafe { inner.Anonymous.ulVal })
    } else if inner.vt == VT_BSTR {
        let text = unsafe { inner.Anonymous.bstrVal.display().to_string() };
        text.trim().parse::<u32>().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;
    use std::time::UNIX_EPOCH;

    fn archivo_temporal(
        nombre: &str,
        contenido: &str,
        modificado: SystemTime,
    ) -> (PathBuf, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "dux-sensors-thermal-{nombre}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(HELPER_TEMP_FILE);
        fs::write(&path, contenido).unwrap();
        let archivo = fs::OpenOptions::new().write(true).open(&path).unwrap();
        archivo
            .set_times(FileTimes::new().set_modified(modificado))
            .unwrap();
        (dir, path)
    }

    #[test]
    fn parsea_y_valida_el_archivo_del_helper() {
        assert_eq!(parse_helper_celsius("64.9\n"), Some(64.9));
        assert_eq!(parse_helper_celsius(" 65 \r\n"), Some(65.0));
        assert_eq!(parse_helper_celsius("64,5\n"), Some(64.5));
        assert_eq!(parse_helper_celsius("-12.5"), Some(-12.5));
        assert_eq!(parse_helper_celsius("64.9\nsegunda linea"), Some(64.9));
        // Límites plausibles incluidos.
        assert_eq!(parse_helper_celsius("-40"), Some(-40.0));
        assert_eq!(parse_helper_celsius("150"), Some(150.0));
        // Fuera de rango, no numéricos o no finitos.
        assert_eq!(parse_helper_celsius("-40.1"), None);
        assert_eq!(parse_helper_celsius("150.1"), None);
        assert_eq!(parse_helper_celsius(""), None);
        assert_eq!(parse_helper_celsius("  \n"), None);
        assert_eq!(parse_helper_celsius("64.9 C"), None);
        assert_eq!(parse_helper_celsius("NaN"), None);
        assert_eq!(parse_helper_celsius("inf"), None);
        assert_eq!(parse_helper_celsius("-inf"), None);
        assert_eq!(parse_helper_celsius("0x41"), None);
    }

    #[test]
    fn acepta_solo_archivos_frescos_por_mtime() {
        let ahora = SystemTime::now();
        let (dir_fresco, fresco) =
            archivo_temporal("fresco", "58.2\n", ahora - Duration::from_secs(9));
        assert_eq!(read_helper_celsius_at(&fresco, ahora), Some(58.2));
        // Justo en el límite de 10 s todavía vale.
        let (dir_limite, limite) = archivo_temporal("limite", "61.0\n", ahora - HELPER_MAX_AGE);
        assert_eq!(read_helper_celsius_at(&limite, ahora), Some(61.0));
        // Más viejo que 10 s: el helper se considera muerto.
        let (dir_viejo, viejo) = archivo_temporal(
            "viejo",
            "70.0\n",
            ahora - HELPER_MAX_AGE - Duration::from_millis(1),
        );
        assert_eq!(read_helper_celsius_at(&viejo, ahora), None);
        // Un mtime en el futuro (reloj desajustado) se considera fresco.
        let (dir_futuro, futuro) =
            archivo_temporal("futuro", "47.5\n", ahora + Duration::from_secs(60));
        assert_eq!(read_helper_celsius_at(&futuro, ahora), Some(47.5));
        // Contenido inválido o vacío aunque sea fresco.
        let (dir_invalido, invalido) = archivo_temporal("invalido", "200\n", ahora);
        assert_eq!(read_helper_celsius_at(&invalido, ahora), None);
        let (dir_vacio, vacio) = archivo_temporal("vacio", "", ahora);
        assert_eq!(read_helper_celsius_at(&vacio, ahora), None);
        // Archivo inexistente o directorio.
        let ausente = dir_fresco.join("no_existe.txt");
        assert_eq!(read_helper_celsius_at(&ausente, ahora), None);
        assert_eq!(read_helper_celsius_at(&dir_fresco, ahora), None);

        let _ = fs::remove_dir_all(&dir_fresco);
        let _ = fs::remove_dir_all(&dir_limite);
        let _ = fs::remove_dir_all(&dir_viejo);
        let _ = fs::remove_dir_all(&dir_futuro);
        let _ = fs::remove_dir_all(&dir_invalido);
        let _ = fs::remove_dir_all(&dir_vacio);
    }

    #[test]
    fn cache_codifica_y_decodifica_centesimas() {
        assert_eq!(decode_celsius(NO_VALUE), None);
        let encoded = encode_celsius(64.35);
        assert_eq!(encoded, 6435);
        let decoded = decode_celsius(encoded).unwrap();
        assert!((decoded - 64.35).abs() < 0.001);
        assert_eq!(decode_celsius(encode_celsius(0.0)), Some(0.0));
    }

    #[test]
    fn variante_vacia_no_da_valor() {
        let value = unsafe { VariantInit() };
        assert_eq!(unsafe { variant_to_tenths(&value) }, None);
    }

    /// Sonda manual: `cargo test -p dux-sensors sonda_wmi -- --ignored --nocapture`.
    #[test]
    #[ignore = "consulta WMI real; solo diagnostico manual"]
    fn sonda_wmi_real() {
        let _com = ComScope::init();
        let result = query_thermal_zone_tenths();
        println!("WMI MSAcpi_ThermalZoneTemperature: {result:?}");
    }
}

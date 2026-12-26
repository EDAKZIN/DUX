//! Ping del programa en primer plano a partir del RTT de sus conexiones TCP.
//!
//! Windows no expone el ping de un juego por UDP (y no se usan drivers, ETW ni captura
//! de paquetes). Lo maximo general sin administrador es leer el RTT que el kernel TCP
//! mide por conexion con `GetPerTcpConnectionEStats`/`GetPerTcp6ConnectionEStats`:
//!
//! - `TcpConnectionEstatsPath` (`TCP_ESTATS_PATH_ROD_v0`): `SumRtt` va en **milisegundos**
//!   (suma de `CountRtt` muestras). Solo es valido si el `RW` devuelto trae
//!   `EnableCollection = 1`; si no, hay que habilitarlo con `SetPerTcpConnectionEStats`
//!   (requiere administrador).
//! - `TcpConnectionEstatsFineRtt` (`TCP_ESTATS_FINE_RTT_ROD_v0`): `SumRtt` es el RTT
//!   suavizado en **microsegundos** (sin contador de muestras; pesa como una muestra).
//!
//! La metrica de DUX vale 0.0 ms por defecto y solo muestra un RTT cuando la ventana en
//! primer plano es un programa normal (no shell, escritorio ni navegadores) con conexiones
//! TCP establecidas a destinos remotos cuyas estadisticas esten disponibles. Sin permiso
//! de escritura (`ERROR_ACCESS_DENIED` en `Set...`) se deja de intentar habilitar durante
//! 60 s para no repetir llamadas.

use std::mem::{offset_of, size_of};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetPerTcp6ConnectionEStats, GetPerTcpConnectionEStats, MIB_TCP_STATE,
    MIB_TCP_STATE_ESTAB, MIB_TCP6ROW, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
    MIB_TCPROW_LH, MIB_TCPROW_LH_0, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
    SetPerTcp6ConnectionEStats, SetPerTcpConnectionEStats, TCP_ESTATS_FINE_RTT_ROD_v0,
    TCP_ESTATS_PATH_ROD_v0, TCP_ESTATS_TYPE, TCP_TABLE_OWNER_PID_ALL, TcpConnectionEstatsFineRtt,
    TcpConnectionEstatsPath,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, IN6_ADDR, IN6_ADDR_0};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PWSTR;

/// Procesos que no cuentan como "programa normal": shell/escritorio, UWP generico,
/// administrador de tareas, el propio DUX y navegadores conocidos (el RTT de una pestana
/// no es el ping de un juego).
const EXCLUDED_PROCESSES: &[&str] = &[
    "explorer",
    "dwm",
    "shellexperiencehost",
    "searchhost",
    "startmenuexperiencehost",
    "lockapp",
    "applicationframehost",
    "taskmgr",
    "dux",
    "chrome",
    "msedge",
    "firefox",
    "opera",
    "brave",
    "vivaldi",
    "iexplore",
    "arc",
    "zen",
];

/// Tiempo que se evita reintentar una llamada denegada por permisos.
const DENIED_CACHE: Duration = Duration::from_secs(60);
/// Buffer para la ruta del ejecutable en `QueryFullProcessImageNameW`.
const IMAGE_NAME_LEN: usize = 1024;

/// Muestra de RTT de una conexion: suma de los RTT en milisegundos y numero de muestras.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RttSample {
    sum_ms: f64,
    count: u64,
}

#[derive(Clone, Copy)]
enum Denial {
    Set,
    Get,
}

#[derive(Default)]
struct DeniedCache {
    set_until: Option<Instant>,
    get_until: Option<Instant>,
}

static DENIED: Mutex<DeniedCache> = Mutex::new(DeniedCache {
    set_until: None,
    get_until: None,
});

/// Fila de conexion ya lista para `GetPerTcpConnectionEStats` (IPv4 o IPv6).
#[derive(Clone, Copy)]
enum EstatsRow {
    V4(MIB_TCPROW_LH),
    V6(MIB_TCP6ROW),
}

impl EstatsRow {
    /// Lee `RW` (para `EnableCollection`) y `ROD` de la conexion; devuelve el codigo de error.
    unsafe fn get(&self, kind: TCP_ESTATS_TYPE, rw: &mut [u8], rod: &mut [u8]) -> u32 {
        unsafe {
            match self {
                EstatsRow::V4(row) => {
                    GetPerTcpConnectionEStats(row, kind, Some(rw), 0, None, 0, Some(rod), 0)
                }
                EstatsRow::V6(row) => {
                    GetPerTcp6ConnectionEStats(row, kind, Some(rw), 0, None, 0, Some(rod), 0)
                }
            }
        }
    }

    unsafe fn set_enable(&self, kind: TCP_ESTATS_TYPE) -> u32 {
        // `EnableCollection = TRUE` (1) para el RW de Path y de FineRtt.
        let rw = [1u8];
        unsafe {
            match self {
                EstatsRow::V4(row) => SetPerTcpConnectionEStats(row, kind, &rw, 0, 0),
                EstatsRow::V6(row) => SetPerTcp6ConnectionEStats(row, kind, &rw, 0, 0),
            }
        }
    }
}

fn denied_recent(until: Option<Instant>, now: Instant) -> bool {
    until.is_some_and(|deadline| now < deadline)
}

fn lock_denied() -> MutexGuard<'static, DeniedCache> {
    DENIED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn denial_recent(kind: Denial, now: Instant) -> bool {
    let cache = lock_denied();
    let until = match kind {
        Denial::Set => cache.set_until,
        Denial::Get => cache.get_until,
    };
    denied_recent(until, now)
}

fn note_denied(kind: Denial) {
    let mut cache = lock_denied();
    let deadline = Some(Instant::now() + DENIED_CACHE);
    match kind {
        Denial::Set => cache.set_until = deadline,
        Denial::Get => cache.get_until = deadline,
    }
}

fn bytes_of_mut<T>(value: &mut T) -> &mut [u8] {
    // La estructura viva garantiza alineacion y tamano para rellenarla desde la API.
    unsafe { std::slice::from_raw_parts_mut((value as *mut T).cast::<u8>(), size_of::<T>()) }
}

/// Normaliza un nombre o ruta de ejecutable: solo el nombre base, en minusculas y sin `.exe`.
fn normalize_process_name(name: &str) -> String {
    let base = name
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_string()
}

/// `true` si el proceso no debe mostrar su RTT como ping (shell, escritorio, navegador...).
fn is_excluded_process(name: &str) -> bool {
    let normalized = normalize_process_name(name);
    normalized.is_empty() || EXCLUDED_PROCESSES.contains(&normalized.as_str())
}

/// Destino IPv4 valido para medir: ni nulo, ni difusion, ni loopback, ni multicast, ni local.
fn is_usable_remote_v4(local: [u8; 4], remote: [u8; 4]) -> bool {
    let [first, ..] = remote;
    remote != local
        && remote != [0, 0, 0, 0]
        && remote != [255, 255, 255, 255]
        && first != 127
        && first & 0xF0 != 0xE0
}

/// Destino IPv6 valido para medir: ni nulo, ni `::1`, ni multicast, ni igual al local.
fn is_usable_remote_v6(local: [u8; 16], remote: [u8; 16]) -> bool {
    remote != local
        && remote != [0u8; 16]
        && remote != [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        && remote[0] != 0xFF
}

/// Convierte un RTT medio en ms a decimas; un valor > 0 pero menor que 0,1 da 0,1.
fn round_ping_ms(mean_ms: f64) -> f32 {
    if !mean_ms.is_finite() || mean_ms <= 0.0 {
        return 0.0;
    }
    let rounded = ((mean_ms * 10.0).round() / 10.0) as f32;
    if rounded < 0.1 { 0.1 } else { rounded }
}

/// Muestra de `TcpConnectionEstatsPath`: `SumRtt` ya viene en milisegundos.
fn path_sample(sum_rtt_ms: u32, count_rtt: u32) -> Option<RttSample> {
    (count_rtt > 0 && sum_rtt_ms > 0).then_some(RttSample {
        sum_ms: f64::from(sum_rtt_ms),
        count: u64::from(count_rtt),
    })
}

/// Muestra de `TcpConnectionEstatsFineRtt`: `SumRtt` es el RTT suavizado en microsegundos.
fn fine_rtt_sample(sum_rtt_us: u32) -> Option<RttSample> {
    (sum_rtt_us > 0).then_some(RttSample {
        sum_ms: f64::from(sum_rtt_us) / 1000.0,
        count: 1,
    })
}

/// Media ponderada (por numero de muestras) de todas las conexiones con RTT.
fn combine_samples(samples: &[RttSample]) -> Option<f32> {
    let (sum_ms, count) = samples.iter().fold((0.0f64, 0u64), |(sum, count), sample| {
        (sum + sample.sum_ms, count + sample.count)
    });
    if count == 0 || sum_ms <= 0.0 {
        return None;
    }
    Some(round_ping_ms(sum_ms / count as f64))
}

/// Pide la tabla TCP con PID (`TCP_TABLE_OWNER_PID_ALL`) para la familia `af`.
/// Devuelve el buffer alineado a 8 bytes y los bytes utilizados.
fn tcp_table(af: u32) -> Option<(Vec<u64>, usize)> {
    let mut size = 0u32;
    let first =
        unsafe { GetExtendedTcpTable(None, &mut size, false, af, TCP_TABLE_OWNER_PID_ALL, 0) };
    if first != ERROR_INSUFFICIENT_BUFFER.0 && first != 0 {
        return None;
    }
    if size == 0 {
        return None;
    }
    for _ in 0..3 {
        let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
        let mut current = size;
        let status = unsafe {
            GetExtendedTcpTable(
                Some(buffer.as_mut_ptr().cast()),
                &mut current,
                false,
                af,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER.0 {
            size = current;
            continue;
        }
        if status != 0 {
            return None;
        }
        let used = (current as usize).min(buffer.len() * size_of::<u64>());
        return Some((buffer, used));
    }
    None
}

/// Recorre las filas IPv4 en estado ESTABLISHED del proceso `pid`.
fn for_each_tcp4(pid: u32, mut visit: impl FnMut(MIB_TCPROW_OWNER_PID)) {
    let Some((buffer, used)) = tcp_table(u32::from(AF_INET.0)) else {
        return;
    };
    if used < size_of::<u32>() {
        return;
    }
    let base = buffer.as_ptr().cast::<u8>();
    let count = unsafe { base.cast::<u32>().read_unaligned() } as usize;
    let offset = offset_of!(MIB_TCPTABLE_OWNER_PID, table);
    let row_size = size_of::<MIB_TCPROW_OWNER_PID>();
    let capacity = used.saturating_sub(offset) / row_size;
    for index in 0..count.min(capacity) {
        let row = unsafe {
            base.add(offset + index * row_size)
                .cast::<MIB_TCPROW_OWNER_PID>()
                .read_unaligned()
        };
        if row.dwOwningPid != pid || row.dwState != MIB_TCP_STATE_ESTAB.0 as u32 {
            continue;
        }
        visit(row);
    }
}

/// Recorre las filas IPv6 en estado ESTABLISHED del proceso `pid`.
fn for_each_tcp6(pid: u32, mut visit: impl FnMut(MIB_TCP6ROW_OWNER_PID)) {
    let Some((buffer, used)) = tcp_table(u32::from(AF_INET6.0)) else {
        return;
    };
    if used < size_of::<u32>() {
        return;
    }
    let base = buffer.as_ptr().cast::<u8>();
    let count = unsafe { base.cast::<u32>().read_unaligned() } as usize;
    let offset = offset_of!(MIB_TCP6TABLE_OWNER_PID, table);
    let row_size = size_of::<MIB_TCP6ROW_OWNER_PID>();
    let capacity = used.saturating_sub(offset) / row_size;
    for index in 0..count.min(capacity) {
        let row = unsafe {
            base.add(offset + index * row_size)
                .cast::<MIB_TCP6ROW_OWNER_PID>()
                .read_unaligned()
        };
        if row.dwOwningPid != pid || row.dwState != MIB_TCP_STATE_ESTAB.0 as u32 {
            continue;
        }
        visit(row);
    }
}

unsafe fn get_path(row: &EstatsRow) -> Result<(bool, TCP_ESTATS_PATH_ROD_v0), u32> {
    let mut rod = TCP_ESTATS_PATH_ROD_v0::default();
    let mut rw = [0u8; 1];
    let status = unsafe { row.get(TcpConnectionEstatsPath, &mut rw, bytes_of_mut(&mut rod)) };
    if status != 0 {
        return Err(status);
    }
    Ok((rw[0] != 0, rod))
}

unsafe fn get_fine_rtt(row: &EstatsRow) -> Result<(bool, TCP_ESTATS_FINE_RTT_ROD_v0), u32> {
    let mut rod = TCP_ESTATS_FINE_RTT_ROD_v0::default();
    let mut rw = [0u8; 1];
    let status = unsafe { row.get(TcpConnectionEstatsFineRtt, &mut rw, bytes_of_mut(&mut rod)) };
    if status != 0 {
        return Err(status);
    }
    Ok((rw[0] != 0, rod))
}

/// Habilita la recoleccion una vez (si no consta denegada) y reintenta la lectura de Path.
unsafe fn enable_and_read_path(row: &EstatsRow) -> Option<RttSample> {
    if denial_recent(Denial::Set, Instant::now()) {
        return None;
    }
    let status = unsafe { row.set_enable(TcpConnectionEstatsPath) };
    if status == 0 {
        if let Ok((true, rod)) = unsafe { get_path(row) } {
            return path_sample(rod.SumRtt, rod.CountRtt);
        }
    } else if status == ERROR_ACCESS_DENIED.0 {
        note_denied(Denial::Set);
    }
    None
}

unsafe fn read_path(row: &EstatsRow) -> Option<RttSample> {
    match unsafe { get_path(row) } {
        Ok((true, rod)) => path_sample(rod.SumRtt, rod.CountRtt),
        Ok((false, _)) => unsafe { enable_and_read_path(row) },
        Err(status) if status == ERROR_ACCESS_DENIED.0 => {
            note_denied(Denial::Get);
            None
        }
        Err(_) => None,
    }
}

unsafe fn enable_and_read_fine_rtt(row: &EstatsRow) -> Option<RttSample> {
    if denial_recent(Denial::Set, Instant::now()) {
        return None;
    }
    let status = unsafe { row.set_enable(TcpConnectionEstatsFineRtt) };
    if status == 0 {
        if let Ok((true, rod)) = unsafe { get_fine_rtt(row) } {
            return fine_rtt_sample(rod.SumRtt);
        }
    } else if status == ERROR_ACCESS_DENIED.0 {
        note_denied(Denial::Set);
    }
    None
}

unsafe fn read_fine_rtt(row: &EstatsRow) -> Option<RttSample> {
    match unsafe { get_fine_rtt(row) } {
        Ok((true, rod)) => fine_rtt_sample(rod.SumRtt),
        Ok((false, _)) => unsafe { enable_and_read_fine_rtt(row) },
        Err(status) if status == ERROR_ACCESS_DENIED.0 => {
            note_denied(Denial::Get);
            None
        }
        Err(_) => None,
    }
}

/// RTT de una conexion: primero Path (suma/contador en ms) y, si no esta habilitado, FineRtt.
unsafe fn connection_sample(row: &EstatsRow) -> Option<RttSample> {
    if denial_recent(Denial::Get, Instant::now()) {
        return None;
    }
    if let Some(sample) = unsafe { read_path(row) } {
        return Some(sample);
    }
    unsafe { read_fine_rtt(row) }
}

/// RTT medio en milisegundos de las conexiones TCP establecidas del proceso `pid`.
///
/// Enumeracion IPv4 e IPv6 (solo estado ESTABLISHED, PID pedido, destino remoto no nulo,
/// no loopback, no multicast y distinto al local). Media ponderada por `CountRtt` (FineRtt
/// pesa como una muestra), redondeada a 0,1 ms. `None` si no hay ninguna conexion con RTT.
pub fn rtt_for_pid(pid: u32) -> Option<f32> {
    if pid == 0 || denial_recent(Denial::Get, Instant::now()) {
        return None;
    }
    let mut samples = Vec::new();
    for_each_tcp4(pid, |row| {
        if !is_usable_remote_v4(
            row.dwLocalAddr.to_ne_bytes(),
            row.dwRemoteAddr.to_ne_bytes(),
        ) {
            return;
        }
        let stats_row = EstatsRow::V4(MIB_TCPROW_LH {
            Anonymous: MIB_TCPROW_LH_0 {
                dwState: row.dwState,
            },
            dwLocalAddr: row.dwLocalAddr,
            dwLocalPort: row.dwLocalPort,
            dwRemoteAddr: row.dwRemoteAddr,
            dwRemotePort: row.dwRemotePort,
        });
        if let Some(sample) = unsafe { connection_sample(&stats_row) } {
            samples.push(sample);
        }
    });
    for_each_tcp6(pid, |row| {
        if !is_usable_remote_v6(row.ucLocalAddr, row.ucRemoteAddr) {
            return;
        }
        let stats_row = EstatsRow::V6(MIB_TCP6ROW {
            State: MIB_TCP_STATE(row.dwState as i32),
            LocalAddr: IN6_ADDR {
                u: IN6_ADDR_0 {
                    Byte: row.ucLocalAddr,
                },
            },
            dwLocalScopeId: row.dwLocalScopeId,
            dwLocalPort: row.dwLocalPort,
            RemoteAddr: IN6_ADDR {
                u: IN6_ADDR_0 {
                    Byte: row.ucRemoteAddr,
                },
            },
            dwRemoteScopeId: row.dwRemoteScopeId,
            dwRemotePort: row.dwRemotePort,
        });
        if let Some(sample) = unsafe { connection_sample(&stats_row) } {
            samples.push(sample);
        }
    });
    combine_samples(&samples)
}

fn foreground_pid() -> Option<u32> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// Ruta completa del ejecutable del proceso (`None` si no se puede consultar).
fn process_image_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; IMAGE_NAME_LEN];
    let mut length = buffer.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(handle) };
    result.ok()?;
    let length = (length as usize).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// Ping en ms del programa en primer plano: 0.0 si no hay ventana activa, si es de DUX,
/// si es un proceso excluido (shell, escritorio, navegador...) o si no expone RTT TCP.
pub fn foreground_ping_ms() -> f32 {
    let Some(pid) = foreground_pid() else {
        return 0.0;
    };
    if pid == unsafe { GetCurrentProcessId() } {
        return 0.0;
    }
    let Some(image) = process_image_name(pid) else {
        return 0.0;
    };
    if is_excluded_process(&image) {
        return 0.0;
    }
    rtt_for_pid(pid)
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

#[cfg(test)]
#[path = "../tests/unit/ping_tests.rs"]
mod tests;

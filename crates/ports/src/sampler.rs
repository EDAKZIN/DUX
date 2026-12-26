//! Enumeración de puertos TCP en escucha y endpoints UDP (IPv4/IPv6) con su proceso,
//! y terminación de procesos.

use std::collections::HashMap;
use std::mem::size_of;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

/// Nombre que se guarda cuando no se pudo resolver el ejecutable del proceso.
pub const UNKNOWN_PROCESS: &str = "—";

/// Protocolo del puerto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    Tcp,
    Udp,
}

impl Protocol {
    /// Etiqueta corta del protocolo (`"TCP"` / `"UDP"`).
    pub const fn label(self) -> &'static str {
        match self {
            Protocol::Tcp => "TCP",
            Protocol::Udp => "UDP",
        }
    }
}

/// Familia de direcciones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    V4,
    V6,
}

impl Family {
    /// Etiqueta de la familia (`"IPv4"` / `"IPv6"`).
    pub const fn label(self) -> &'static str {
        match self {
            Family::V4 => "IPv4",
            Family::V6 => "IPv6",
        }
    }
}

/// Puerto TCP en escucha o endpoint UDP con el proceso que lo usa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortEntry {
    pub protocol: Protocol,
    pub family: Family,
    /// Dirección local ya formateada: `"0.0.0.0"`, `"127.0.0.1"` o `"[::]"`.
    pub address: String,
    pub port: u16,
    pub pid: u32,
    /// Nombre del ejecutable sin ruta, o [`UNKNOWN_PROCESS`] si no se pudo leer.
    pub process: String,
    /// Ruta del ejecutable para extraer su icono; `None` si no se pudo leer.
    pub path: Option<PathBuf>,
}

impl PortEntry {
    /// `dirección:puerto` tal como se muestra en la columna Dirección.
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.address, self.port)
    }
}

fn raw_entry(
    protocol: Protocol,
    family: Family,
    address: String,
    port: u16,
    pid: u32,
) -> PortEntry {
    PortEntry {
        protocol,
        family,
        address,
        port,
        pid,
        process: String::new(),
        path: None,
    }
}

/// Formatea `dwLocalAddr` de una fila IPv4. El campo llega en orden de red y en memoria
/// (x86) ya contiene los octetos de la dirección.
pub fn format_ipv4(raw: u32) -> String {
    Ipv4Addr::from(raw.to_ne_bytes()).to_string()
}

/// Formatea una dirección IPv6 local entre corchetes; añade `%scope` si el ámbito no es 0.
pub fn format_ipv6(bytes: [u8; 16], scope_id: u32) -> String {
    let addr = Ipv6Addr::from(bytes);
    if scope_id == 0 {
        format!("[{addr}]")
    } else {
        format!("[{addr}%{scope_id}]")
    }
}

/// Convierte `dwLocalPort` (últimos 16 bits en orden de red) al puerto del sistema.
pub fn decode_port(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

/// Número de filas del encabezado de una tabla `MIB_*TABLE_OWNER_PID`.
fn table_count(bytes: &[u8]) -> Option<usize> {
    let head = bytes.get(0..4)?;
    Some(u32::from_ne_bytes([head[0], head[1], head[2], head[3]]) as usize)
}

/// Recorta `bytes` a la fila `index` de tamaño `row_size` que empieza tras el contador.
fn row_bytes(bytes: &[u8], index: usize, row_size: usize) -> Option<&[u8]> {
    let start = 4usize.checked_add(index.checked_mul(row_size)?)?;
    let end = start.checked_add(row_size)?;
    bytes.get(start..end)
}

fn parse_tcp_table(bytes: &[u8], family: Family) -> Vec<PortEntry> {
    let Some(count) = table_count(bytes) else {
        return Vec::new();
    };
    let row_size = match family {
        Family::V4 => size_of::<MIB_TCPROW_OWNER_PID>(),
        Family::V6 => size_of::<MIB_TCP6ROW_OWNER_PID>(),
    };
    let mut entries = Vec::new();
    for index in 0..count {
        let Some(raw) = row_bytes(bytes, index, row_size) else {
            break;
        };
        match family {
            Family::V4 => {
                // SAFETY: `raw` mide exactamente lo que ocupa la fila y se lee sin alinear.
                let row: MIB_TCPROW_OWNER_PID =
                    unsafe { std::ptr::read_unaligned(raw.as_ptr().cast()) };
                entries.push(raw_entry(
                    Protocol::Tcp,
                    Family::V4,
                    format_ipv4(row.dwLocalAddr),
                    decode_port(row.dwLocalPort),
                    row.dwOwningPid,
                ));
            }
            Family::V6 => {
                // SAFETY: `raw` mide exactamente lo que ocupa la fila y se lee sin alinear.
                let row: MIB_TCP6ROW_OWNER_PID =
                    unsafe { std::ptr::read_unaligned(raw.as_ptr().cast()) };
                entries.push(raw_entry(
                    Protocol::Tcp,
                    Family::V6,
                    format_ipv6(row.ucLocalAddr, row.dwLocalScopeId),
                    decode_port(row.dwLocalPort),
                    row.dwOwningPid,
                ));
            }
        }
    }
    entries
}

fn parse_udp_table(bytes: &[u8], family: Family) -> Vec<PortEntry> {
    let Some(count) = table_count(bytes) else {
        return Vec::new();
    };
    let row_size = match family {
        Family::V4 => size_of::<MIB_UDPROW_OWNER_PID>(),
        Family::V6 => size_of::<MIB_UDP6ROW_OWNER_PID>(),
    };
    let mut entries = Vec::new();
    for index in 0..count {
        let Some(raw) = row_bytes(bytes, index, row_size) else {
            break;
        };
        match family {
            Family::V4 => {
                // SAFETY: `raw` mide exactamente lo que ocupa la fila y se lee sin alinear.
                let row: MIB_UDPROW_OWNER_PID =
                    unsafe { std::ptr::read_unaligned(raw.as_ptr().cast()) };
                entries.push(raw_entry(
                    Protocol::Udp,
                    Family::V4,
                    format_ipv4(row.dwLocalAddr),
                    decode_port(row.dwLocalPort),
                    row.dwOwningPid,
                ));
            }
            Family::V6 => {
                // SAFETY: `raw` mide exactamente lo que ocupa la fila y se lee sin alinear.
                let row: MIB_UDP6ROW_OWNER_PID =
                    unsafe { std::ptr::read_unaligned(raw.as_ptr().cast()) };
                entries.push(raw_entry(
                    Protocol::Udp,
                    Family::V6,
                    format_ipv6(row.ucLocalAddr, row.dwLocalScopeId),
                    decode_port(row.dwLocalPort),
                    row.dwOwningPid,
                ));
            }
        }
    }
    entries
}

/// Pide a `iphlpapi` una tabla (`GetExtendedTcpTable` o `GetExtendedUdpTable`) y devuelve
/// sus bytes; `None` si la API falla o no hay entradas.
fn extended_table(family: u32, tcp: bool) -> Option<Vec<u8>> {
    let mut size: u32 = 0;
    // SAFETY: con búfer nulo la API solo escribe el tamaño necesario en `size`.
    let first = unsafe {
        if tcp {
            GetExtendedTcpTable(
                None,
                &mut size,
                false,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        } else {
            GetExtendedUdpTable(None, &mut size, false, family, UDP_TABLE_OWNER_PID, 0)
        }
    };
    if first != ERROR_INSUFFICIENT_BUFFER.0 || size == 0 {
        return None;
    }
    for _ in 0..2 {
        // El búfer va en palabras de 64 bits para cumplir la alineación que espera la API.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let mut len = size;
        // SAFETY: el búfer tiene al menos `size` bytes y está alineado a 8 bytes.
        let result = unsafe {
            let ptr = Some(buffer.as_mut_ptr().cast());
            if tcp {
                GetExtendedTcpTable(
                    ptr,
                    &mut len,
                    false,
                    family,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            } else {
                GetExtendedUdpTable(ptr, &mut len, false, family, UDP_TABLE_OWNER_PID, 0)
            }
        };
        if result == ERROR_SUCCESS.0 {
            let used = (len as usize).min(buffer.len() * size_of::<u64>());
            // SAFETY: la API escribió los primeros `used` bytes del búfer.
            let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), used) };
            return Some(bytes.to_vec());
        }
        if result == ERROR_INSUFFICIENT_BUFFER.0 && len > size {
            size = len;
            continue;
        }
        return None;
    }
    None
}

/// Tablas TCP en escucha (IPv4 e IPv6) sin resolver nombres de proceso.
fn list_tcp() -> Vec<PortEntry> {
    let mut entries = Vec::new();
    for (code, family) in [
        (AF_INET.0 as u32, Family::V4),
        (AF_INET6.0 as u32, Family::V6),
    ] {
        if let Some(bytes) = extended_table(code, true) {
            entries.extend(parse_tcp_table(&bytes, family));
        }
    }
    entries
}

/// Tablas UDP (IPv4 e IPv6) sin resolver nombres de proceso.
fn list_udp() -> Vec<PortEntry> {
    let mut entries = Vec::new();
    for (code, family) in [
        (AF_INET.0 as u32, Family::V4),
        (AF_INET6.0 as u32, Family::V6),
    ] {
        if let Some(bytes) = extended_table(code, false) {
            entries.extend(parse_udp_table(&bytes, family));
        }
    }
    entries
}

/// Ruta completa y nombre del ejecutable de un proceso; `None` si no se puede abrir o leer.
fn process_path_and_name(pid: u32) -> Option<(String, PathBuf)> {
    // SAFETY: el handle se cierra antes de volver y el búfer es local.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
    };
    let _ = unsafe { CloseHandle(handle) };
    result.ok()?;
    if len == 0 || len as usize > buffer.len() {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]));
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some((name, path))
}

fn wide_to_string(buffer: &[u16]) -> String {
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// Nombres de ejecutable de todos los procesos según Toolhelp; sirve de respaldo cuando
/// `OpenProcess` no puede abrir un proceso del sistema (por ejemplo servicios `svchost`).
fn toolhelp_names() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    // SAFETY: la instantánea se cierra antes de volver y la entrada es local.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return names;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: recorrido estándar de la instantánea con un búfer local por entrada.
    unsafe {
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let name = wide_to_string(&entry.szExeFile);
                if !name.is_empty() {
                    names.insert(entry.th32ProcessID, name);
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

/// Nombre y ruta del proceso. Si `OpenProcess` falla se usa el nombre de Toolhelp (sin
/// ruta, para quedarse sin icono); si tampoco aparece, nombres conocidos del sistema o
/// [`UNKNOWN_PROCESS`].
fn resolve_process(
    pid: u32,
    names: &mut Option<HashMap<u32, String>>,
) -> (String, Option<PathBuf>) {
    if let Some((name, path)) = process_path_and_name(pid) {
        return (name, Some(path));
    }
    let names = names.get_or_insert_with(toolhelp_names);
    if let Some(name) = names.get(&pid)
        && !name.is_empty()
    {
        return (name.clone(), None);
    }
    match pid {
        0 => ("System Idle Process".to_string(), None),
        4 => ("System".to_string(), None),
        _ => (UNKNOWN_PROCESS.to_string(), None),
    }
}

/// Rellena `process` y `path` de cada entrada abriendo una sola vez cada PID.
fn resolve_processes(entries: &mut [PortEntry]) {
    let mut cache: HashMap<u32, (String, Option<PathBuf>)> = HashMap::new();
    let mut names: Option<HashMap<u32, String>> = None;
    for entry in entries {
        let (name, path) = cache
            .entry(entry.pid)
            .or_insert_with(|| resolve_process(entry.pid, &mut names));
        entry.process = name.clone();
        entry.path = path.clone();
    }
}

/// Ordena por puerto ascendente (empates: protocolo, familia, PID y dirección) y quita
/// duplicados con el mismo protocolo, familia, dirección, puerto y PID.
pub fn normalize_entries(entries: &mut Vec<PortEntry>) {
    entries.sort_by(|a, b| {
        a.port
            .cmp(&b.port)
            .then_with(|| a.protocol.cmp(&b.protocol))
            .then_with(|| a.family.cmp(&b.family))
            .then_with(|| a.pid.cmp(&b.pid))
            .then_with(|| a.address.cmp(&b.address))
    });
    entries.dedup_by(|a, b| {
        a.protocol == b.protocol
            && a.family == b.family
            && a.address == b.address
            && a.port == b.port
            && a.pid == b.pid
    });
}

/// Enumera los puertos TCP en escucha y los endpoints UDP del sistema con su proceso,
/// ordenados por puerto ascendente. Nunca falla: devuelve lista vacía si la API falla.
pub fn list_ports() -> Vec<PortEntry> {
    let mut entries = list_tcp();
    entries.extend(list_udp());
    resolve_processes(&mut entries);
    normalize_entries(&mut entries);
    entries
}

/// Motivo por el que no se pudo terminar un proceso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KillError {
    /// Es el propio proceso de DUX.
    SelfProtected,
    /// Proceso del sistema (PID 0 o 4).
    SystemProtected,
    /// Acceso denegado al abrir o terminar el proceso.
    Denied,
    /// El proceso ya no existe.
    Gone,
    /// Otro fallo de Win32; guarda el código en hexadecimal.
    Other(String),
}

impl KillError {
    /// Clave i18n del mensaje.
    pub fn key(&self) -> &'static str {
        match self {
            KillError::SelfProtected => "ports.self_protected",
            KillError::SystemProtected => "ports.kill_system",
            KillError::Denied => "ports.kill_denied",
            KillError::Gone => "ports.kill_gone",
            KillError::Other(_) => "ports.kill_failed",
        }
    }

    /// Texto en español de respaldo si la clave aún no está en los locales.
    pub fn fallback(&self) -> &'static str {
        match self {
            KillError::SelfProtected => "No se puede cerrar el proceso de DUX",
            KillError::SystemProtected => "No se puede cerrar un proceso del sistema",
            KillError::Denied => "Acceso denegado: el proceso necesita permisos.",
            KillError::Gone => "El proceso ya no existe",
            KillError::Other(_) => "No se pudo cerrar el proceso.",
        }
    }

    /// Mensaje listo para mostrar, con el PID afectado.
    pub fn message(&self, pid: u32) -> String {
        let base = tr(self.key(), self.fallback());
        match self {
            KillError::Other(detail) if !detail.is_empty() => {
                format!("{base} (PID {pid}: {detail})")
            }
            _ => format!("{base} (PID {pid})"),
        }
    }
}

/// Indica si el PID no se debe poder terminar: el propio DUX, 0 (inactivo) o 4 (System).
pub fn is_protected_pid(pid: u32) -> bool {
    pid == 0 || pid == 4 || pid == std::process::id()
}

fn map_win32(code: u32) -> KillError {
    match code {
        5 => KillError::Denied,
        87 | 1168 => KillError::Gone,
        other => KillError::Other(format!("0x{other:08X}")),
    }
}

/// Termina un proceso y devuelve el motivo estructurado si falla.
pub fn terminate_process(pid: u32) -> Result<(), KillError> {
    if pid == std::process::id() {
        return Err(KillError::SelfProtected);
    }
    if pid == 0 || pid == 4 {
        return Err(KillError::SystemProtected);
    }
    // SAFETY: el handle se cierra en todos los caminos tras abrirse.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }
        .map_err(|error| map_win32((error.code().0 & 0xFFFF) as u32))?;
    let result = unsafe { TerminateProcess(handle, 1) };
    let _ = unsafe { CloseHandle(handle) };
    result.map_err(|error| map_win32((error.code().0 & 0xFFFF) as u32))
}

/// Termina el proceso `pid` y devuelve un mensaje legible si falla. Nunca permite matar
/// al propio DUX ni a los PID del sistema 0 y 4.
pub fn kill_pid(pid: u32) -> Result<(), String> {
    terminate_process(pid).map_err(|error| error.message(pid))
}

fn tr(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

#[cfg(test)]
#[path = "../tests/unit/sampler_tests.rs"]
mod tests;

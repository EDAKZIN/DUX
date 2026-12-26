//! Red del equipo: IP local con el adaptador activo, IP pública (ipwho.is / ipify) y estado.

use std::io::Read;
use std::net::UdpSocket;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const USER_AGENT: &str = "DUX/1.0";
const IPWHO_URL: &str = "https://ipwho.is/";
const IPIFY_URL: &str = "https://api.ipify.org";
/// Tipo de interfaz Wi-Fi en `IP_ADAPTER_INFO.Type`.
const IF_TYPE_IEEE80211: u32 = 71;
/// Tipo Ethernet en `IP_ADAPTER_INFO.Type`.
const IF_TYPE_ETHERNET: u32 = 6;

/// Tipo de adaptador de red activo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterKind {
    Wifi,
    Ethernet,
    #[default]
    Other,
}

impl AdapterKind {
    /// Clave i18n del tipo de adaptador.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Wifi => "extras.network.kind.wifi",
            Self::Ethernet => "extras.network.kind.ethernet",
            Self::Other => "extras.network.kind.other",
        }
    }

    /// Etiqueta traducida con respaldo en español.
    pub fn label(self) -> String {
        let fallback = match self {
            Self::Wifi => "Wi-Fi",
            Self::Ethernet => "Ethernet",
            Self::Other => "Otra",
        };
        crate::tr(self.key(), fallback)
    }
}

/// Datos de red mostrados en la tarjeta (y caché opcional en `extras.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkInfo {
    pub local_ip: String,
    pub public_ip: String,
    pub adapter: String,
    pub adapter_kind: AdapterKind,
    pub online: bool,
    pub fetched_at: i64,
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn c_string(bytes: &[i8]) -> String {
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let raw: Vec<u8> = bytes[..len].iter().map(|&b| b as u8).collect();
    String::from_utf8_lossy(&raw).trim().to_string()
}

unsafe fn list_ipv4(
    mut current: *const windows::Win32::NetworkManagement::IpHelper::IP_ADDR_STRING,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut guard = 0;
    while !current.is_null() && guard < 16 {
        let node = unsafe { &*current };
        let ip = c_string(&node.IpAddress.String);
        if !ip.is_empty() && ip != "0.0.0.0" {
            out.push(ip);
        }
        current = node.Next;
        guard += 1;
    }
    out
}

struct AdapterEntry {
    ip: String,
    adapter: String,
    kind: AdapterKind,
    has_gateway: bool,
}

fn collect_adapters() -> Vec<AdapterEntry> {
    use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersInfo, IP_ADAPTER_INFO};
    let mut size: u32 = 0;
    let status = unsafe { GetAdaptersInfo(None, &mut size) };
    // ERROR_BUFFER_OVERFLOW (111) devuelve el tamaño necesario; sin adaptadores falla.
    if status != 111 || size == 0 {
        return Vec::new();
    }
    let mut buffer: Vec<u64> = vec![0; (size as usize).div_ceil(8).max(1)];
    let status = unsafe { GetAdaptersInfo(Some(buffer.as_mut_ptr().cast()), &mut size) };
    if status != 0 {
        return Vec::new();
    }
    let mut entries = Vec::new();
    let mut current = buffer.as_ptr() as *const IP_ADAPTER_INFO;
    let mut guard = 0;
    while !current.is_null() && guard < 64 {
        let adapter = unsafe { &*current };
        let ips = unsafe { list_ipv4(&adapter.IpAddressList) };
        let gateways = unsafe { list_ipv4(&adapter.GatewayList) };
        let kind = match adapter.Type {
            IF_TYPE_IEEE80211 => AdapterKind::Wifi,
            IF_TYPE_ETHERNET => AdapterKind::Ethernet,
            _ => AdapterKind::Other,
        };
        if let Some(ip) = ips.into_iter().next() {
            entries.push(AdapterEntry {
                ip,
                adapter: c_string(&adapter.Description),
                kind,
                has_gateway: !gateways.is_empty(),
            });
        }
        current = adapter.Next;
        guard += 1;
    }
    entries
}

/// IP local por socket UDP (no envía paquetes) si la API de adaptadores no responde.
fn socket_local_ip() -> String {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return String::new();
    };
    if socket.connect("8.8.8.8:80").is_err() {
        return String::new();
    }
    socket
        .local_addr()
        .map(|address| address.ip().to_string())
        .unwrap_or_default()
}

/// Interfaz local activa: IP, nombre del adaptador y tipo (Wi-Fi/Ethernet/Otra).
pub fn local_network() -> (String, String, AdapterKind) {
    let entries = collect_adapters();
    let chosen = entries
        .iter()
        .find(|entry| entry.has_gateway)
        .or_else(|| entries.first());
    if let Some(entry) = chosen {
        let adapter = if entry.adapter.is_empty() {
            "—".to_string()
        } else {
            entry.adapter.clone()
        };
        return (entry.ip.clone(), adapter, entry.kind);
    }
    let ip = socket_local_ip();
    let ip = if ip.is_empty() {
        "127.0.0.1".to_string()
    } else {
        ip
    };
    (ip, "—".to_string(), AdapterKind::Other)
}

/// IP local de la interfaz activa (nunca vacía; `127.0.0.1` si no hay red).
pub fn local_ipv4() -> String {
    local_network().0
}

fn valid_ip_text(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 64
        && text
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() || ch == '.' || ch == ':')
}

/// Extrae la IP de la respuesta de `ipwho.is`.
pub fn parse_ipwho_ip(json: &str) -> Option<String> {
    let root: Value = serde_json::from_str(json).ok()?;
    if root.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let ip = root.get("ip")?.as_str()?.trim();
    valid_ip_text(ip).then(|| ip.to_string())
}

/// Extrae la IP de la respuesta en texto plano de `api.ipify.org`.
pub fn parse_ipify_ip(body: &str) -> Option<String> {
    let ip = body.trim();
    valid_ip_text(ip).then(|| ip.to_string())
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

fn get_text(agent: &ureq::Agent, url: &str) -> Option<String> {
    let mut response = agent.get(url).call().ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .read_to_string(&mut body)
        .ok()?;
    Some(body)
}

/// IP pública consultando `ipwho.is` y, si falla, `api.ipify.org`.
pub fn fetch_public_ip() -> Option<String> {
    let agent = http_agent();
    if let Some(body) = get_text(&agent, IPWHO_URL)
        && let Some(ip) = parse_ipwho_ip(&body)
    {
        return Some(ip);
    }
    let body = get_text(&agent, IPIFY_URL)?;
    parse_ipify_ip(&body)
}

/// Sondea toda la información de red (bloqueante: llamar desde un hilo de trabajo).
pub fn probe_network() -> NetworkInfo {
    let (local_ip, adapter, adapter_kind) = local_network();
    let public = fetch_public_ip();
    NetworkInfo {
        local_ip,
        public_ip: public.clone().unwrap_or_default(),
        adapter,
        adapter_kind,
        online: public.is_some(),
        fetched_at: unix_now(),
    }
}

#[cfg(test)]
#[path = "../tests/unit/network_tests.rs"]
mod tests;

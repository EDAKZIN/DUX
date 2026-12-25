//! Ping ICMP a `1.1.1.1` en un hilo propio (`dux-ping`).
//!
//! Usa `IcmpCreateFile` + `IcmpSendEcho` + `IcmpCloseHandle` (no requiere administrador) y
//! guarda el último RTT en un atómico; `sample()` solo lee la caché y nunca se bloquea.
//! La primera medición se hace al arrancar el hilo, así que la primera muestra puede salir
//! N/D hasta que llega la primera respuesta (normalmente unos milisegundos).

use std::mem::size_of;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::activity;
use dux_core::logging;
use windows::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IP_SUCCESS, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};
use windows::Win32::Networking::WinSock::{IN_ADDR, IN_ADDR_0};

/// Destino por defecto del ping.
pub const PING_TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
/// Timeout de cada eco en milisegundos.
pub const PING_TIMEOUT_MS: u32 = 1000;
/// Tamaño del payload del eco en bytes.
pub const PING_PAYLOAD_LEN: usize = 32;
/// Intervalo entre mediciones.
const PING_INTERVAL: Duration = Duration::from_millis(2500);
/// Sentinela de "sin dato" en la caché (milisegundos).
const NO_RTT_MS: i32 = -1;
/// Tamaño del buffer de respuesta: cabecera + payload + 8 de cabecera ICMP + margen.
const REPLY_BUFFER_LEN: usize = size_of::<ICMP_ECHO_REPLY>() + PING_PAYLOAD_LEN + 8 + 64;

static LAST_RTT_MS: AtomicI32 = AtomicI32::new(NO_RTT_MS);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Payload determinista del eco (patrón repetido y recortado al tamaño pedido).
pub fn echo_payload(len: usize) -> Vec<u8> {
    let pattern = b"DUX-ping-";
    (0..len)
        .map(|index| pattern[index % pattern.len()])
        .collect()
}

/// RTT en milisegundos de una respuesta ICMP; `None` si el estado no es `IP_SUCCESS`.
pub fn rtt_from_reply(status: u32, round_trip_ms: u32) -> Option<u32> {
    (status == IP_SUCCESS).then_some(round_trip_ms)
}

/// Convierte una IPv4 al `IN_ADDR` que espera `IcmpSendEcho` (orden de red en memoria).
pub fn ipv4_to_in_addr(ip: Ipv4Addr) -> IN_ADDR {
    IN_ADDR {
        S_un: IN_ADDR_0 {
            S_addr: u32::from_ne_bytes(ip.octets()),
        },
    }
}

/// Buffer de respuesta alineado a 8 bytes para poder leer `ICMP_ECHO_REPLY` delante.
#[repr(C, align(8))]
struct ReplyBuffer([u8; REPLY_BUFFER_LEN]);

/// Envía un eco ICMP y devuelve el RTT en milisegundos enteros, o `None` si no hay respuesta.
pub fn ping_once(target: Ipv4Addr, timeout_ms: u32, payload: &[u8]) -> Option<u32> {
    let handle = unsafe { IcmpCreateFile() }.ok()?;
    let destination = ipv4_to_in_addr(target);
    let mut buffer = ReplyBuffer([0u8; REPLY_BUFFER_LEN]);
    let request_len = payload.len().min(u16::MAX as usize) as u16;
    let replies = unsafe {
        IcmpSendEcho(
            handle,
            destination.S_un.S_addr,
            payload.as_ptr().cast(),
            request_len,
            None,
            buffer.0.as_mut_ptr().cast(),
            buffer.0.len() as u32,
            timeout_ms,
        )
    };
    let _ = unsafe { IcmpCloseHandle(handle) };
    if replies == 0 {
        return None;
    }
    // El buffer empieza con la cabecera ICMP_ECHO_REPLY que rellenó IcmpSendEcho.
    let reply = unsafe { &*(buffer.0.as_ptr().cast::<ICMP_ECHO_REPLY>()) };
    rtt_from_reply(reply.Status, reply.RoundTripTime)
}

/// Último RTT medido en milisegundos; `None` si aún no hay dato o falló la última petición.
pub fn cached_rtt_ms() -> Option<f32> {
    let raw = LAST_RTT_MS.load(Ordering::Relaxed);
    (raw != NO_RTT_MS).then_some(raw as f32)
}

fn measure_into_cache(target: Ipv4Addr, payload: &[u8]) {
    let value = ping_once(target, PING_TIMEOUT_MS, payload)
        .and_then(|rtt| i32::try_from(rtt).ok())
        .unwrap_or(NO_RTT_MS);
    LAST_RTT_MS.store(value, Ordering::Relaxed);
}

fn worker() {
    let payload = echo_payload(PING_PAYLOAD_LEN);
    let mut last_measure: Option<Instant> = None;
    loop {
        if activity::recent() {
            let due = last_measure.is_none_or(|at| at.elapsed() >= PING_INTERVAL);
            if due {
                measure_into_cache(PING_TARGET, &payload);
                last_measure = Some(Instant::now());
            }
        } else {
            // Sin muestras recientes no se envían ecos; al volver se mide de inmediato.
            last_measure = None;
        }
        thread::sleep(activity::IDLE_POLL);
    }
}

/// Arranca el hilo `dux-ping` una sola vez; las llamadas siguientes no hacen nada.
pub(crate) fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawn = thread::Builder::new()
        .name("dux-ping".to_string())
        .spawn(worker);
    if let Err(error) = spawn {
        STARTED.store(false, Ordering::SeqCst);
        logging::warn(&format!(
            "sensores: no se pudo lanzar el hilo de ping: {error}"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_determinista_y_del_tamano_pedido() {
        let payload = echo_payload(PING_PAYLOAD_LEN);
        assert_eq!(payload.len(), PING_PAYLOAD_LEN);
        assert!(payload.starts_with(b"DUX-ping-"));
        assert_eq!(payload, echo_payload(PING_PAYLOAD_LEN));
        assert!(echo_payload(0).is_empty());
        assert_eq!(echo_payload(3), b"DUX");
    }

    #[test]
    fn conversion_de_respuesta_icmp_a_rtt() {
        assert_eq!(rtt_from_reply(IP_SUCCESS, 12), Some(12));
        assert_eq!(rtt_from_reply(IP_SUCCESS, 0), Some(0));
        // Cualquier estado distinto de éxito (timeout, unreachable...) no da RTT.
        assert_eq!(rtt_from_reply(11010, 0), None);
        assert_eq!(rtt_from_reply(11003, 5), None);
    }

    #[test]
    fn conversion_de_ipv4_a_in_addr() {
        let addr = ipv4_to_in_addr(PING_TARGET);
        let raw = unsafe { addr.S_un.S_addr };
        assert_eq!(raw, u32::from_ne_bytes([1, 1, 1, 1]));
        assert_eq!(raw.to_ne_bytes(), [1, 1, 1, 1]);

        let otra = ipv4_to_in_addr(Ipv4Addr::new(192, 168, 1, 10));
        let raw = unsafe { otra.S_un.S_addr };
        assert_eq!(raw.to_ne_bytes(), [192, 168, 1, 10]);
    }

    #[test]
    fn cache_lee_el_ultimo_rtt_o_none() {
        // La caché global la modifica el hilo en segundo plano; solo se comprueba el rango.
        if let Some(rtt) = cached_rtt_ms() {
            assert!(rtt.is_finite() && rtt >= 0.0);
        }
    }

    #[test]
    #[ignore = "requiere red; mide RTT real a 1.1.1.1 sin administrador"]
    fn sonda_real_ping_1_1_1_1() {
        let payload = echo_payload(PING_PAYLOAD_LEN);
        let rtt = ping_once(PING_TARGET, PING_TIMEOUT_MS, &payload)
            .expect("sin respuesta ICMP de 1.1.1.1");
        println!("Ping real a {PING_TARGET}: {rtt} ms (sin administrador)");
        assert!(rtt <= PING_TIMEOUT_MS, "RTT fuera de rango: {rtt}");
    }
}

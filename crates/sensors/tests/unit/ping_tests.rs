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

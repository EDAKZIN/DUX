use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn parsea_ip_publica_de_ipwho_y_ipify() {
    assert_eq!(
        parse_ipwho_ip(r#"{"ip":"190.1.2.3","success":true}"#).as_deref(),
        Some("190.1.2.3")
    );
    assert_eq!(
        parse_ipwho_ip(r#"{"ip":"2001:db8::1","success":true}"#).as_deref(),
        Some("2001:db8::1")
    );
    assert_eq!(parse_ipwho_ip(r#"{"success":false,"ip":"1.2.3.4"}"#), None);
    assert_eq!(parse_ipwho_ip(r#"{"success":true,"ip":""}"#), None);
    assert_eq!(parse_ipwho_ip(r#"{"success":true,"ip":"no es ip"}"#), None);
    assert_eq!(parse_ipwho_ip("roto"), None);

    assert_eq!(parse_ipify_ip(" 190.1.2.3\n").as_deref(), Some("190.1.2.3"));
    assert_eq!(parse_ipify_ip(""), None);
    assert_eq!(parse_ipify_ip("<html>error</html>"), None);
}

#[test]
fn red_local_y_tipos_de_adaptador() {
    let (ip, adapter, kind) = local_network();
    assert!(!ip.is_empty(), "siempre hay una IP local (o 127.0.0.1)");
    assert!(!adapter.is_empty());
    assert!(!kind.label().is_empty());
    assert_eq!(AdapterKind::Wifi.key(), "extras.network.kind.wifi");
    assert_eq!(AdapterKind::Ethernet.key(), "extras.network.kind.ethernet");
    assert_eq!(AdapterKind::Other.key(), "extras.network.kind.other");
}

#[test]
fn sin_conexion_produce_estado_offline_distinto_de_cero() {
    // Un NetworkInfo sin IP pública se considera sin conexión.
    let mut info = NetworkInfo::default();
    assert!(!info.online);
    info.local_ip = local_ipv4();
    assert!(!info.local_ip.is_empty());
    info.adapter_kind = AdapterKind::Ethernet;
    info.fetched_at = 123;
    let json = serde_json::to_string(&info).unwrap();
    let back: NetworkInfo = serde_json::from_str(&json).unwrap();
    assert_eq!(back, info);
    assert!(!back.online);
    // Tolerancia a JSON antiguo o incompleto.
    let partial: NetworkInfo =
        serde_json::from_str(r#"{"local_ip":"10.0.0.2","online":true}"#).unwrap();
    assert!(partial.online);
    assert_eq!(partial.local_ip, "10.0.0.2");
    assert_eq!(partial.public_ip, "");
}

/// Prueba real de red: `cargo test -p dux-utilities -- --ignored red_real`.
#[test]
#[ignore = "consulta la red real (ipwho.is / ipify / adaptadores)"]
fn red_real() {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let info = probe_network();
    eprintln!(
        "red real: local={} pública={} adaptador={} ({}) online={}",
        info.local_ip,
        info.public_ip,
        info.adapter,
        info.adapter_kind.label(),
        info.online
    );
    assert!(!info.local_ip.is_empty());
    assert!(info.fetched_at >= started as i64);
    assert_eq!(info.online, !info.public_ip.is_empty());
}

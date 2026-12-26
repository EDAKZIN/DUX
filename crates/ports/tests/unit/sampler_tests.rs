use super::*;

use std::net::{TcpListener, UdpSocket};
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{
    MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID,
};

fn entry(protocol: Protocol, family: Family, address: &str, port: u16, pid: u32) -> PortEntry {
    PortEntry {
        protocol,
        family,
        address: address.to_string(),
        port,
        pid,
        process: format!("proc{pid}.exe"),
        path: None,
    }
}

/// `dwLocalPort` real para un puerto: los 16 bits bajos guardan el puerto en orden de red.
fn raw_port(port: u16) -> u32 {
    u32::from(port.to_be())
}

fn struct_bytes<T>(value: &T) -> Vec<u8> {
    // SAFETY: solo se usan structs planos de Win32 sin punteros.
    let raw =
        unsafe { std::slice::from_raw_parts((value as *const T).cast::<u8>(), size_of::<T>()) };
    raw.to_vec()
}

fn table_bytes<T>(rows: &[T]) -> Vec<u8> {
    let mut bytes = (rows.len() as u32).to_ne_bytes().to_vec();
    for row in rows {
        bytes.extend_from_slice(&struct_bytes(row));
    }
    bytes
}

#[test]
fn listado_real_incluye_tcp_propio() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener local");
    let addr = listener.local_addr().expect("direccion local");
    let entries = list_ports();
    let own = std::process::id();
    let found = entries.iter().find(|item| {
        item.protocol == Protocol::Tcp
            && item.family == Family::V4
            && item.port == addr.port()
            && item.pid == own
    });
    let found = found.expect("el socket TCP propio aparece en la lista");
    assert_eq!(found.address, "127.0.0.1");
    assert_eq!(found.endpoint(), format!("127.0.0.1:{}", addr.port()));
    assert!(
        found.process.to_lowercase().ends_with(".exe"),
        "{}",
        found.process
    );
    assert!(found.path.is_some(), "el propio proceso debe dar ruta");
    // La lista llega ordenada por puerto ascendente.
    assert!(
        entries.windows(2).all(|pair| pair[0].port <= pair[1].port),
        "orden por puerto ascendente"
    );
    drop(listener);
}

#[test]
fn listado_real_incluye_udp_propio() {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("udp local");
    let addr = socket.local_addr().expect("direccion local");
    let entries = list_ports();
    let own = std::process::id();
    let found = entries.iter().find(|item| {
        item.protocol == Protocol::Udp
            && item.family == Family::V4
            && item.port == addr.port()
            && item.pid == own
    });
    let found = found.expect("el socket UDP propio aparece en la lista");
    assert_eq!(found.address, "127.0.0.1");
    assert!(
        found.process.to_lowercase().ends_with(".exe"),
        "{}",
        found.process
    );
    // No hay duplicados con la misma clave.
    let mut keys: Vec<(Protocol, Family, &str, u16, u32)> = entries
        .iter()
        .map(|item| {
            (
                item.protocol,
                item.family,
                item.address.as_str(),
                item.port,
                item.pid,
            )
        })
        .collect();
    let total = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), total, "sin entradas duplicadas");
    drop(socket);
}

#[test]
fn formateo_de_direcciones_y_puertos() {
    assert_eq!(format_ipv4(0), "0.0.0.0");
    assert_eq!(format_ipv4(u32::from_ne_bytes([127, 0, 0, 1])), "127.0.0.1");
    assert_eq!(
        format_ipv4(u32::from_ne_bytes([192, 168, 1, 20])),
        "192.168.1.20"
    );
    assert_eq!(format_ipv6([0; 16], 0), "[::]");
    let mut loopback = [0u8; 16];
    loopback[15] = 1;
    assert_eq!(format_ipv6(loopback, 0), "[::1]");
    let mut link_local = [0u8; 16];
    link_local[0] = 0xfe;
    link_local[1] = 0x80;
    link_local[15] = 0x42;
    assert_eq!(format_ipv6(link_local, 0), "[fe80::42]");
    assert_eq!(format_ipv6(link_local, 12), "[fe80::42%12]");

    assert_eq!(decode_port(raw_port(80)), 80);
    assert_eq!(decode_port(raw_port(8080)), 8080);
    assert_eq!(decode_port(raw_port(65535)), 65535);
    // Los bits altos no forman parte del puerto.
    assert_eq!(decode_port(raw_port(443) | 0xDEAD_0000), 443);
}

#[test]
fn orden_por_puerto_protocolo_y_deduplicado() {
    let mut entries = vec![
        entry(Protocol::Udp, Family::V4, "0.0.0.0", 53, 4),
        entry(Protocol::Tcp, Family::V4, "0.0.0.0", 80, 120),
        entry(Protocol::Tcp, Family::V4, "127.0.0.1", 80, 4),
        entry(Protocol::Tcp, Family::V6, "[::]", 53, 100),
        entry(Protocol::Tcp, Family::V4, "0.0.0.0", 80, 120),
        entry(Protocol::Tcp, Family::V4, "127.0.0.1", 80, 120),
    ];
    normalize_entries(&mut entries);
    let keys: Vec<(u16, Protocol, Family, u32, &str)> = entries
        .iter()
        .map(|item| {
            (
                item.port,
                item.protocol,
                item.family,
                item.pid,
                item.address.as_str(),
            )
        })
        .collect();
    assert_eq!(
        keys,
        vec![
            (53, Protocol::Tcp, Family::V6, 100, "[::]"),
            (53, Protocol::Udp, Family::V4, 4, "0.0.0.0"),
            (80, Protocol::Tcp, Family::V4, 4, "127.0.0.1"),
            (80, Protocol::Tcp, Family::V4, 120, "0.0.0.0"),
            (80, Protocol::Tcp, Family::V4, 120, "127.0.0.1"),
        ],
        "mismo puerto: TCP antes que UDP; mismo PID con otra dirección no se duplica"
    );
    // Una segunda pasada es idempotente.
    let before = entries.clone();
    normalize_entries(&mut entries);
    assert_eq!(entries, before);
}

#[test]
fn parseo_de_tablas_sinteticas() {
    let tcp_v4 = MIB_TCPROW_OWNER_PID {
        dwState: 2,
        dwLocalAddr: u32::from_ne_bytes([127, 0, 0, 1]),
        dwLocalPort: raw_port(8080),
        dwRemoteAddr: 0,
        dwRemotePort: 0,
        dwOwningPid: 4242,
    };
    let mut tcp_v6 = MIB_TCP6ROW_OWNER_PID {
        ucLocalAddr: [0; 16],
        dwLocalScopeId: 0,
        dwLocalPort: raw_port(443),
        ucRemoteAddr: [0; 16],
        dwRemoteScopeId: 0,
        dwRemotePort: 0,
        dwState: 2,
        dwOwningPid: 77,
    };
    tcp_v6.ucLocalAddr[15] = 1;
    let parsed = parse_tcp_table(&table_bytes(&[tcp_v4, tcp_v4]), Family::V4);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].protocol, Protocol::Tcp);
    assert_eq!(parsed[0].family, Family::V4);
    assert_eq!(parsed[0].address, "127.0.0.1");
    assert_eq!(parsed[0].port, 8080);
    assert_eq!(parsed[0].pid, 4242);
    let parsed = parse_tcp_table(&table_bytes(&[tcp_v6]), Family::V6);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].family, Family::V6);
    assert_eq!(parsed[0].address, "[::1]");
    assert_eq!(parsed[0].port, 443);
    assert_eq!(parsed[0].pid, 77);

    let udp_v4 = MIB_UDPROW_OWNER_PID {
        dwLocalAddr: 0,
        dwLocalPort: raw_port(5353),
        dwOwningPid: 4,
    };
    let udp_v6 = MIB_UDP6ROW_OWNER_PID {
        ucLocalAddr: [0; 16],
        dwLocalScopeId: 0,
        dwLocalPort: raw_port(1900),
        dwOwningPid: 999,
    };
    let parsed = parse_udp_table(&table_bytes(&[udp_v4]), Family::V4);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].protocol, Protocol::Udp);
    assert_eq!(parsed[0].address, "0.0.0.0");
    assert_eq!(parsed[0].port, 5353);
    assert_eq!(parsed[0].pid, 4);
    let parsed = parse_udp_table(&table_bytes(&[udp_v6]), Family::V6);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].address, "[::]");
    assert_eq!(parsed[0].port, 1900);
    assert_eq!(parsed[0].pid, 999);

    // Un búfer truncado no entra en pánico ni inventa filas.
    assert!(parse_tcp_table(&[], Family::V4).is_empty());
    assert!(parse_tcp_table(&[5, 0, 0, 0], Family::V4).is_empty());
    assert!(parse_udp_table(&table_bytes(&[udp_v4])[..10], Family::V4).is_empty());
}

#[test]
fn kill_pid_rechaza_el_propio_proceso_y_los_del_sistema() {
    let own = std::process::id();
    let error = kill_pid(own).expect_err("DUX no debe poder matarse a si mismo");
    assert!(error.contains(&own.to_string()), "{error}");
    assert_eq!(terminate_process(own), Err(KillError::SelfProtected));
    assert_eq!(terminate_process(0), Err(KillError::SystemProtected));
    assert_eq!(terminate_process(4), Err(KillError::SystemProtected));
    assert!(kill_pid(0).is_err());
    assert!(kill_pid(4).is_err());
    assert!(is_protected_pid(own));
    assert!(is_protected_pid(0));
    assert!(is_protected_pid(4));
    assert!(!is_protected_pid(1));
    assert!(!is_protected_pid(4321));

    let key = KillError::Denied.key();
    assert_eq!(key, "ports.kill_denied");
    assert_eq!(KillError::Gone.key(), "ports.kill_gone");
    assert_eq!(KillError::Other("0x1".into()).key(), "ports.kill_failed");
    assert!(KillError::Denied.message(12).contains("PID 12"));
    assert!(matches!(map_win32(5), KillError::Denied));
    assert!(matches!(map_win32(87), KillError::Gone));
    assert!(matches!(map_win32(1168), KillError::Gone));
    assert_eq!(map_win32(0x1F), KillError::Other("0x0000001F".into()));
}

#[test]
fn kill_pid_termina_un_proceso_hijo_real() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new("ping.exe")
        .args(["-n", "30", "127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .expect("lanzar ping de prueba");
    let pid = child.id();
    // El hijo aparece en la lista de puertos solo si abre sockets; aqui solo interesa matarlo.
    let started = Instant::now();
    let result = kill_pid(pid);
    if let Err(error) = &result {
        let _ = child.kill();
        let _ = child.wait();
        panic!("no se pudo terminar el hijo {pid}: {error}");
    }
    let status = child.wait().expect("esperar al hijo");
    assert!(
        !status.success(),
        "el proceso debe morir por TerminateProcess"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "no debe agotar los 30 s del ping"
    );
    // Un PID ya muerto devuelve error (normalmente «ya no existe»).
    let after = kill_pid(pid);
    assert!(after.is_err(), "un PID muerto no se puede terminar");
}

#[test]
fn toolhelp_respalda_el_nombre_de_los_procesos() {
    let names = toolhelp_names();
    let own = std::process::id();
    let name = names.get(&own).expect("el proceso propio está en Toolhelp");
    assert!(name.to_lowercase().ends_with(".exe"), "{name}");
    assert!(
        !name.contains('\\') && !name.contains('/'),
        "solo el nombre: {name}"
    );
    // El listado real nunca deja nombres vacíos: o salen del ejecutable o del respaldo.
    assert!(list_ports().iter().all(|entry| !entry.process.is_empty()));
}

#[test]
fn format_ipv4_y_decode_port_no_dependen_del_idioma() {
    assert_eq!(format_ipv4(0x0100_007F), "127.0.0.1");
    assert_eq!(decode_port(0x5000), 80);
    assert_eq!(UNKNOWN_PROCESS, "—");
}

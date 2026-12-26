use super::*;

use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

#[test]
fn estructuras_de_estadisticas_tienen_el_tamano_documentado() {
    assert_eq!(size_of::<TCP_ESTATS_PATH_ROD_v0>(), 160);
    assert_eq!(offset_of!(TCP_ESTATS_PATH_ROD_v0, SumRtt), 31 * 4);
    assert_eq!(offset_of!(TCP_ESTATS_PATH_ROD_v0, CountRtt), 32 * 4);
    assert_eq!(size_of::<TCP_ESTATS_FINE_RTT_ROD_v0>(), 16);
    assert_eq!(offset_of!(TCP_ESTATS_FINE_RTT_ROD_v0, SumRtt), 12);
    assert_eq!(size_of::<MIB_TCPROW_OWNER_PID>(), 24);
    assert_eq!(size_of::<MIB_TCP6ROW_OWNER_PID>(), 56);
}

#[test]
fn filtro_de_procesos_excluidos() {
    // Shell/escritorio, UWP generico, administrador de tareas y DUX.
    for name in [
        "explorer.exe",
        "C:\\Windows\\explorer.exe",
        "dwm.exe",
        "ShellExperienceHost.exe",
        "SearchHost.exe",
        "StartMenuExperienceHost.exe",
        "LockApp.exe",
        "ApplicationFrameHost.exe",
        "Taskmgr.exe",
        "dux.exe",
        "C:\\Program Files\\DUX\\dux.exe",
    ] {
        assert!(is_excluded_process(name), "{name} deberia estar excluido");
    }
    // Navegadores conocidos: su RTT no es el ping de un juego.
    for name in [
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "opera.exe",
        "brave.exe",
        "vivaldi.exe",
        "iexplore.exe",
        "Arc.exe",
        "zen.exe",
        "C:\\Program Files\\Mozilla Firefox\\FIREFOX.EXE",
    ] {
        assert!(is_excluded_process(name), "{name} deberia estar excluido");
    }
    assert!(is_excluded_process(""));
    // Programas normales.
    for name in [
        "game.exe",
        "C:\\Juegos\\RocketLeague.exe",
        "steam.exe",
        "discord.exe",
        "notepad.exe",
        "javaw.exe",
    ] {
        assert!(
            !is_excluded_process(name),
            "{name} no deberia estar excluido"
        );
    }
    assert_eq!(normalize_process_name(" C:\\Juegos\\Game.EXE "), "game");
    assert_eq!(normalize_process_name("notepad"), "notepad");
}

#[test]
fn destinos_ipv4_descartan_loopback_multicast_y_locales() {
    let local = [192, 168, 1, 10];
    // Validos: remotos de unicast distintos al local.
    assert!(is_usable_remote_v4(local, [1, 1, 1, 1]));
    assert!(is_usable_remote_v4(local, [8, 8, 8, 8]));
    // Loopback 127.0.0.0/8.
    assert!(!is_usable_remote_v4(local, [127, 0, 0, 1]));
    assert!(!is_usable_remote_v4(local, [127, 1, 2, 3]));
    // Nulo y difusion.
    assert!(!is_usable_remote_v4(local, [0, 0, 0, 0]));
    assert!(!is_usable_remote_v4(local, [255, 255, 255, 255]));
    // Multicast 224.0.0.0/4.
    assert!(!is_usable_remote_v4(local, [224, 0, 0, 1]));
    assert!(!is_usable_remote_v4(local, [239, 255, 255, 250]));
    // Remoto igual al local.
    assert!(!is_usable_remote_v4(local, local));
    assert!(!is_usable_remote_v4([10, 0, 0, 5], [10, 0, 0, 5]));
}

#[test]
fn destinos_ipv6_descartan_loopback_multicast_y_locales() {
    let local = [0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];
    let remoto = [
        0x26, 0x06, 0x47, 0x00, 0x47, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x11,
    ];
    assert!(is_usable_remote_v6(local, remoto));
    // ::1 y ::.
    let loopback = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
    assert!(!is_usable_remote_v6(local, loopback));
    assert!(!is_usable_remote_v6(local, [0u8; 16]));
    // Multicast ff00::/8.
    let multicast = [0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
    assert!(!is_usable_remote_v6(local, multicast));
    // Remoto igual al local.
    assert!(!is_usable_remote_v6(local, local));
}

#[test]
fn muestras_path_y_fine_rtt_se_convierten_y_combinan() {
    // Path: SumRtt ya esta en milisegundos; CountRtt es el numero de muestras.
    let path = path_sample(280, 20).expect("muestra path");
    assert_eq!(
        path,
        RttSample {
            sum_ms: 280.0,
            count: 20
        }
    );
    assert_eq!(path_sample(0, 20), None);
    assert_eq!(path_sample(280, 0), None);
    // FineRtt: SumRtt es el RTT suavizado en microsegundos y pesa como una muestra.
    let fine = fine_rtt_sample(14_156).expect("muestra fine");
    assert_eq!(
        fine,
        RttSample {
            sum_ms: 14.156,
            count: 1
        }
    );
    assert_eq!(fine_rtt_sample(0), None);
    assert_eq!(
        fine_rtt_sample(50),
        Some(RttSample {
            sum_ms: 0.05,
            count: 1
        })
    );

    // Media ponderada por numero de muestras: (280 + 14.156) / 21 = 14.0074 -> 14.0.
    assert_eq!(combine_samples(&[path, fine]), Some(14.0));
    // Solo FineRtt: 14.156 -> 14.2.
    assert_eq!(combine_samples(&[fine]), Some(14.2));
    // Sin muestras o todas nulas no hay RTT.
    assert_eq!(combine_samples(&[]), None);
    assert_eq!(
        combine_samples(&[RttSample {
            sum_ms: 0.0,
            count: 3
        }]),
        None
    );
}

#[test]
fn redondeo_a_decimas_con_minimo_0_1() {
    assert_eq!(round_ping_ms(0.0), 0.0);
    assert_eq!(round_ping_ms(-3.0), 0.0);
    assert_eq!(round_ping_ms(f64::NAN), 0.0);
    assert_eq!(round_ping_ms(0.001), 0.1);
    assert_eq!(round_ping_ms(0.04), 0.1);
    assert_eq!(round_ping_ms(0.05), 0.1);
    assert_eq!(round_ping_ms(0.14), 0.1);
    assert_eq!(round_ping_ms(0.15), 0.2);
    assert_eq!(round_ping_ms(12.34), 12.3);
    assert_eq!(round_ping_ms(12.36), 12.4);
    assert_eq!(round_ping_ms(14.156), 14.2);
}

#[test]
fn cache_de_permisos_denegados_expira() {
    let now = Instant::now();
    let deadline = now + Duration::from_secs(60);
    assert!(denied_recent(Some(deadline), now));
    assert!(denied_recent(
        Some(deadline),
        deadline - Duration::from_millis(1)
    ));
    assert!(!denied_recent(Some(deadline), deadline));
    assert!(!denied_recent(None, now));
}

#[test]
fn pid_invalido_no_tiene_rtt() {
    assert_eq!(rtt_for_pid(0), None);
    assert_eq!(rtt_for_pid(u32::MAX), None);
}

#[test]
fn foreground_ping_ms_nunca_es_nan_ni_negativo() {
    for _ in 0..3 {
        let value = foreground_ping_ms();
        assert!(value.is_finite(), "ping no finito: {value}");
        assert!(value >= 0.0, "ping negativo: {value}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn sonda_real_rtt_tcp_1_1_1_1() {
    // Tolerante: sin red o sin estadisticas disponibles devuelve None y no falla.
    let target = SocketAddr::from(([1, 1, 1, 1], 443));
    let Ok(stream) = TcpStream::connect_timeout(&target, Duration::from_secs(1)) else {
        println!("sonda RTT: sin conexion TCP a 1.1.1.1:443; no se puede medir");
        return;
    };
    std::thread::sleep(Duration::from_millis(200));
    let pid = std::process::id();
    let result = rtt_for_pid(pid);
    match result {
        Some(rtt) => {
            println!("sonda RTT: pid {pid} -> Some({rtt} ms) via estadisticas TCP de Windows");
            assert!(rtt.is_finite(), "RTT no finito: {rtt}");
            assert!(
                (0.1..=5000.0).contains(&rtt),
                "RTT fuera de rango razonable: {rtt}"
            );
        }
        None => {
            println!(
                "sonda RTT: pid {pid} -> None (estadisticas no habilitadas o sin permiso en este Windows)"
            );
        }
    }
    drop(stream);
}

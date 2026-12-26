use super::*;
use crate::sampler::Family;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

const CANVAS: (f32, f32) = (640.0, 358.0);
/// Área real del panel dentro de una pestaña de 640x358 (isla).
const CANVAS_SMALL: (f32, f32) = (608.0, 284.0);

/// Textos nuevos que el agente principal integrará en los locales desde el md.
const NUEVOS_TEXTOS: &[(&str, &str)] = &[
    ("ports.kill", "Cerrar proceso"),
    ("ports.kill_confirm", "¿Cerrar proceso?"),
    ("ports.kill_cancel", "Cancelar"),
    ("ports.killed", "Proceso cerrado."),
    (
        "ports.kill_denied",
        "Acceso denegado: el proceso necesita permisos.",
    ),
    ("ports.kill_gone", "El proceso ya no existe"),
    ("ports.kill_failed", "No se pudo cerrar el proceso."),
    (
        "ports.self_protected",
        "No se puede cerrar el proceso de DUX",
    ),
    (
        "ports.kill_system",
        "No se puede cerrar un proceso del sistema",
    ),
    ("ports.protected", "Protegido"),
    ("ports.filter.all", "Todos"),
    ("ports.filter.tcp", "TCP"),
    ("ports.filter.udp", "UDP"),
    ("ports.port_one", "1 puerto"),
    ("ports.port_many", "{count} puertos"),
    ("ports.process_one", "1 proceso"),
    ("ports.process_many", "{count} procesos"),
    ("ports.showing", "Mostrando {shown} de {total}"),
    ("ports.no_results", "Ningún puerto coincide con la búsqueda"),
    (
        "ports.no_results_hint",
        "Prueba con otro puerto, proceso o PID",
    ),
    ("ports.filter_empty", "No hay puertos {protocol}"),
    ("ports.empty", "No hay puertos en escucha"),
    ("ports.unknown_process", "Proceso desconocido"),
    ("ports.protocol.tcp", "TCP"),
    ("ports.protocol.udp", "UDP"),
    (
        "ports.search_placeholder",
        "Buscar por puerto, proceso o PID…",
    ),
];

/// Sobrescribe en el hilo de la prueba los textos nuevos y los restaura al salir.
struct TextosNuevos;

impl TextosNuevos {
    fn set() -> Self {
        for (key, value) in NUEVOS_TEXTOS {
            test_text::set(key, value);
        }
        Self
    }
}

impl Drop for TextosNuevos {
    fn drop(&mut self) {
        test_text::clear();
    }
}

fn fake(
    protocol: Protocol,
    family: Family,
    address: &str,
    port: u16,
    pid: u32,
    process: &str,
) -> PortEntry {
    PortEntry {
        protocol,
        family,
        address: address.to_string(),
        port,
        pid,
        process: process.to_string(),
        path: None,
    }
}

/// Entradas de ejemplo sin ordenar: 9 puertos de 6 procesos, con dos procesos de
/// varios puertos (svchost.exe PID 880 y node.exe PID 4200) y System (PID 4) protegido.
fn base_entries() -> Vec<PortEntry> {
    vec![
        fake(Protocol::Udp, Family::V4, "0.0.0.0", 53, 4, "System"),
        fake(
            Protocol::Tcp,
            Family::V4,
            "0.0.0.0",
            5040,
            880,
            "svchost.exe",
        ),
        fake(Protocol::Udp, Family::V6, "[::]", 1900, 9000, "Spotify.exe"),
        fake(Protocol::Tcp, Family::V6, "[::]", 3306, 5100, "mysqld.exe"),
        fake(Protocol::Udp, Family::V4, "0.0.0.0", 5353, 4, "System"),
        fake(
            Protocol::Tcp,
            Family::V4,
            "127.0.0.1",
            5432,
            6200,
            "postgres.exe",
        ),
        fake(Protocol::Tcp, Family::V4, "0.0.0.0", 8080, 4200, "node.exe"),
        fake(
            Protocol::Tcp,
            Family::V4,
            "0.0.0.0",
            135,
            880,
            "svchost.exe",
        ),
        fake(
            Protocol::Udp,
            Family::V4,
            "127.0.0.1",
            9229,
            4200,
            "node.exe",
        ),
    ]
}

fn many_entries(count: u32) -> Vec<PortEntry> {
    (0..count)
        .map(|index| {
            fake(
                Protocol::Tcp,
                Family::V4,
                "127.0.0.1",
                8000 + index as u16,
                1000 + index,
                &format!("app{index}.exe"),
            )
        })
        .collect()
}

/// Panel sin muestrear con entradas fijas.
fn panel_with(entries: Vec<PortEntry>) -> PortsPanel {
    let mut panel = PortsPanel::bare();
    panel.entries = entries;
    panel.last_sample = Instant::now();
    panel
}

fn render(
    panel: &mut PortsPanel,
    theme: &Theme,
    size: (f32, f32),
    embedded: bool,
) -> Option<dux_ui::HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(size.0.round() as u32, size.1.round() as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                painter.clear(theme.window);
                if embedded {
                    panel.draw_embedded(painter, theme, size)
                } else {
                    panel.draw(painter, theme, size)
                }
            })
        })
        .ok()
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn find_region(panel: &PortsPanel, id: &str, extra: Option<u64>) -> Option<Rect> {
    panel
        .hits
        .regions
        .iter()
        .rev()
        .find(|region| region.id == id && extra.is_none_or(|value| region.extra == value))
        .map(|region| region.rect)
}

fn group_rect(panel: &PortsPanel, pid: u32) -> Rect {
    find_region(panel, GROUP, Some(u64::from(pid))).expect("fila de grupo visible del PID")
}

fn kill_rect(panel: &PortsPanel, pid: u32) -> Rect {
    find_region(panel, KILL, Some(u64::from(pid))).expect("acción de cierre del PID")
}

fn filter_rect(panel: &PortsPanel, index: u64) -> Rect {
    find_region(panel, FILTER, Some(index)).expect("chip de filtro")
}

/// Punto de la fila de grupo lejos de la zona de acción (selecciona/pliega).
fn group_point(panel: &PortsPanel, pid: u32) -> (f32, f32) {
    let rect = group_rect(panel, pid);
    (rect.x + 42.0, rect.y + rect.h / 2.0)
}

/// Filas hijas visibles de un PID: `(extra, rect)`.
fn child_regions(panel: &PortsPanel, pid: u32) -> Vec<(u64, Rect)> {
    panel
        .hits
        .regions
        .iter()
        .filter(|region| {
            region.id == ROW
                && panel
                    .layout
                    .get(region.extra as usize)
                    .is_some_and(|row| row.pid == pid)
        })
        .map(|region| (region.extra, region.rect))
        .collect()
}

fn group_pids(panel: &PortsPanel) -> Vec<u32> {
    panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == GROUP)
        .map(|region| region.extra as u32)
        .collect()
}

#[test]
fn agrupacion_por_pid_y_orden_estable() {
    let entries = base_entries();
    let groups = group_entries(&entries, "", PortFilter::All);
    let pids: Vec<u32> = groups.iter().map(|group| group.pid).collect();
    assert_eq!(
        pids,
        vec![5100, 4200, 6200, 9000, 880, 4],
        "nombre asc; System (protegido) al final"
    );
    assert_eq!(
        groups
            .iter()
            .map(|group| group.entries.len())
            .collect::<Vec<_>>(),
        vec![1, 2, 1, 1, 2, 2]
    );
    // Dentro de cada grupo, puertos por número ascendente.
    let node: Vec<(u16, Protocol)> = groups[1]
        .entries
        .iter()
        .map(|entry| (entry.port, entry.protocol))
        .collect();
    assert_eq!(node, vec![(8080, Protocol::Tcp), (9229, Protocol::Udp)]);
    let svchost: Vec<u16> = groups[4].entries.iter().map(|entry| entry.port).collect();
    assert_eq!(svchost, vec![135, 5040]);
    let system: Vec<u16> = groups[5].entries.iter().map(|entry| entry.port).collect();
    assert_eq!(system, vec![53, 5353]);

    // Mismo resultado con las entradas en otro orden.
    let mut reversed = entries.clone();
    reversed.reverse();
    assert_eq!(group_entries(&reversed, "", PortFilter::All), groups);

    // Protegidos (DUX, PID 0 y 4) siempre al final; desconocidos al final de los normales.
    let own = std::process::id();
    let mut extra = entries.clone();
    extra.push(fake(
        Protocol::Tcp,
        Family::V4,
        "127.0.0.1",
        1,
        own,
        "dux.exe",
    ));
    extra.push(fake(
        Protocol::Udp,
        Family::V4,
        "0.0.0.0",
        68,
        0,
        "System Idle Process",
    ));
    extra.push(fake(
        Protocol::Tcp,
        Family::V4,
        "0.0.0.0",
        22,
        1111,
        "a.exe",
    ));
    extra.push(fake(
        Protocol::Tcp,
        Family::V4,
        "0.0.0.0",
        6379,
        4321,
        UNKNOWN_PROCESS,
    ));
    let groups = group_entries(&extra, "", PortFilter::All);
    let pids: Vec<u32> = groups.iter().map(|group| group.pid).collect();
    assert_eq!(
        &pids[..6],
        &[1111, 5100, 4200, 6200, 9000, 880],
        "a.exe primero; el desconocido después de los nombrados"
    );
    assert_eq!(
        pids[6], 4321,
        "proceso desconocido al final de los normales"
    );
    assert!(pids[..7].iter().all(|pid| !is_protected_pid(*pid)));
    let mut protegidos = pids[7..].to_vec();
    protegidos.sort_unstable();
    assert_eq!(protegidos, vec![0, 4, own]);
    assert_eq!(pids.last(), Some(&0), "System Idle Process es el último");
}

#[test]
fn filtros_todos_tcp_udp() {
    let entries = base_entries();
    let total =
        |groups: &[PortGroup<'_>]| -> usize { groups.iter().map(|g| g.entries.len()).sum() };
    let all = group_entries(&entries, "", PortFilter::All);
    assert_eq!(total(&all), 9);
    assert_eq!(all.len(), 6);

    let tcp = group_entries(&entries, "", PortFilter::Tcp);
    assert_eq!(total(&tcp), 5);
    assert_eq!(
        tcp.iter().map(|group| group.pid).collect::<Vec<_>>(),
        vec![5100, 4200, 6200, 880],
        "System y Spotify solo tienen UDP: no aparecen"
    );
    assert!(tcp.iter().all(|group| {
        group
            .entries
            .iter()
            .all(|entry| entry.protocol == Protocol::Tcp)
    }));
    // node.exe tenía TCP y UDP: con filtro TCP solo queda su 8080.
    let node = tcp.iter().find(|group| group.pid == 4200).unwrap();
    assert_eq!(
        node.entries
            .iter()
            .map(|entry| (entry.port, entry.protocol))
            .collect::<Vec<_>>(),
        vec![(8080, Protocol::Tcp)]
    );

    let udp = group_entries(&entries, "", PortFilter::Udp);
    assert_eq!(total(&udp), 4);
    assert_eq!(
        udp.iter().map(|group| group.pid).collect::<Vec<_>>(),
        vec![4200, 9000, 4]
    );
    assert!(udp.iter().all(|group| {
        group
            .entries
            .iter()
            .all(|entry| entry.protocol == Protocol::Udp)
    }));

    // Búsqueda y filtro incompatibles: ningún grupo.
    assert!(group_entries(&entries, "system", PortFilter::Tcp).is_empty());
    assert_eq!(group_entries(&entries, "spotify", PortFilter::Tcp).len(), 0);

    // Índices de la región FILTER.
    assert_eq!(PortFilter::All.index(), 0);
    assert_eq!(PortFilter::Tcp.index(), 1);
    assert_eq!(PortFilter::Udp.index(), 2);
    assert_eq!(PortFilter::from_index(0), Some(PortFilter::All));
    assert_eq!(PortFilter::from_index(1), Some(PortFilter::Tcp));
    assert_eq!(PortFilter::from_index(2), Some(PortFilter::Udp));
    assert_eq!(PortFilter::from_index(3), None);
    assert_eq!(PortFilter::COUNT, 3);

    // Panel: clic en los chips filtra, reinicia scroll y conserva el seguro ante caducados.
    let _textos = TextosNuevos::set();
    let mut panel = panel_with(base_entries());
    let Some(hitmap) = render(&mut panel, &Theme::dark(), CANVAS, true) else {
        return;
    };
    assert_eq!(
        hitmap.hit(
            center(filter_rect(&panel, 1)).0,
            center(filter_rect(&panel, 1)).1
        ),
        Some(FILTER)
    );
    panel.click(
        center(filter_rect(&panel, 1)).0,
        center(filter_rect(&panel, 1)).1,
    );
    assert_eq!(panel.filter(), PortFilter::Tcp);
    assert_eq!(panel.visible_entries().len(), 5);
    assert_eq!(panel.count_summary(), "Mostrando 5 de 9 · 4 procesos");
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    panel.click(
        center(filter_rect(&panel, 2)).0,
        center(filter_rect(&panel, 2)).1,
    );
    assert_eq!(panel.filter(), PortFilter::Udp);
    assert_eq!(panel.count_summary(), "Mostrando 4 de 9 · 3 procesos");
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    panel.click(
        center(filter_rect(&panel, 0)).0,
        center(filter_rect(&panel, 0)).1,
    );
    assert_eq!(panel.filter(), PortFilter::All);
    assert_eq!(panel.count_summary(), "9 puertos · 6 procesos");
    // set_filter directo también limpia confirmación y scroll.
    panel.list.scroll = 40.0;
    panel.confirm = Some(PendingKill {
        pid: 4200,
        at: Instant::now(),
    });
    panel.set_filter(PortFilter::Udp);
    assert_eq!(panel.filter(), PortFilter::Udp);
    assert_eq!(panel.list.scroll, 0.0);
    assert!(panel.pending_kill().is_none());
}

#[test]
fn busqueda_por_proceso_puerto_pid_y_direccion() {
    let mut entries = base_entries();
    entries.push(fake(
        Protocol::Tcp,
        Family::V4,
        "127.0.0.1",
        9999,
        7777,
        "Café.exe",
    ));
    let pids = |query: &str| -> Vec<u32> {
        filter_entries(&entries, query)
            .iter()
            .map(|entry| entry.pid)
            .collect()
    };
    assert_eq!(pids("").len(), entries.len());
    assert_eq!(pids("   ").len(), entries.len(), "consulta vacía = todo");
    assert_eq!(pids("8080"), vec![4200]);
    assert_eq!(pids("127.0.0.1"), vec![6200, 4200, 7777], "por dirección");
    assert_eq!(
        pids("0.0.0.0"),
        vec![4, 880, 4, 4200, 880],
        "por dirección comodín"
    );
    assert_eq!(pids("5100"), vec![5100], "por PID");
    assert_eq!(pids("MYSQLD"), vec![5100], "sin distinguir mayúsculas");
    assert_eq!(pids("cafe"), vec![7777], "sin distinguir tildes");
    assert_eq!(pids("CAFÉ"), vec![7777]);
    assert_eq!(pids("udp"), vec![4, 9000, 4, 4200], "por protocolo");
    assert_eq!(pids("ipv6"), vec![9000, 5100], "por familia");
    assert_eq!(pids("::"), vec![9000, 5100], "dirección IPv6");
    assert_eq!(pids("[::]:3306"), vec![5100], "extremo completo");
    assert_eq!(
        pids("tcp 8080"),
        vec![4200],
        "todas las palabras deben aparecer"
    );
    assert_eq!(pids("udp 1900"), vec![9000]);
    assert!(pids("udp 8080").is_empty());
    assert_eq!(pids("node 8080"), vec![4200], "varias palabras");
    assert!(pids("no-existe").is_empty());
    assert_eq!(
        normalize_query("Configuración ÁÉÍÓÚÜÑ"),
        "configuracion aeiouun"
    );
    assert_eq!(normalize_query("ÁÉÍÓÚÜÑÇ"), "aeiouunc");

    let spotify = entries.iter().find(|entry| entry.pid == 9000).unwrap();
    assert!(search_matches(spotify, "spot"));
    assert!(search_matches(spotify, "1900 udp"));
    assert!(!search_matches(spotify, "1900 tcp"));
    let unknown = fake(
        Protocol::Udp,
        Family::V4,
        "0.0.0.0",
        137,
        1234,
        UNKNOWN_PROCESS,
    );
    assert!(search_matches(&unknown, "desconocido"));
    assert!(search_matches(&unknown, "1234"));

    // La búsqueda se aplica antes de agrupar: si coincide un puerto, el grupo muestra solo ese.
    let groups = group_entries(&entries, "svchost", PortFilter::All);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].pid, 880);
    assert_eq!(groups[0].entries.len(), 2);
    let groups = group_entries(&entries, "9229", PortFilter::All);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].pid, 4200);
    assert_eq!(
        groups[0]
            .entries
            .iter()
            .map(|entry| entry.port)
            .collect::<Vec<_>>(),
        vec![9229]
    );

    // En el panel, buscar reduce grupos y filas hijas y el contador lo refleja.
    let _textos = TextosNuevos::set();
    let mut panel = panel_with(base_entries());
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(panel.paste("svchost"));
    assert_eq!(panel.visible_entries().len(), 2);
    assert_eq!(panel.count_summary(), "Mostrando 2 de 9 · 1 proceso");
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(group_pids(&panel), vec![880]);
    assert_eq!(child_regions(&panel, 880).len(), 2);
    // Con texto aparece la × y su clic limpia la búsqueda.
    let clear = find_region(&panel, CLEAR, None).expect("× con texto");
    panel.click(center(clear).0, center(clear).1);
    assert_eq!(panel.visible_entries().len(), 9);
    assert_eq!(panel.count_summary(), "9 puertos · 6 procesos");

    // Sin coincidencias no hay grupos ni filas hijas.
    assert!(panel.paste("no-existe-xyz"));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(panel.layout.is_empty());
    assert!(
        panel
            .hits
            .regions
            .iter()
            .all(|region| region.id != GROUP && region.id != ROW && region.id != KILL)
    );
}

#[test]
fn contador_y_plurales() {
    let _textos = TextosNuevos::set();
    assert_eq!(plural_ports(1), "1 puerto");
    assert_eq!(plural_ports(0), "0 puertos");
    assert_eq!(plural_ports(3), "3 puertos");
    assert_eq!(plural_processes(1), "1 proceso");
    assert_eq!(plural_processes(2), "2 procesos");

    let mut panel = panel_with(base_entries());
    assert_eq!(panel.count_summary(), "9 puertos · 6 procesos");
    panel.paste("node");
    assert_eq!(panel.count_summary(), "Mostrando 2 de 9 · 1 proceso");
    panel.set_filter(PortFilter::Tcp);
    assert_eq!(panel.count_summary(), "Mostrando 1 de 9 · 1 proceso");

    let mut one = panel_with(vec![fake(
        Protocol::Tcp,
        Family::V4,
        "127.0.0.1",
        8080,
        4200,
        "node.exe",
    )]);
    assert_eq!(one.count_summary(), "1 puerto · 1 proceso");
    one.paste("8080");
    assert_eq!(one.count_summary(), "Mostrando 1 de 1 · 1 proceso");

    let empty = panel_with(Vec::new());
    assert_eq!(empty.count_summary(), "0 puertos · 0 procesos");
}

#[test]
fn confirmacion_de_dos_clics_cierra_solo_al_segundo() {
    let _textos = TextosNuevos::set();
    static KILLED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static SAMPLES: AtomicUsize = AtomicUsize::new(0);
    fn killer(pid: u32) -> std::result::Result<(), KillError> {
        KILLED.lock().unwrap().push(pid);
        Ok(())
    }
    fn sampler() -> Vec<PortEntry> {
        SAMPLES.fetch_add(1, Ordering::SeqCst);
        let killed = KILLED.lock().unwrap();
        base_entries()
            .into_iter()
            .filter(|entry| !killed.contains(&entry.pid))
            .collect()
    }
    KILLED.lock().unwrap().clear();
    SAMPLES.store(0, Ordering::SeqCst);

    let mut panel = panel_with(base_entries());
    panel.sample = sampler;
    panel.kill = killer;
    panel.refresh();
    assert_eq!(
        SAMPLES.load(Ordering::SeqCst),
        1,
        "refresh usa el muestreador"
    );
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }

    let (x, y) = center(kill_rect(&panel, 4200));
    assert_eq!(panel.hits.hit(x, y).map(|region| region.id), Some(KILL));
    assert!(panel.mouse_move(x, y));
    assert_eq!(panel.hover, Some((KILL, 4200)));
    assert!(!panel.mouse_move(x, y), "mismo hover no cambia");
    assert!(panel.mouse_move(2.0, 2.0));
    assert_eq!(panel.hover, None);

    // Primer clic: solo queda pendiente; no pliega ni mata.
    assert_eq!(panel.click(x, y), None);
    assert_eq!(panel.pending_kill(), Some(4200));
    assert_eq!(panel.selected_pid(), Some(4200));
    assert!(!panel.is_collapsed(4200));
    assert!(KILLED.lock().unwrap().is_empty(), "el primer clic no mata");
    assert!(panel.notice.is_none());

    // En confirmación aparece «Cancelar» y la acción sigue siendo KILL.
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(find_region(&panel, KILL_CANCEL, Some(4200)).is_some());
    let (kx, ky) = center(kill_rect(&panel, 4200));
    assert_eq!(panel.hits.hit(kx, ky).map(|region| region.id), Some(KILL));

    // Segundo clic: mata, refresca y deja aviso humano de éxito.
    assert_eq!(panel.click(kx, ky), None);
    assert_eq!(*KILLED.lock().unwrap(), vec![4200]);
    assert!(panel.pending_kill().is_none());
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 2, "refresca tras cerrar");
    assert_eq!(panel.entries.len(), base_entries().len() - 2);
    assert!(!panel.entries.iter().any(|entry| entry.pid == 4200));
    assert_eq!(
        panel.selected_pid(),
        None,
        "la selección del PID muerto se limpia"
    );
    match panel.notice.as_ref().map(|notice| &notice.kind) {
        Some(NoticeKind::Killed) => {}
        other => panic!("aviso de éxito esperado, hay {other:?}"),
    }
    let notice = panel.notice.as_ref().unwrap();
    assert!(!notice.is_error());
    assert_eq!(notice.text(), "Proceso cerrado.");
}

#[test]
fn confirmacion_caduca_cancela_y_se_limpia() {
    let _textos = TextosNuevos::set();
    static KILLED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    fn killer(pid: u32) -> std::result::Result<(), KillError> {
        KILLED.lock().unwrap().push(pid);
        Ok(())
    }
    KILLED.lock().unwrap().clear();
    let mut panel = panel_with(base_entries());
    panel.kill = killer;
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (kx, ky) = center(kill_rect(&panel, 4200));

    // Cancelar explícito en la confirmación.
    panel.click(kx, ky);
    assert_eq!(panel.pending_kill(), Some(4200));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let cancel = find_region(&panel, KILL_CANCEL, Some(4200)).expect("Cancelar visible");
    let (cx, cy) = center(cancel);
    assert_eq!(
        panel.hits.hit(cx, cy).map(|region| region.id),
        Some(KILL_CANCEL)
    );
    panel.click(cx, cy);
    assert!(panel.pending_kill().is_none());
    assert_eq!(panel.selected_pid(), Some(4200));
    assert!(KILLED.lock().unwrap().is_empty());

    // Clic en otra fila de grupo: selecciona/pliega esa y limpia el pendiente.
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (gx, gy) = group_point(&panel, 5100);
    panel.click(gx, gy);
    assert!(panel.pending_kill().is_none());
    assert_eq!(panel.selected_pid(), Some(5100));
    assert!(
        panel.is_collapsed(5100),
        "el clic en la fila de grupo pliega"
    );
    assert!(KILLED.lock().unwrap().is_empty());

    // Clic en una fila hija: selecciona su proceso sin plegarlo.
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let children = child_regions(&panel, 4200);
    assert_eq!(children.len(), 2);
    let (rx, ry) = (
        children[0].1.x + 140.0,
        children[0].1.y + children[0].1.h / 2.0,
    );
    assert_eq!(panel.hits.hit(rx, ry).map(|region| region.id), Some(ROW));
    panel.click(rx, ry);
    assert_eq!(panel.selected_pid(), Some(4200));
    assert!(!panel.is_collapsed(4200));
    assert!(panel.pending_kill().is_none());

    // Escape cancela el pendiente y devuelve true; sin nada que cancelar, false.
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (kx, ky) = center(kill_rect(&panel, 4200));
    panel.click(kx, ky);
    assert!(panel.key(0x1B, false, false));
    assert!(panel.pending_kill().is_none());
    assert!(!panel.key(0x1B, false, false));

    // Clic en el buscador también cancela; clic fuera del panel también.
    panel.click(kx, ky);
    let search = find_region(&panel, SEARCH, None).unwrap();
    panel.click(search.x + 40.0, search.y + search.h / 2.0);
    assert!(panel.pending_kill().is_none());
    panel.click(kx, ky);
    panel.click(2.0, 2.0);
    assert!(panel.pending_kill().is_none());

    // Otra acción de cierre reinicia el pendiente (no confirma el PID anterior).
    panel.click(kx, ky);
    let other = center(kill_rect(&panel, 5100));
    panel.click(other.0, other.1);
    assert_eq!(panel.pending_kill(), Some(5100));
    assert!(KILLED.lock().unwrap().is_empty());
    panel.click(other.0, other.1);
    assert_eq!(*KILLED.lock().unwrap(), vec![5100]);

    // La confirmación caduca a los CONFIRM_WINDOW.
    let pending = PendingKill {
        pid: 4200,
        at: Instant::now(),
    };
    assert!(pending.is_active(pending.at));
    assert!(pending.is_active(pending.at + CONFIRM_WINDOW - Duration::from_millis(1)));
    assert!(!pending.is_active(pending.at + CONFIRM_WINDOW));
    assert_eq!(CONFIRM_WINDOW, Duration::from_secs(3));

    KILLED.lock().unwrap().clear();
    let mut panel = panel_with(base_entries());
    panel.kill = killer;
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (kx, ky) = center(kill_rect(&panel, 4200));
    panel.click(kx, ky);
    panel.confirm.as_mut().unwrap().at = Instant::now() - CONFIRM_WINDOW - Duration::from_millis(5);
    panel.click(kx, ky);
    assert!(KILLED.lock().unwrap().is_empty(), "caducado no mata");
    let refreshed = panel.confirm.expect("vuelve a quedar pendiente");
    assert_eq!(refreshed.pid, 4200);
    assert!(refreshed.is_active(Instant::now()));

    // tick limpia una confirmación caducada sin llamar a cerrar.
    panel.confirm.as_mut().unwrap().at = Instant::now() - CONFIRM_WINDOW - Duration::from_millis(5);
    panel.last_sample = Instant::now();
    panel.tick();
    assert!(panel.pending_kill().is_none());
    assert!(KILLED.lock().unwrap().is_empty());
}

#[test]
fn plegado_por_pid_y_se_conserva_tras_refrescar() {
    static SAMPLES: AtomicUsize = AtomicUsize::new(0);
    fn sampler() -> Vec<PortEntry> {
        SAMPLES.fetch_add(1, Ordering::SeqCst);
        base_entries()
    }
    SAMPLES.store(0, Ordering::SeqCst);
    let mut panel = panel_with(base_entries());
    panel.sample = sampler;
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    // Por defecto, todos los grupos desplegados.
    assert_eq!(panel.layout.len(), 6 + 9, "6 grupos y 9 puertos");
    macro_rules! layout_children {
        ($panel:expr, $pid:expr) => {
            $panel
                .layout
                .iter()
                .filter(|row| matches!(row.kind, LayoutKind::Child { .. }) && row.pid == $pid)
                .count()
        };
    }
    assert_eq!(child_regions(&panel, 4200).len(), 2);
    assert_eq!(layout_children!(panel, 880), 2);
    assert_eq!(layout_children!(panel, 4), 2);

    // Clic en la fila de grupo: pliega el PID y no mata ni confirma nada.
    let (gx, gy) = group_point(&panel, 4200);
    panel.click(gx, gy);
    assert!(panel.is_collapsed(4200));
    assert_eq!(panel.selected_pid(), Some(4200));
    assert!(panel.pending_kill().is_none());
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(panel.layout.len(), 6 + 9 - 2);
    assert!(child_regions(&panel, 4200).is_empty());
    assert!(group_pids(&panel).contains(&4200), "el grupo sigue visible");

    // Un grupo de un solo puerto también se pliega.
    let (gx, gy) = group_point(&panel, 5100);
    panel.click(gx, gy);
    assert!(panel.is_collapsed(5100));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(child_regions(&panel, 5100).is_empty());
    assert_eq!(panel.layout.len(), 6 + 9 - 3);

    // Refrescar (manual y por tick) conserva el plegado de los PID que siguen existiendo.
    panel.last_sample = Instant::now();
    panel.refresh();
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 1);
    assert!(panel.is_collapsed(4200));
    assert!(panel.is_collapsed(5100));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(panel.layout.len(), 6 + 9 - 3);
    panel.last_sample = Instant::now() - REFRESH_INTERVAL - Duration::from_millis(1);
    panel.tick();
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 2);
    assert!(panel.is_collapsed(4200));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(child_regions(&panel, 4200).is_empty());

    // La búsqueda no pierde el plegado y, si encuentra el grupo, lo muestra plegado.
    assert!(panel.paste("node"));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(group_pids(&panel), vec![4200]);
    assert!(child_regions(&panel, 4200).is_empty());
    panel.search.edit.clear();
    panel.on_search_changed();
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(
        panel.is_collapsed(4200),
        "el plegado sobrevive a buscar y limpiar"
    );

    // Segundo clic en el grupo: se despliega.
    let (gx, gy) = group_point(&panel, 4200);
    panel.click(gx, gy);
    assert!(!panel.is_collapsed(4200));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(child_regions(&panel, 4200).len(), 2);

    // Si el PID desaparece en un refresco, su plegado se olvida.
    fn sampler_sin_5100() -> Vec<PortEntry> {
        base_entries()
            .into_iter()
            .filter(|entry| entry.pid != 5100)
            .collect()
    }
    assert!(panel.is_collapsed(5100));
    panel.sample = sampler_sin_5100;
    panel.last_sample = Instant::now();
    panel.refresh();
    assert!(!panel.is_collapsed(5100));
    assert_eq!(
        panel.selected_pid(),
        Some(4200),
        "la selección de un PID vivo se conserva"
    );
}

#[test]
fn protegidos_sin_accion_y_con_insignia() {
    let _textos = TextosNuevos::set();
    static KILLED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    fn killer(pid: u32) -> std::result::Result<(), KillError> {
        KILLED.lock().unwrap().push(pid);
        Ok(())
    }
    KILLED.lock().unwrap().clear();
    let own = std::process::id();
    let mut entries = base_entries();
    entries.push(fake(
        Protocol::Tcp,
        Family::V4,
        "127.0.0.1",
        1,
        own,
        "dux.exe",
    ));
    entries.push(fake(
        Protocol::Udp,
        Family::V4,
        "0.0.0.0",
        68,
        0,
        "System Idle Process",
    ));
    let mut panel = panel_with(entries);
    panel.kill = killer;
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    // Todos los KILL visibles son de PIDs no protegidos.
    let kills: Vec<u32> = panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == KILL)
        .map(|region| region.extra as u32)
        .collect();
    assert!(!kills.is_empty(), "hay grupos no protegidos visibles");
    assert!(kills.iter().all(|pid| !is_protected_pid(*pid)));

    // Buscar «system» deja solo los procesos protegidos System (4) e Idle (0).
    assert!(panel.paste("system"));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(group_pids(&panel), vec![4, 0]);
    assert!(
        panel
            .hits
            .regions
            .iter()
            .all(|region| region.id != KILL && region.id != KILL_CANCEL),
        "un PID protegido no registra acción de cierre"
    );
    // Donde iría la acción está la insignia: el clic cae en la fila de grupo y solo pliega.
    let group = group_rect(&panel, 4);
    let (bx, by) = (group.x + group.w - 30.0, group.y + group.h / 2.0);
    assert_eq!(panel.hits.hit(bx, by).map(|region| region.id), Some(GROUP));
    assert!(panel.mouse_move(bx, by));
    assert_eq!(panel.hover, Some((GROUP, 4)));
    panel.click(bx, by);
    assert_eq!(panel.selected_pid(), Some(4));
    assert!(panel.is_collapsed(4));
    assert!(panel.pending_kill().is_none());
    assert!(KILLED.lock().unwrap().is_empty());

    // El propio DUX tampoco tiene acción.
    panel.search.edit.clear();
    panel.on_search_changed();
    assert!(panel.paste("dux"));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(group_pids(&panel), vec![own]);
    assert!(
        panel
            .hits
            .regions
            .iter()
            .all(|region| region.id != KILL && region.id != KILL_CANCEL)
    );
    let group = group_rect(&panel, own);
    panel.click(group.x + group.w - 30.0, group.y + group.h / 2.0);
    assert_eq!(panel.selected_pid(), Some(own));
    assert!(panel.pending_kill().is_none());
    assert!(KILLED.lock().unwrap().is_empty());
}

#[test]
fn errores_humanos_y_aviso_temporal() {
    let _textos = TextosNuevos::set();
    // Los respaldos del sampler son los mensajes humanos nuevos.
    assert_eq!(
        KillError::Denied.fallback(),
        "Acceso denegado: el proceso necesita permisos."
    );
    assert_eq!(KillError::Gone.fallback(), "El proceso ya no existe");
    assert_eq!(
        KillError::Other("0x0000001F".into()).fallback(),
        "No se pudo cerrar el proceso."
    );

    static MODE: AtomicU8 = AtomicU8::new(0);
    static SAMPLES: AtomicUsize = AtomicUsize::new(0);
    fn killer(_pid: u32) -> std::result::Result<(), KillError> {
        match MODE.load(Ordering::SeqCst) {
            0 => Err(KillError::Denied),
            1 => Err(KillError::Gone),
            _ => Err(KillError::Other("0x0000001F".into())),
        }
    }
    fn sampler() -> Vec<PortEntry> {
        SAMPLES.fetch_add(1, Ordering::SeqCst);
        base_entries()
    }
    MODE.store(0, Ordering::SeqCst);
    SAMPLES.store(0, Ordering::SeqCst);
    let mut panel = panel_with(base_entries());
    panel.sample = sampler;
    panel.kill = killer;
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (x, y) = center(kill_rect(&panel, 4200));
    panel.click(x, y);
    panel.click(x, y);
    if render(&mut panel, &Theme::light(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(
        SAMPLES.load(Ordering::SeqCst),
        0,
        "acceso denegado no refresca la lista"
    );
    let notice = panel.notice.as_ref().expect("aviso de error");
    assert!(notice.is_error());
    assert!(matches!(
        &notice.kind,
        NoticeKind::Failed {
            error: KillError::Denied
        }
    ));
    assert_eq!(
        notice.text(),
        "Acceso denegado: el proceso necesita permisos."
    );
    assert!(!notice.text().contains("PID"), "sin PID ni tecnicismos");
    assert!(!notice.text().contains("0x"));

    // El aviso se pinta encima del pie con su botón × y sin invadir el contador.
    let close = find_region(&panel, NOTICE_CLOSE, None).expect("× del aviso");
    let footer_y = CANVAS.1 - 26.0;
    assert!(
        close.y + close.h <= footer_y + 0.01,
        "el aviso no pisa el pie: {close:?}"
    );
    assert!(close.y >= 70.0, "el aviso va bajo la lista: {close:?}");
    let hitmap = render(&mut panel, &Theme::light(), CANVAS, true);
    if let Some(hitmap) = hitmap {
        let (cx, cy) = center(close);
        assert_eq!(hitmap.hit(cx, cy), Some(NOTICE_CLOSE));
    }
    panel.click(center(close).0, center(close).1);
    assert!(panel.notice.is_none(), "la × descarta el aviso");

    // El aviso caduca solo con NOTICE_WINDOW.
    panel.set_error("Fallo externo");
    assert!(panel.notice.as_ref().unwrap().is_error());
    assert_eq!(panel.notice.as_ref().unwrap().text(), "Fallo externo");
    panel.notice.as_mut().unwrap().at = Instant::now() - NOTICE_WINDOW - Duration::from_millis(1);
    panel.last_sample = Instant::now();
    panel.tick();
    assert!(panel.notice.is_none());
    assert_eq!(NOTICE_WINDOW, Duration::from_secs(5));

    // «Ya no existe» refresca para quitar el grupo obsoleto y muestra su mensaje.
    MODE.store(1, Ordering::SeqCst);
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (x, y) = center(kill_rect(&panel, 4200));
    panel.click(x, y);
    panel.click(x, y);
    assert_eq!(
        SAMPLES.load(Ordering::SeqCst),
        1,
        "si ya no existe se refresca"
    );
    let notice = panel.notice.as_ref().expect("aviso de error");
    assert!(matches!(
        &notice.kind,
        NoticeKind::Failed {
            error: KillError::Gone
        }
    ));
    assert_eq!(notice.text(), "El proceso ya no existe");

    // Otro fallo Win32: mensaje genérico; el código va al log, no al aviso.
    MODE.store(2, Ordering::SeqCst);
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let (x, y) = center(kill_rect(&panel, 4200));
    panel.click(x, y);
    panel.click(x, y);
    let notice = panel.notice.as_ref().expect("aviso de error");
    assert!(
        matches!(&notice.kind, NoticeKind::Failed { error } if matches!(error, KillError::Other(_)))
    );
    assert_eq!(notice.text(), "No se pudo cerrar el proceso.");
    assert!(!notice.text().contains("0x"), "sin código Win32 a la vista");
    // Escape descarta el aviso.
    assert!(panel.key(0x1B, false, false));
    assert!(panel.notice.is_none());
}

#[test]
fn regiones_coherentes_en_640x358_y_608x284_oscuro_y_claro() {
    let _textos = TextosNuevos::set();
    for theme in [Theme::dark(), Theme::light()] {
        for size in [CANVAS, CANVAS_SMALL] {
            let mut panel = panel_with(base_entries());
            let Some(hitmap) = render(&mut panel, &theme, size, true) else {
                return;
            };
            let regions = hitmap.regions();
            assert!(regions.iter().any(|region| region.id == SEARCH));
            assert!(regions.iter().any(|region| region.id == REFRESH));
            assert!(regions.iter().any(|region| region.id == GROUP));
            assert!(regions.iter().any(|region| region.id == ROW));
            assert!(
                regions.iter().all(|region| region.id != CLEAR),
                "sin texto no hay ×"
            );
            for region in regions {
                assert!(
                    region.rect.x >= -0.01 && region.rect.y >= -0.01,
                    "{region:?} fuera por arriba o izquierda en {size:?}"
                );
                assert!(
                    region.rect.x + region.rect.w <= size.0 + 0.01
                        && region.rect.y + region.rect.h <= size.1 + 0.01,
                    "{region:?} se sale de {size:?}"
                );
                assert!(region.rect.w > 0.0 && region.rect.h > 0.0);
            }

            // Cabecera: buscador a la izquierda, Actualizar a la derecha, sin solaparse.
            let search = find_region(&panel, SEARCH, None).unwrap();
            let refresh = find_region(&panel, REFRESH, None).unwrap();
            assert!(search.x + search.w <= refresh.x, "buscador y Actualizar");
            assert!(refresh.y >= 0.0 && refresh.x + refresh.w <= size.0 - 14.0 + 0.01);

            // Filtros: tres chips ordenados bajo el buscador, sin solaparse.
            let chips: Vec<Rect> = (0..3).map(|index| filter_rect(&panel, index)).collect();
            for pair in chips.windows(2) {
                assert!(pair[0].x + pair[0].w <= pair[1].x + 0.01);
            }
            for chip in &chips {
                assert!(chip.y >= search.y + search.h, "filtros bajo la cabecera");
                assert!(chip.x >= 14.0 && chip.x + chip.w <= size.0 - 14.0 + 0.01);
            }

            // Grupos y filas hijas visibles; el pie queda libre (26 DIP) y la tarjeta
            // termina 4 DIP antes.
            let list_limit = size.1 - 26.0 - 4.0;
            let groups = panel.groups();
            let listed: Vec<u32> = groups.iter().map(|group| group.pid).collect();
            let visible_groups: Vec<Region> = panel
                .hits
                .regions
                .iter()
                .filter(|region| region.id == GROUP)
                .copied()
                .collect();
            assert!(!visible_groups.is_empty(), "debe haber grupos visibles");
            for group in &visible_groups {
                assert!(listed.contains(&(group.extra as u32)));
                assert!(
                    group.rect.y + group.rect.h <= list_limit + 0.01,
                    "grupo {group:?} invade el pie en {size:?}"
                );
                assert!(group.rect.y >= chips[0].y + chips[0].h);
            }
            let mut visible_pids: Vec<u32> = visible_groups
                .iter()
                .map(|group| group.extra as u32)
                .collect();
            visible_pids.sort_unstable();
            visible_pids.dedup();

            // Un KILL por grupo visible no protegido, en su zona derecha y dentro de la lista.
            let kills: Vec<Region> = panel
                .hits
                .regions
                .iter()
                .filter(|region| region.id == KILL)
                .copied()
                .collect();
            let mut kill_pids: Vec<u32> = kills.iter().map(|kill| kill.extra as u32).collect();
            kill_pids.sort_unstable();
            kill_pids.dedup();
            let unprotected: Vec<u32> = visible_pids
                .iter()
                .copied()
                .filter(|pid| !is_protected_pid(*pid))
                .collect();
            assert!(
                kill_pids.iter().all(|pid| unprotected.contains(pid)),
                "solo hay acción en grupos visibles no protegidos"
            );
            for group in &visible_groups {
                let pid = group.extra as u32;
                // Un grupo completo visible siempre ofrece su acción fantasma; uno cortado
                // por el borde inferior puede no mostrarla si su zona de acción queda fuera.
                if !is_protected_pid(pid) && group.rect.h >= GROUP_H - 0.01 {
                    assert!(
                        kill_pids.contains(&pid),
                        "falta la acción del grupo {pid} en {size:?}"
                    );
                }
            }
            for kill in &kills {
                assert!(!is_protected_pid(kill.extra as u32));
                assert!(
                    kill.rect.x >= 14.0 && kill.rect.x + kill.rect.w <= size.0 - 14.0 + 0.01,
                    "acción dentro de la tarjeta: {kill:?}"
                );
                assert!(
                    kill.rect.y >= chips[0].y + chips[0].h
                        && kill.rect.y + kill.rect.h <= list_limit + 0.01,
                    "acción {kill:?} entre la lista y el pie de {size:?}"
                );
                let group = group_rect(&panel, kill.extra as u32);
                assert!(
                    kill.rect.x > group.x + group.w / 2.0,
                    "la acción va a la derecha de su fila de grupo"
                );
                let (kx, ky) = center(kill.rect);
                assert_eq!(panel.hits.hit(kx, ky).map(|region| region.id), Some(KILL));
            }

            // Filas hijas: cada ROW apunta a una fila del layout de un grupo listado.
            for row in panel.hits.regions.iter().filter(|region| region.id == ROW) {
                let lrow = panel
                    .layout
                    .get(row.extra as usize)
                    .expect("fila del layout vigente");
                assert!(listed.contains(&lrow.pid));
                assert!(row.rect.y + row.rect.h <= list_limit + 0.01);
            }

            // Zonas clicables básicas.
            assert_eq!(
                hitmap.hit(search.x + 20.0, search.y + search.h / 2.0),
                Some(SEARCH)
            );
            assert_eq!(
                hitmap.hit(refresh.x + refresh.w / 2.0, refresh.y + refresh.h / 2.0),
                Some(REFRESH)
            );
            assert_eq!(
                hitmap.hit(center(chips[1]).0, center(chips[1]).1),
                Some(FILTER)
            );
            let first_pid = visible_groups[0].extra as u32;
            assert_eq!(
                hitmap.hit(
                    visible_groups[0].rect.x + 42.0,
                    visible_groups[0].rect.y + 10.0
                ),
                Some(GROUP)
            );
            assert_ne!(first_pid, 0);
            assert_eq!(hitmap.hit(4.0, 4.0), None);

            if size == CANVAS_SMALL {
                assert!(
                    visible_groups.len() >= 2,
                    "en 608x284 caben al menos dos grupos: {}",
                    visible_groups.len()
                );
            }
        }
    }
}

#[test]
fn hover_en_grupo_hijo_filtro_y_accion() {
    let _textos = TextosNuevos::set();
    let mut panel = panel_with(base_entries());
    let Some(hitmap) = render(&mut panel, &Theme::dark(), CANVAS, true) else {
        return;
    };
    // Fila de grupo (lado izquierdo).
    let group = group_rect(&panel, 5100);
    let (gx, gy) = (group.x + 42.0, group.y + group.h / 2.0);
    assert!(panel.mouse_move(gx, gy));
    assert_eq!(panel.hover, Some((GROUP, 5100)));
    assert!(!panel.mouse_move(gx, gy), "mismo hover no cambia");
    // Acción fantasma: solo existe como geometría hasta que el puntero llega.
    let (kx, ky) = center(kill_rect(&panel, 4200));
    assert!(panel.mouse_move(kx, ky));
    assert_eq!(panel.hover, Some((KILL, 4200)));
    // Fila hija de node.exe (PID 4200): su índice de layout resuelve el PID.
    let children = child_regions(&panel, 4200);
    assert_eq!(children.len(), 2);
    let child = children[0].1;
    assert!(panel.mouse_move(child.x + 140.0, child.y + child.h / 2.0));
    let (id, extra) = panel.hover.expect("hover en fila hija");
    assert_eq!(id, ROW);
    assert_eq!(panel.layout[extra as usize].pid, 4200);
    // Chips, Actualizar y clear.
    let chip = center(filter_rect(&panel, 2));
    assert!(panel.mouse_move(chip.0, chip.1));
    assert_eq!(panel.hover, Some((FILTER, 2)));
    let refresh = center(find_region(&panel, REFRESH, None).unwrap());
    assert!(panel.mouse_move(refresh.0, refresh.1));
    assert_eq!(panel.hover, Some((REFRESH, 0)));
    assert!(panel.mouse_move(2.0, 2.0));
    assert_eq!(panel.hover, None);
    // La región de la acción pertenece a la fila de su grupo.
    let group = group_rect(&panel, 4200);
    let kill = kill_rect(&panel, 4200);
    assert!(kill.y >= group.y && kill.y + kill.h <= group.y + group.h + 0.01);
    // Sin texto no hay ×.
    assert!(find_region(&panel, CLEAR, None).is_none());
    let _ = hitmap;
}

#[test]
fn busqueda_teclado_y_scroll_en_lista_larga() {
    let _textos = TextosNuevos::set();
    let mut panel = panel_with(many_entries(60));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(panel.is_typing());
    assert!(panel.wants_ticks());
    assert_eq!(panel.visible_entries().len(), 60);
    assert_eq!(panel.layout.len(), 120, "60 grupos y 60 hijas");
    let view_h = panel.list_view_h;
    assert!(view_h > CHILD_H * 4.0, "caben varias filas: {view_h}");
    let max_scroll = (panel.content_h - view_h).max(0.0);
    assert!(max_scroll > 0.0);

    // Rueda: una muesca (120) baja 3 filas hijas.
    assert!(!panel.wheel(120), "ya está arriba");
    assert!(panel.wheel(-120));
    assert_eq!(panel.list.scroll, CHILD_H * 3.0);
    assert!(panel.wheel(120));
    assert_eq!(panel.list.scroll, 0.0);
    assert!(!panel.wheel(120));
    assert!(!panel.wheel(0));
    // Un desplazamiento enorme se limita a los extremos de la lista.
    assert!(panel.wheel(i32::MIN));
    assert_eq!(panel.list.scroll, max_scroll);
    assert!(panel.wheel(i32::MAX));
    assert_eq!(panel.list.scroll, 0.0);

    // Flechas: una fila hija por pulsación; Inicio/Fin y RePág/AvPág.
    assert!(panel.key(0x28, false, false));
    assert_eq!(panel.list.scroll, CHILD_H);
    assert!(panel.key(0x26, false, false));
    assert_eq!(panel.list.scroll, 0.0);
    assert!(!panel.key(0x26, false, false), "ya arriba");
    let page = (view_h - CHILD_H).max(CHILD_H);
    assert!(panel.key(0x22, false, false));
    assert_eq!(panel.list.scroll, page.min(max_scroll));
    assert!(panel.key(0x23, false, false));
    assert_eq!(panel.list.scroll, max_scroll);
    assert!(!panel.key(0x23, false, false), "ya al final");
    assert!(panel.key(0x24, false, false));
    assert_eq!(panel.list.scroll, 0.0);
    assert!(!panel.key(0x24, false, false), "ya al inicio");
    assert!(
        !panel.key(0x21, false, false),
        "RePág arriba no cambia nada"
    );
    assert!(panel.key(0x22, false, false));
    assert_eq!(panel.list.scroll, page.min(max_scroll));
    assert!(panel.key(0x21, false, false));
    assert_eq!(panel.list.scroll, 0.0);

    // Escribir vuelve al inicio de la lista y filtra por proceso/puerto.
    assert!(panel.wheel(-120));
    assert_eq!(panel.list.scroll, CHILD_H * 3.0);
    assert!(!panel.char_input('\n'));
    assert!(panel.char_input('z'));
    assert_eq!(
        panel.list.scroll, 0.0,
        "cambiar la búsqueda vuelve al inicio"
    );
    assert!(panel.visible_entries().is_empty());
    assert!(!panel.key(0x28, false, false), "sin filas no hay scroll");
    assert!(!panel.key(0x23, false, false), "sin filas Fin no hace nada");
    assert!(panel.key(0x08, false, false));
    assert_eq!(panel.visible_entries().len(), 60);

    // Seleccionar todo, copiar y pegar reemplazando la selección.
    assert!(panel.paste("app59"));
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("app59"));
    assert!(!panel.key(0x43, true, false), "Ctrl+C lo coordina la app");
    assert!(!panel.key(0x56, true, false), "Ctrl+V lo coordina la app");
    assert!(!panel.paste(""));
    assert!(panel.paste("8020"));
    let visible: Vec<u32> = panel
        .visible_entries()
        .iter()
        .map(|entry| entry.pid)
        .collect();
    assert_eq!(visible, vec![1020], "un puerto de app20.exe");
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(panel.layout.len(), 2, "un grupo y su hija");
    assert_eq!(panel.count_summary(), "Mostrando 1 de 60 · 1 proceso");
    assert!(!panel.key(0x26, false, false));
    assert!(!panel.key(0x22, false, false));

    // El grupo filtrado también se puede plegar.
    let (gx, gy) = group_point(&panel, 1020);
    panel.click(gx, gy);
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(panel.layout.len(), 1, "solo la fila de grupo plegada");
    assert!(child_regions(&panel, 1020).is_empty());

    // Con texto aparece la ×; un clic en ella limpia la búsqueda.
    let clear = find_region(&panel, CLEAR, None).expect("× con texto");
    let (cx, cy) = center(clear);
    assert!(panel.mouse_move(cx, cy));
    assert!(!panel.mouse_move(cx, cy));
    assert_eq!(panel.hover, Some((CLEAR, 0)));
    let hitmap = render(&mut panel, &Theme::dark(), CANVAS, true);
    if let Some(hitmap) = hitmap {
        assert_eq!(
            hitmap.hit(cx, cy),
            Some(CLEAR),
            "la × gana sobre el buscador"
        );
    }
    let search = find_region(&panel, SEARCH, None).unwrap();
    assert_eq!(
        panel.hits.hit(search.x + 6.0, search.y + 6.0).map(|r| r.id),
        Some(SEARCH)
    );
    panel.click(cx, cy);
    assert_eq!(panel.visible_entries().len(), 60);
    assert_eq!(panel.list.scroll, 0.0);
    // Deshacer y rehacer el borrado del buscador.
    assert!(panel.key(0x5A, true, false));
    assert_eq!(panel.visible_entries().len(), 1);
    assert!(panel.key(0x59, true, false));
    assert_eq!(panel.visible_entries().len(), 60);

    // Edición básica: Flecha izquierda, Supr, Flecha derecha y Retroceso.
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(
        panel.hits.regions.iter().all(|region| region.id != CLEAR),
        "sin texto no hay ×"
    );
    assert!(panel.char_input('a'));
    assert!(panel.char_input('b'));
    assert!(panel.key(0x25, false, false));
    assert!(panel.key(0x2E, false, false));
    assert_eq!(panel.search.edit.text(), "a");
    assert!(panel.key(0x27, false, false));
    assert!(panel.key(0x08, false, false));
    assert_eq!(panel.search.edit.text(), "");
    assert!(!panel.key(0x0D, false, false), "Enter no lo usa el panel");
    assert!(!panel.key(0x51, true, false), "Ctrl+Q no lo usa el panel");

    // Tope de filas visuales: 150 procesos de un puerto = 300 filas -> MAX_ROWS.
    let mut huge = panel_with(many_entries(150));
    if render(&mut huge, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(huge.layout.len(), MAX_ROWS);
    assert!(huge.wheel(-120));
    assert!(render(&mut huge, &Theme::dark(), CANVAS, true).is_some());
}

#[test]
fn estados_vacios_y_lista_vacia() {
    let _textos = TextosNuevos::set();
    let mut empty = panel_with(Vec::new());
    let Some(hitmap) = render(&mut empty, &Theme::dark(), CANVAS, true) else {
        return;
    };
    assert!(hitmap.regions().iter().any(|region| region.id == SEARCH));
    assert!(hitmap.regions().iter().any(|region| region.id == REFRESH));
    assert!(hitmap.regions().iter().any(|region| region.id == FILTER));
    assert!(
        empty
            .hits
            .regions
            .iter()
            .all(|region| region.id != GROUP && region.id != ROW)
    );
    assert!(empty.visible_entries().is_empty());
    assert!(empty.layout.is_empty());
    assert!(!empty.wheel(-120));
    assert!(!empty.key(0x28, false, false));
    assert_eq!(empty.count_summary(), "0 puertos · 0 procesos");
    let _ = empty.click(100.0, 100.0);

    // Filtro sin resultados (sin búsqueda): estado vacío limpio y contador «Mostrando».
    let mut filtered = panel_with(vec![fake(
        Protocol::Tcp,
        Family::V4,
        "127.0.0.1",
        8080,
        4200,
        "node.exe",
    )]);
    filtered.set_filter(PortFilter::Udp);
    if render(&mut filtered, &Theme::light(), CANVAS_SMALL, true).is_none() {
        return;
    }
    assert!(filtered.layout.is_empty());
    assert!(
        filtered
            .hits
            .regions
            .iter()
            .all(|region| region.id != GROUP && region.id != ROW && region.id != KILL)
    );
    assert_eq!(filtered.count_summary(), "Mostrando 0 de 1 · 0 procesos");

    // Vacío en tamaño pequeño y en ventana.
    let mut empty_small = panel_with(Vec::new());
    assert!(render(&mut empty_small, &Theme::light(), CANVAS_SMALL, true).is_some());
    let mut empty_window = panel_with(Vec::new());
    assert!(render(&mut empty_window, &Theme::dark(), (760.0, 480.0), false).is_some());
}

#[test]
fn iconos_reales_y_cache_por_ruta() {
    let exe = std::env::current_exe().expect("ruta del ejecutable de pruebas");
    let mut entries = base_entries();
    // node.exe (PID 4200) es visible en el primer pantallazo y tiene dos puertos.
    let node_index = entries[6].pid;
    assert_eq!(node_index, 4200);
    for entry in entries.iter_mut().filter(|entry| entry.pid == 4200) {
        entry.path = Some(exe.clone());
    }
    let mut panel = panel_with(entries);
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(
        panel.icons.len(),
        1,
        "un icono por proceso dibujado con ruta"
    );
    let icon = panel.icons.get(&exe).expect("icono cacheado por ruta");
    if let Some(bytes) = icon {
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG válido");
    }
    let count = panel.icons.len();
    if render(&mut panel, &Theme::light(), CANVAS, true).is_none() {
        return;
    }
    assert_eq!(
        panel.icons.len(),
        count,
        "la caché no se duplica entre dibujos"
    );
    assert!(panel.icons.len() <= ICON_CACHE_LIMIT);
    // Una entrada con proceso desconocido usa la ficha con inicial sin fallar.
    for entry in panel.entries.iter_mut().filter(|entry| entry.pid == 4200) {
        entry.process = UNKNOWN_PROCESS.to_string();
    }
    assert!(render(&mut panel, &Theme::dark(), CANVAS, true).is_some());
}

#[test]
fn dibujo_en_ventana_y_tamanos_pequenos_no_falla() {
    let _textos = TextosNuevos::set();
    let mut panel = panel_with(base_entries());
    let Some(hitmap) = render(&mut panel, &Theme::dark(), (760.0, 480.0), false) else {
        return;
    };
    assert!(hitmap.regions().iter().any(|region| region.id == SEARCH));
    assert!(hitmap.regions().iter().any(|region| region.id == REFRESH));
    assert!(hitmap.regions().iter().any(|region| region.id == FILTER));
    assert!(hitmap.regions().iter().any(|region| region.id == GROUP));
    assert!(hitmap.regions().iter().any(|region| region.id == KILL));
    for region in panel.hits.regions.iter() {
        assert!(region.rect.x >= 0.0 && region.rect.y >= 0.0);
        assert!(region.rect.x + region.rect.w <= 760.0 + 0.01);
        assert!(region.rect.y + region.rect.h <= 480.0 + 0.01);
    }
    // Tema claro en ventana.
    assert!(render(&mut panel, &Theme::light(), (700.0, 420.0), false).is_some());
    // Tamaños demasiado pequeños: se sale sin pintar ni fallar.
    assert!(render(&mut panel, &Theme::dark(), (240.0, 200.0), false).is_some());
    assert!(panel.hits.regions.is_empty());
    assert!(render(&mut panel, &Theme::dark(), (200.0, 120.0), true).is_some());
    assert!(panel.hits.regions.is_empty());
    // Ventana con búsqueda sin resultados y con aviso.
    panel.paste("no-existe");
    panel.set_error("Error de prueba");
    assert!(render(&mut panel, &Theme::dark(), (760.0, 480.0), false).is_some());
    assert!(find_region(&panel, NOTICE_CLOSE, None).is_some());
    assert!(panel.hits.regions.iter().all(|region| region.id != GROUP));
}

#[test]
fn mouse_move_y_click_sin_dibujo_no_entran_en_panico() {
    let mut panel = PortsPanel::bare();
    assert_eq!(panel.click(10.0, 10.0), None);
    assert!(!panel.mouse_move(10.0, 10.0));
    assert!(!panel.wheel(-120));
    assert!(!panel.key(0x28, false, false));
    assert!(!panel.char_input('\n'));
    assert!(!panel.paste(""));
    assert!(panel.copy().is_none());
    assert!(panel.entries().is_empty());
    assert!(panel.visible_entries().is_empty());
    assert!(panel.groups().is_empty());
    assert_eq!(panel.selected_pid(), None);
    assert_eq!(panel.pending_kill(), None);
}

/// Capturas reales de la ronda 16: `cargo test -p dux-ports -- --ignored captura_puertos_r16`.
/// Escribe en `capturas-ports-r16` la lista agrupada (oscuro/claro), búsqueda, filtros,
/// hover y confirmación de cierre, proceso protegido, avisos y estados vacíos.
#[test]
#[ignore = "genera capturas PNG en capturas-ports-r16"]
fn captura_puertos_r16() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _textos = TextosNuevos::set();
    let out_dir = PathBuf::from(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-ports-r16");
    std::fs::create_dir_all(&out_dir).expect("crear carpeta de capturas");
    let scale = 2.0_f32;
    let root = std::env::var_os("SystemRoot").map(PathBuf::from);

    let save = |name: &str, theme: &Theme, panel: &mut PortsPanel, island: bool| {
        let target = BitmapTarget::new(
            (CANVAS.0 * scale).round() as u32,
            (CANVAS.1 * scale).round() as u32,
        )
        .expect("bitmap de captura");
        let dwrite = dwrite_factory().expect("DirectWrite");
        target
            .draw(|rt| {
                paint_target(rt, &dwrite, scale, |painter| {
                    painter.clear(theme.window);
                    if island {
                        // Simula la isla: vidrio redondeado de 640x358 y contenido real de 608x284.
                        let glass = Rect::new(0.0, 0.0, CANVAS.0, CANVAS.1);
                        painter.rounded_rect(glass, 28.0, theme.surface)?;
                        painter.round_rect_stroke(glass, 28.0, 1.0, theme.border)?;
                        painter.with_translate(16.0, 64.0, |painter| {
                            panel.draw_embedded(painter, theme, CANVAS_SMALL)
                        })
                    } else {
                        panel.draw_embedded(painter, theme, CANVAS)
                    }
                })
            })
            .expect("dibujo de captura");
        target.save_png(&out_dir.join(name)).expect("guardar PNG");
    };

    let demo = || -> Vec<PortEntry> {
        let exe = |relative: &str| root.as_ref().map(|base| base.join(relative));
        vec![
            fake(Protocol::Udp, Family::V4, "0.0.0.0", 53, 4, "System"),
            fake(Protocol::Tcp, Family::V4, "0.0.0.0", 135, 4, "System"),
            fake(Protocol::Udp, Family::V4, "0.0.0.0", 5353, 4, "System"),
            PortEntry {
                path: exe("System32\\svchost.exe"),
                ..fake(
                    Protocol::Tcp,
                    Family::V4,
                    "0.0.0.0",
                    135,
                    3948,
                    "svchost.exe",
                )
            },
            PortEntry {
                path: exe("System32\\svchost.exe"),
                ..fake(Protocol::Tcp, Family::V6, "[::]", 135, 3948, "svchost.exe")
            },
            PortEntry {
                path: exe("System32\\svchost.exe"),
                ..fake(
                    Protocol::Udp,
                    Family::V4,
                    "0.0.0.0",
                    5040,
                    3948,
                    "svchost.exe",
                )
            },
            PortEntry {
                path: exe("explorer.exe"),
                ..fake(
                    Protocol::Udp,
                    Family::V4,
                    "0.0.0.0",
                    5353,
                    1412,
                    "explorer.exe",
                )
            },
            PortEntry {
                path: exe("explorer.exe"),
                ..fake(
                    Protocol::Udp,
                    Family::V4,
                    "0.0.0.0",
                    5355,
                    1412,
                    "explorer.exe",
                )
            },
            PortEntry {
                path: exe("System32\\cmd.exe"),
                ..fake(Protocol::Tcp, Family::V4, "0.0.0.0", 8080, 4200, "cmd.exe")
            },
            PortEntry {
                path: exe("System32\\cmd.exe"),
                ..fake(
                    Protocol::Tcp,
                    Family::V4,
                    "127.0.0.1",
                    9229,
                    4200,
                    "cmd.exe",
                )
            },
            PortEntry {
                path: exe("System32\\PING.EXE"),
                ..fake(Protocol::Tcp, Family::V6, "[::]", 3306, 5100, "PING.EXE")
            },
            fake(Protocol::Udp, Family::V6, "[::]", 1900, 9000, "Spotify.exe"),
            fake(
                Protocol::Tcp,
                Family::V4,
                "0.0.0.0",
                6379,
                4321,
                UNKNOWN_PROCESS,
            ),
        ]
    };

    // 01-02: lista agrupada (oscuro y claro) a 640x358.
    for (name, theme) in [
        ("01-lista-agrupada-oscuro.png", Theme::dark()),
        ("02-lista-agrupada-claro.png", Theme::light()),
    ] {
        let mut panel = panel_with(demo());
        save(name, &theme, &mut panel, false);
    }

    // 03: búsqueda filtrando por proceso (svchost.exe con sus 3 puertos).
    let mut panel = panel_with(demo());
    panel.paste("svchost");
    save(
        "03-busqueda-svchost-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    // 04-05: filtros UDP (oscuro) y TCP (claro), activados con clic real en el chip.
    let mut panel = panel_with(demo());
    save("tmp.png", &Theme::dark(), &mut panel, false);
    panel.click(
        center(filter_rect(&panel, 2)).0,
        center(filter_rect(&panel, 2)).1,
    );
    save(
        "04-filtro-udp-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    let mut panel = panel_with(demo());
    save("tmp.png", &Theme::light(), &mut panel, false);
    panel.click(
        center(filter_rect(&panel, 1)).0,
        center(filter_rect(&panel, 1)).1,
    );
    save(
        "05-filtro-tcp-claro.png",
        &Theme::light(),
        &mut panel,
        false,
    );

    // 06: hover con «Cerrar proceso» en svchost.exe (visible tras filtrar TCP+UDP? usar búsqueda).
    let mut panel = panel_with(demo());
    panel.paste("svchost");
    save("tmp.png", &Theme::dark(), &mut panel, false);
    let (kx, ky) = center(kill_rect(&panel, 3948));
    panel.mouse_move(kx, ky);
    save(
        "06-hover-cerrar-proceso-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    // 07: confirmación «¿Cerrar proceso?» + Cancelar (primer clic, sin cerrar nada).
    let mut panel = panel_with(demo());
    panel.kill = |_pid| Err(KillError::Denied);
    panel.paste("svchost");
    save("tmp.png", &Theme::dark(), &mut panel, false);
    let (kx, ky) = center(kill_rect(&panel, 3948));
    panel.click(kx, ky);
    save(
        "07-confirmacion-cerrar-proceso-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    // 08: aviso humano de acceso denegado tras confirmar (el runner falso devuelve Denied).
    // El segundo clic cae sobre el propio botón «¿Cerrar proceso?», ya en su sitio definitivo.
    let (cx, cy) = center(kill_rect(&panel, 3948));
    panel.click(cx, cy);
    save(
        "08-aviso-acceso-denegado-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    // 09: proceso protegido con insignia «Protegido» (System, PID 4).
    let mut panel = panel_with(demo());
    panel.paste("system");
    save(
        "09-protegido-system-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    // 10: estado vacío por búsqueda sin coincidencias.
    let mut panel = panel_with(demo());
    panel.paste("zzz");
    save(
        "10-vacio-busqueda-oscuro.png",
        &Theme::dark(),
        &mut panel,
        false,
    );

    // 11: lista vacía (sin puertos en escucha), tema claro.
    let mut panel = panel_with(Vec::new());
    save(
        "11-sin-puertos-claro.png",
        &Theme::light(),
        &mut panel,
        false,
    );

    // 12-13: isla real de 608x284 dentro del vidrio de 640x358.
    let mut panel = panel_with(demo());
    save(
        "12-isla-608x284-oscuro.png",
        &Theme::dark(),
        &mut panel,
        true,
    );
    let mut panel = panel_with(demo());
    save(
        "13-isla-608x284-claro.png",
        &Theme::light(),
        &mut panel,
        true,
    );
    let _ = std::fs::remove_file(out_dir.join("tmp.png"));
}

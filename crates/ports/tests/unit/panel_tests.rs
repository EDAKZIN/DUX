use super::*;
use crate::sampler::Family;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

const CANVAS: (f32, f32) = (640.0, 358.0);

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

/// Entradas de ejemplo ya ordenadas por puerto; incluye PID 4 (System) con dos filas.
fn base_entries() -> Vec<PortEntry> {
    vec![
        fake(Protocol::Udp, Family::V4, "0.0.0.0", 53, 4, "System"),
        fake(
            Protocol::Tcp,
            Family::V4,
            "0.0.0.0",
            135,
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

fn row_rect(panel: &PortsPanel, pid: u32) -> Rect {
    panel
        .hits
        .regions
        .iter()
        .find(|region| region.id == ROW && region.extra == u64::from(pid))
        .map(|region| region.rect)
        .expect("fila visible del PID")
}

fn kill_rect(panel: &PortsPanel, pid: u32) -> Rect {
    panel
        .hits
        .regions
        .iter()
        .rev()
        .find(|region| region.id == KILL && region.extra == u64::from(pid))
        .map(|region| region.rect)
        .expect("botón Terminar del PID")
}

#[test]
fn filtro_por_puerto_pid_proceso_y_direccion() {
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
            .map(|e| e.pid)
            .collect()
    };
    assert_eq!(pids("").len(), entries.len());
    assert_eq!(pids("   ").len(), entries.len(), "consulta vacía = todo");
    assert_eq!(pids("8080"), vec![4200]);
    assert_eq!(pids("127.0.0.1"), vec![6200, 7777], "por dirección");
    assert_eq!(
        pids("0.0.0.0"),
        vec![4, 880, 4, 4200],
        "por dirección comodín"
    );
    assert_eq!(pids("5100"), vec![5100], "por PID");
    assert_eq!(pids("MYSQLD"), vec![5100], "sin distinguir mayúsculas");
    assert_eq!(pids("cafe"), vec![7777], "sin distinguir tildes");
    assert_eq!(pids("CAFÉ"), vec![7777]);
    assert_eq!(pids("udp"), vec![4, 9000, 4], "por protocolo");
    assert_eq!(pids("ipv6"), vec![9000, 5100], "por familia");
    assert_eq!(pids("::"), vec![9000, 5100], "dirección IPv6");
    assert_eq!(pids("[::]:3306"), vec![5100], "extremo completo");
    assert_eq!(
        pids("tcp 8080"),
        vec![4200],
        "todas las palabras deben aparecer"
    );
    assert_eq!(pids("udp 1900"), vec![9000]);
    assert!(
        pids("udp 8080").is_empty(),
        "una palabra que no está en la entrada descarta"
    );
    assert_eq!(pids("node 8080"), vec![4200], "varias palabras");
    assert!(pids("no-existe").is_empty());
    assert!(normalize_query("Configuración ÁÉÍÓÚÜÑ").starts_with("configuracion"));
    assert_eq!(normalize_query("ÁÉÍÓÚÜÑÇ"), "aeiouunc");

    // `search_matches` coincide con `filter_entries`.
    let spotify = entries.iter().find(|e| e.pid == 9000).unwrap();
    assert!(search_matches(spotify, "spot"));
    assert!(search_matches(spotify, "1900 udp"));
    assert!(!search_matches(spotify, "1900 tcp"));
    // Los procesos sin nombre se buscan como «proceso desconocido».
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
}

#[test]
fn formato_de_endpoint_y_recuento() {
    let entries = base_entries();
    assert_eq!(entries[0].endpoint(), "0.0.0.0:53");
    assert_eq!(entries[2].endpoint(), "[::]:1900");
    assert_eq!(entries[5].endpoint(), "127.0.0.1:5432");
    let all = filter_entries(&entries, "");
    assert_eq!(summarize(&all), (7, 6), "PID 4 tiene dos puertos");
    let filtered = filter_entries(&entries, "system");
    assert_eq!(summarize(&filtered), (2, 1));
    assert_eq!(count_processes(&[]), 0);
}

#[test]
fn columnas_caben_sin_solaparse() {
    for (card_w, compact, min_name) in [
        (612.0_f32, true, 180.0_f32),
        (580.0, true, 150.0),
        (420.0, true, 60.0),
        (712.0, false, 200.0),
    ] {
        let card = Rect::new(14.0, 42.0, card_w, 290.0);
        let cols = Columns::new(card, compact);
        assert!(cols.proto_x + cols.proto_w <= cols.addr_x);
        assert!(cols.addr_x + cols.addr_w <= cols.pid_x);
        assert!(cols.pid_x + cols.pid_w <= cols.icon_x);
        assert!(cols.icon_x + ICON_DIP <= cols.name_x);
        assert!(
            cols.name_x + cols.name_w <= cols.kill_x - 10.0 + 0.01,
            "el nombre no invade el botón (ancho {card_w})"
        );
        assert!(cols.kill_x + cols.kill_w <= card.x + card.w - 10.0);
        assert!(
            cols.name_w >= min_name,
            "nombre útil {} en {card_w}",
            cols.name_w
        );
        assert!(cols.addr_w >= if compact { 64.0 } else { 90.0 });
    }
}

#[test]
fn textos_de_columnas_y_botones_caben() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(640, 358) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let cols = Columns::new(Rect::new(14.0, 42.0, 612.0, 290.0), true);
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                for (text, width) in [
                    ("Proto", cols.proto_w),
                    ("Dirección", cols.addr_w),
                    ("PID", cols.pid_w),
                    ("Proceso", cols.kill_x - 8.0 - cols.icon_x),
                ] {
                    let measured = painter.measure_text(text, 10.5, 600);
                    assert!(
                        measured <= width,
                        "{text:?} mide {measured} y no cabe en {width}"
                    );
                }
                let addr = painter.measure_text_mono("255.255.255.255:65535", 11.0, 400);
                assert!(
                    addr <= cols.addr_w,
                    "una dirección IPv4 con puerto no cabe: {addr} > {}",
                    cols.addr_w
                );
                assert!(painter.measure_text_mono("65535", 11.5, 400) <= cols.pid_w);
                assert!(painter.measure_text("¿Terminar?", 11.0, 700) <= cols.kill_w - 8.0);
                assert!(painter.measure_text("Terminar", 11.0, 600) <= cols.kill_w - 8.0);
                assert!(painter.measure_text("Actualizar", 12.0, 600) <= 90.0 - 12.0);
                Ok(())
            })
        })
        .expect("medición de textos");
}

#[test]
fn confirmacion_de_dos_clics_mata_solo_al_segundo() {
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

    let button = kill_rect(&panel, 4200);
    let (x, y) = center(button);
    assert_eq!(panel.hits.hit(x, y).map(|r| r.id), Some(KILL));
    assert!(panel.mouse_move(x, y));
    assert_eq!(panel.hover, Some((KILL, 4200)));
    assert!(!panel.mouse_move(x, y), "mismo hover no cambia");
    assert!(panel.mouse_move(2.0, 2.0));
    assert_eq!(panel.hover, None);

    // Primer clic: solo queda pendiente.
    assert_eq!(panel.click(x, y), None);
    assert_eq!(panel.confirm.map(|p| p.pid), Some(4200));
    assert_eq!(panel.selected, Some(4200));
    assert!(KILLED.lock().unwrap().is_empty(), "el primer clic no mata");
    assert!(panel.notice.is_none());

    // Segundo clic en el mismo botón: mata, refresca y deja aviso de éxito.
    assert_eq!(panel.click(x, y), None);
    assert_eq!(*KILLED.lock().unwrap(), vec![4200]);
    assert!(panel.confirm.is_none());
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 2, "refresca tras terminar");
    assert_eq!(panel.entries.len(), base_entries().len() - 1);
    assert!(!panel.entries.iter().any(|entry| entry.pid == 4200));
    assert_eq!(
        panel.selected, None,
        "la selección del PID muerto se limpia"
    );
    match panel.notice.as_ref().map(|notice| &notice.kind) {
        Some(NoticeKind::Killed { pid }) => assert_eq!(*pid, 4200),
        other => panic!("aviso de éxito esperado, hay {other:?}"),
    }
    let notice = panel.notice.as_ref().unwrap();
    assert!(!notice.is_error());
    assert!(notice.text().contains("4200"));
}

#[test]
fn errores_al_terminar_muestran_aviso_y_caducan() {
    static MODE: AtomicU8 = AtomicU8::new(0);
    static SAMPLES: AtomicUsize = AtomicUsize::new(0);
    fn killer(_pid: u32) -> std::result::Result<(), KillError> {
        if MODE.load(Ordering::SeqCst) == 0 {
            Err(KillError::Denied)
        } else {
            Err(KillError::Gone)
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
    if render(&mut panel, &Theme::light(), CANVAS, true).is_none() {
        return;
    }
    let (x, y) = center(kill_rect(&panel, 4200));
    panel.click(x, y);
    panel.click(x, y);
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
            pid: 4200,
            error: KillError::Denied
        }
    ));
    assert!(notice.text().contains("PID 4200"), "{}", notice.text());
    // El aviso se pinta en el pie sin fallar y caduca pasado NOTICE_WINDOW.
    if render(&mut panel, &Theme::light(), CANVAS, true).is_none() {
        return;
    }
    panel.notice.as_mut().unwrap().at = Instant::now() - NOTICE_WINDOW - Duration::from_millis(1);
    panel.last_sample = Instant::now();
    panel.tick();
    assert!(panel.notice.is_none(), "el aviso caduca solo");

    // «Ya no existe» refresca para quitar la fila obsoleta.
    MODE.store(1, Ordering::SeqCst);
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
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
            error: KillError::Gone,
            ..
        }
    ));

    // set_error pinta un error externo temporal.
    panel.set_error("Fallo externo");
    let notice = panel.notice.as_ref().unwrap();
    assert!(notice.is_error());
    assert_eq!(notice.text(), "Fallo externo");
}

#[test]
fn confirmacion_caduca_y_se_limpia_al_cambiar_de_fila() {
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
    let row = row_rect(&panel, 5100);
    let (rx, ry) = (row.x + 30.0, row.y + row.h / 2.0);

    panel.click(kx, ky);
    assert_eq!(panel.confirm.map(|p| p.pid), Some(4200));
    // Clic en otra fila: selecciona ese PID y limpia el pendiente.
    panel.click(rx, ry);
    assert!(panel.confirm.is_none());
    assert_eq!(panel.selected, Some(5100));
    assert!(KILLED.lock().unwrap().is_empty());

    // Escape cancela el pendiente y devuelve true; sin nada que cancelar, false.
    panel.click(kx, ky);
    assert!(panel.key(0x1B, false, false));
    assert!(panel.confirm.is_none());
    assert!(!panel.key(0x1B, false, false));

    // Clic en el buscador también cancela el pendiente.
    panel.click(kx, ky);
    let search = panel
        .hits
        .regions
        .iter()
        .find(|region| region.id == SEARCH)
        .unwrap()
        .rect;
    panel.click(search.x + 40.0, search.y + search.h / 2.0);
    assert!(panel.confirm.is_none());

    // La confirmación caduca a los CONFIRM_WINDOW.
    let pending = PendingKill {
        pid: 4200,
        at: Instant::now(),
    };
    assert!(pending.is_active(pending.at));
    assert!(pending.is_active(pending.at + CONFIRM_WINDOW - Duration::from_millis(1)));
    assert!(!pending.is_active(pending.at + CONFIRM_WINDOW));

    panel.click(kx, ky);
    panel.confirm.as_mut().unwrap().at = Instant::now() - CONFIRM_WINDOW - Duration::from_millis(5);
    panel.click(kx, ky);
    assert!(KILLED.lock().unwrap().is_empty(), "caducado no mata");
    let refreshed = panel.confirm.expect("vuelve a quedar pendiente");
    assert_eq!(refreshed.pid, 4200);
    assert!(refreshed.is_active(Instant::now()));

    // tick limpia una confirmación caducada sin llamar a matar.
    panel.confirm.as_mut().unwrap().at = Instant::now() - CONFIRM_WINDOW - Duration::from_millis(5);
    panel.last_sample = Instant::now();
    panel.tick();
    assert!(panel.confirm.is_none());
    assert!(KILLED.lock().unwrap().is_empty());
    // Un clic fuera del panel también limpia el pendiente.
    panel.click(kx, ky);
    panel.click(2.0, 2.0);
    assert!(panel.confirm.is_none());
}

#[test]
fn tick_refresca_cada_dos_segundos_y_limpia_pids_desaparecidos() {
    static SAMPLES: AtomicUsize = AtomicUsize::new(0);
    fn sampler() -> Vec<PortEntry> {
        SAMPLES.fetch_add(1, Ordering::SeqCst);
        base_entries()
            .into_iter()
            .filter(|entry| entry.pid != 4200)
            .collect()
    }
    assert_eq!(REFRESH_INTERVAL, Duration::from_millis(2000));
    assert_eq!(CONFIRM_WINDOW, Duration::from_secs(3));
    SAMPLES.store(0, Ordering::SeqCst);
    let mut panel = panel_with(base_entries());
    panel.sample = sampler;
    panel.selected = Some(4200);
    panel.confirm = Some(PendingKill {
        pid: 4200,
        at: Instant::now(),
    });
    panel.last_sample = Instant::now() - REFRESH_INTERVAL - Duration::from_millis(1);
    panel.tick();
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 1);
    assert!(panel.confirm.is_none(), "el PID pendiente desapareció");
    assert_eq!(panel.selected, None, "la selección desapareció");
    assert_eq!(panel.entries.len(), 6);
    assert!(!panel.entries.iter().any(|entry| entry.pid == 4200));
    // Recién refrescado: otro tick no vuelve a muestrear.
    panel.tick();
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 1);
}

#[test]
fn refrescar_a_mano_limpia_aviso_y_pendiente() {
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
    let refresh = panel
        .hits
        .regions
        .iter()
        .find(|region| region.id == REFRESH)
        .unwrap()
        .rect;
    let (rx, ry) = center(refresh);
    assert!(panel.mouse_move(rx, ry));
    assert_eq!(panel.hover, Some((REFRESH, 0)));
    panel.click(rx, ry);
    assert_eq!(
        SAMPLES.load(Ordering::SeqCst),
        1,
        "Actualizar muestrea al momento"
    );

    let (kx, ky) = center(kill_rect(&panel, 4200));
    panel.click(kx, ky);
    assert!(panel.confirm.is_some());
    panel.notice = Some(Notice {
        kind: NoticeKind::External("aviso".into()),
        at: Instant::now(),
    });
    panel.click(rx, ry);
    assert!(panel.confirm.is_none());
    assert!(panel.notice.is_none());
    assert_eq!(SAMPLES.load(Ordering::SeqCst), 2);
}

#[test]
fn busqueda_teclado_y_scroll_en_lista_larga() {
    let mut panel = panel_with(many_entries(60));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(panel.is_typing());
    assert!(panel.wants_ticks());
    assert_eq!(panel.visible_entries().len(), 60);
    assert_eq!(panel.row_h, ROW_H_EMBEDDED);
    let row_h = panel.row_h;
    let view_h = panel.list_view_h;
    assert!(view_h > row_h * 4.0, "caben varias filas: {view_h}");
    let max_scroll = ListState::max_scroll(row_h, 60, view_h);

    // Rueda: una muesca baja 3 filas.
    assert!(!panel.wheel(120), "ya está arriba");
    assert!(panel.wheel(-120));
    assert_eq!(panel.list.scroll, row_h * 3.0);
    assert!(panel.wheel(120));
    assert_eq!(panel.list.scroll, 0.0);
    assert!(!panel.wheel(120));

    // Flechas: una fila por pulsación; Inicio/Fin y RePág/AvPág.
    assert!(panel.key(0x28, false, false));
    assert_eq!(panel.list.scroll, row_h);
    assert!(panel.key(0x26, false, false));
    assert_eq!(panel.list.scroll, 0.0);
    assert!(!panel.key(0x26, false, false), "ya arriba");
    let page = (view_h - row_h).max(row_h);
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

    // Escribir vuelve al inicio de la lista y filtra.
    assert!(panel.wheel(-120));
    assert_eq!(panel.list.scroll, row_h * 3.0);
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
    assert!(panel.char_input('a'));
    assert!(panel.char_input('p'));
    assert!(panel.char_input('p'));
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("app"));
    assert!(!panel.key(0x43, true, false), "Ctrl+C lo coordina la app");
    assert!(!panel.key(0x56, true, false), "Ctrl+V lo coordina la app");
    assert!(!panel.paste(""));
    assert!(panel.paste("8020"));
    let visible: Vec<u32> = panel.visible_entries().iter().map(|e| e.pid).collect();
    assert_eq!(visible, vec![1020]);
    assert!(!panel.key(0x26, false, false));
    assert!(!panel.key(0x22, false, false));

    // Con texto aparece la ×; un clic en ella limpia la búsqueda.
    let Some(hitmap) = render(&mut panel, &Theme::dark(), CANVAS, true) else {
        return;
    };
    let clear = panel
        .hits
        .regions
        .iter()
        .find(|region| region.id == CLEAR)
        .expect("× con texto")
        .rect;
    let (cx, cy) = center(clear);
    assert_eq!(
        hitmap.hit(cx, cy),
        Some(CLEAR),
        "la × gana sobre el buscador"
    );
    let search = panel
        .hits
        .regions
        .iter()
        .find(|region| region.id == SEARCH)
        .unwrap()
        .rect;
    assert_eq!(hitmap.hit(search.x + 6.0, search.y + 6.0), Some(SEARCH));
    assert!(panel.mouse_move(cx, cy));
    assert!(!panel.mouse_move(cx, cy));
    assert_eq!(panel.hover, Some((CLEAR, 0)));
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
}

#[test]
fn proceso_propio_y_del_sistema_no_tienen_boton_de_terminar() {
    static KILLED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    fn killer(pid: u32) -> std::result::Result<(), KillError> {
        KILLED.lock().unwrap().push(pid);
        Ok(())
    }
    KILLED.lock().unwrap().clear();
    let own = std::process::id();
    let mut entries = base_entries();
    // Puerto 1 con el PID propio: queda la primera fila, siempre visible.
    entries.insert(
        0,
        fake(Protocol::Tcp, Family::V4, "127.0.0.1", 1, own, "dux.exe"),
    );
    let mut panel = panel_with(entries);
    panel.kill = killer;
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let kills: Vec<Region> = panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == KILL)
        .copied()
        .collect();
    assert!(!kills.is_empty());
    assert!(kills.iter().all(|region| region.extra != u64::from(own)));
    assert!(
        kills
            .iter()
            .all(|region| region.extra != 4 && region.extra != 0)
    );

    // El botón del PID propio se dibuja atenuado pero no es clicable: el clic cae en la fila.
    let cols = Columns::new(Rect::new(14.0, 42.0, 612.0, 290.0), true);
    let own_row = row_rect(&panel, own);
    let (bx, by) = (cols.kill_x + cols.kill_w / 2.0, own_row.y + own_row.h / 2.0);
    assert_eq!(panel.hits.hit(bx, by).map(|region| region.id), Some(ROW));
    assert_eq!(panel.click(bx, by), None);
    assert_eq!(panel.selected, Some(own));
    assert!(panel.confirm.is_none());
    assert!(KILLED.lock().unwrap().is_empty());

    // Un botón normal sí confirma y luego mata (PID 880: svchost.exe, fila visible).
    let (kx, ky) = center(kill_rect(&panel, 880));
    panel.click(kx, ky);
    assert_eq!(panel.confirm.map(|pending| pending.pid), Some(880));
    panel.click(kx, ky);
    assert_eq!(*KILLED.lock().unwrap(), vec![880]);
}

#[test]
fn dibujo_embebido_regiones_coherentes_en_oscuro_y_claro() {
    for theme in [Theme::dark(), Theme::light()] {
        // 640x358 es el lienzo directo; 608x284 es el área real dentro de una pestaña 640x358.
        for size in [CANVAS, (608.0, 284.0)] {
            let mut panel = panel_with(base_entries());
            let Some(hitmap) = render(&mut panel, &theme, size, true) else {
                return;
            };
            let regions = hitmap.regions();
            assert!(regions.iter().any(|region| region.id == SEARCH));
            assert!(regions.iter().any(|region| region.id == REFRESH));
            assert!(regions.iter().any(|region| region.id == ROW));
            assert!(
                regions.iter().all(|region| region.id != CLEAR),
                "sin texto no hay ×"
            );
            for region in regions {
                assert!(region.rect.x >= -0.01, "{region:?} fuera por la izquierda");
                assert!(region.rect.y >= -0.01, "{region:?} fuera por arriba");
                assert!(
                    region.rect.x + region.rect.w <= size.0 + 0.01,
                    "{region:?} se sale a lo ancho de {size:?}"
                );
                assert!(
                    region.rect.y + region.rect.h <= size.1 + 0.01,
                    "{region:?} se sale a lo alto de {size:?}"
                );
                assert!(region.rect.w > 0.0 && region.rect.h > 0.0);
            }

            let listed: Vec<u64> = panel
                .visible_entries()
                .iter()
                .map(|entry| u64::from(entry.pid))
                .collect();
            let rows: Vec<Region> = panel
                .hits
                .regions
                .iter()
                .filter(|region| region.id == ROW)
                .copied()
                .collect();
            let kills: Vec<Region> = panel
                .hits
                .regions
                .iter()
                .filter(|region| region.id == KILL)
                .copied()
                .collect();
            assert!(!rows.is_empty(), "debe haber filas visibles");
            for row in &rows {
                assert!(listed.contains(&row.extra), "fila de un puerto listado");
            }
            let mut visible_pids: Vec<u32> = rows.iter().map(|row| row.extra as u32).collect();
            visible_pids.sort_unstable();
            visible_pids.dedup();
            let unprotected: Vec<u32> = visible_pids
                .iter()
                .copied()
                .filter(|pid| !is_protected_pid(*pid))
                .collect();
            let mut kill_pids: Vec<u32> = kills.iter().map(|kill| kill.extra as u32).collect();
            kill_pids.sort_unstable();
            kill_pids.dedup();
            assert_eq!(
                kill_pids, unprotected,
                "un botón por PID visible no protegido"
            );
            for kill in &kills {
                assert!(rows.iter().any(|row| row.extra == kill.extra));
                assert!(!is_protected_pid(kill.extra as u32));
                // El botón nunca invade el pie ni sale de la tarjeta.
                assert!(kill.rect.x >= 14.0 && kill.rect.x + kill.rect.w <= size.0 - 14.0);
                assert!(kill.rect.y >= 69.0);
                assert!(
                    kill.rect.y + kill.rect.h <= size.1 - 26.0 + 0.01,
                    "botón {kill:?} invade el pie de {size:?}"
                );
                let (kx, ky) = center(kill.rect);
                assert_eq!(panel.hits.hit(kx, ky).map(|region| region.id), Some(KILL));
            }

            let search = regions
                .iter()
                .find(|region| region.id == SEARCH)
                .unwrap()
                .rect;
            let refresh = regions
                .iter()
                .find(|region| region.id == REFRESH)
                .unwrap()
                .rect;
            assert!(
                search.x + search.w <= refresh.x,
                "buscador y Actualizar no se solapan"
            );
            assert_eq!(
                hitmap.hit(search.x + 20.0, search.y + search.h / 2.0),
                Some(SEARCH)
            );
            assert_eq!(
                hitmap.hit(refresh.x + refresh.w / 2.0, refresh.y + refresh.h / 2.0),
                Some(REFRESH)
            );
            assert_eq!(hitmap.hit(4.0, 4.0), None);
            // El botón Terminar se dibuja con el ancho pedido (74-88 DIP en embebido).
            assert!(kills[0].rect.w >= 74.0 && kills[0].rect.w <= 88.0);
            if size == (608.0, 284.0) {
                assert_eq!(kills[0].rect.w, 86.0);
            }
        }
    }
}

#[test]
fn hover_y_busqueda_con_resultados_en_el_dibujo() {
    let mut panel = panel_with(base_entries());
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    // Hover de fila y de botón.
    let row = row_rect(&panel, 5100);
    assert!(panel.mouse_move(row.x + 30.0, row.y + row.h / 2.0));
    assert_eq!(panel.hover, Some((ROW, 5100)));
    let (kx, ky) = center(kill_rect(&panel, 4200));
    assert!(panel.mouse_move(kx, ky));
    assert_eq!(panel.hover, Some((KILL, 4200)));
    // El botón atenuado del PID 4 no es región propia: resalta su fila.
    let protected_row = row_rect(&panel, 4);
    let cols = Columns::new(Rect::new(14.0, 42.0, 612.0, 290.0), true);
    assert!(panel.mouse_move(cols.kill_x + cols.kill_w / 2.0, protected_row.y + 20.0));
    assert_eq!(panel.hover, Some((ROW, 4)));

    // Filtro activo: solo queda la fila de mysqld y aparece la ×.
    assert!(panel.paste("mysql"));
    let Some(hitmap) = render(&mut panel, &Theme::light(), CANVAS, true) else {
        return;
    };
    let rows: Vec<Region> = panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == ROW)
        .copied()
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].extra, 5100);
    let clear = panel
        .hits
        .regions
        .iter()
        .find(|region| region.id == CLEAR)
        .expect("× con texto")
        .rect;
    let (cx, cy) = center(clear);
    assert_eq!(hitmap.hit(cx, cy), Some(CLEAR));
    let _ = hitmap;
    panel.click(cx, cy);
    assert_eq!(panel.visible_entries().len(), 7);
    // Sin coincidencias no hay filas ni botones; el estado vacío se pinta sin fallar.
    assert!(panel.paste("no-existe-xyz"));
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    assert!(
        panel
            .hits
            .regions
            .iter()
            .all(|region| region.id != ROW && region.id != KILL)
    );
}

#[test]
fn estados_vacios_y_lista_vacia() {
    let mut empty = panel_with(Vec::new());
    let Some(hitmap) = render(&mut empty, &Theme::dark(), CANVAS, true) else {
        return;
    };
    assert!(hitmap.regions().iter().any(|region| region.id == SEARCH));
    assert!(hitmap.regions().iter().any(|region| region.id == REFRESH));
    assert!(empty.hits.regions.iter().all(|region| region.id != ROW));
    assert!(empty.visible_entries().is_empty());
    assert!(!empty.wheel(-120));
    assert!(!empty.key(0x28, false, false));
    let _ = empty.click(100.0, 100.0);
}

#[test]
fn iconos_reales_y_cache_por_ruta() {
    let exe = std::env::current_exe().expect("ruta del ejecutable de pruebas");
    let mut entries = base_entries();
    entries[6].path = Some(exe.clone());
    entries[6].process = exe
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut panel = panel_with(entries);
    if render(&mut panel, &Theme::dark(), CANVAS, true).is_none() {
        return;
    }
    let listed: Vec<PathBuf> = panel
        .visible_entries()
        .iter()
        .filter_map(|entry| entry.path.clone())
        .collect();
    assert_eq!(
        panel.icons.len(),
        listed.len(),
        "solo se piden iconos de filas dibujadas"
    );
    for path in listed {
        let icon = panel
            .icons
            .get(&path)
            .unwrap_or_else(|| panic!("icono cacheado para {}", path.display()));
        if let Some(bytes) = icon {
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG válido");
        }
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
    panel.entries[0].process = UNKNOWN_PROCESS.to_string();
    assert!(render(&mut panel, &Theme::dark(), CANVAS, true).is_some());
}

#[test]
fn dibujo_en_ventana_y_tamanos_pequenos_no_falla() {
    let mut panel = panel_with(base_entries());
    let Some(hitmap) = render(&mut panel, &Theme::dark(), (760.0, 480.0), false) else {
        return;
    };
    assert_eq!(panel.row_h, ROW_H);
    assert!(hitmap.regions().iter().any(|region| region.id == SEARCH));
    assert!(hitmap.regions().iter().any(|region| region.id == REFRESH));
    assert!(panel.hits.regions.iter().any(|region| region.id == KILL));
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
}

/// Captura manual con datos reales: `cargo test -p dux-ports -- --ignored captura_puertos`.
/// Escribe `ports-oscuro.png`, `ports-claro.png`, `ports-isla-oscuro.png`,
/// `ports-isla-claro.png` y `ports-confirmar.png` en `capturas-ports`.
#[test]
#[ignore = "genera capturas PNG en capturas-ports"]
fn captura_puertos() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let out_dir = PathBuf::from(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-ports");
    std::fs::create_dir_all(&out_dir).expect("crear carpeta de capturas");
    let real = crate::sampler::list_ports();
    let entries = if real.is_empty() {
        base_entries()
    } else {
        real
    };
    let scale = 2.0_f32;
    let width_px = (CANVAS.0 * scale).round() as u32;
    let height_px = (CANVAS.1 * scale).round() as u32;

    let save = |name: &str, theme: &Theme, panel: &mut PortsPanel, island: bool| {
        let target = BitmapTarget::new(width_px, height_px).expect("bitmap de captura");
        let dwrite = dwrite_factory().expect("DirectWrite");
        target
            .draw(|rt| {
                paint_target(rt, &dwrite, scale, |painter| {
                    painter.clear(theme.window);
                    if island {
                        // Simula la isla: vidrio redondeado de 640x358 y contenido de 608x284.
                        let glass = Rect::new(0.0, 0.0, CANVAS.0, CANVAS.1);
                        painter.rounded_rect(glass, 28.0, theme.surface)?;
                        painter.round_rect_stroke(glass, 28.0, 1.0, theme.border)?;
                        painter.with_translate(16.0, 64.0, |painter| {
                            panel.draw_embedded(painter, theme, (608.0, 284.0))
                        })
                    } else {
                        panel.draw_embedded(painter, theme, CANVAS)
                    }
                })
            })
            .expect("dibujo de captura");
        target.save_png(&out_dir.join(name)).expect("guardar PNG");
    };

    for (name, theme, island) in [
        ("ports-oscuro.png", Theme::dark(), false),
        ("ports-claro.png", Theme::light(), false),
        ("ports-isla-oscuro.png", Theme::dark(), true),
        ("ports-isla-claro.png", Theme::light(), true),
    ] {
        let mut panel = PortsPanel::bare();
        panel.entries = entries.clone();
        panel.last_sample = Instant::now();
        save(name, &theme, &mut panel, island);
    }

    // Estado de confirmación + error + buscador con texto: filtra a TCP y marca un proceso.
    let mut panel = PortsPanel::bare();
    panel.entries = entries.clone();
    panel.last_sample = Instant::now();
    panel.paste("tcp");
    let victim = entries
        .iter()
        .find(|entry| entry.protocol == Protocol::Tcp && !is_protected_pid(entry.pid))
        .map(|entry| entry.pid);
    if let Some(pid) = victim {
        panel.selected = Some(pid);
        panel.confirm = Some(PendingKill {
            pid,
            at: Instant::now(),
        });
        panel.notice = Some(Notice {
            kind: NoticeKind::Failed {
                pid,
                error: KillError::Denied,
            },
            at: Instant::now(),
        });
    }
    save("ports-confirmar.png", &Theme::dark(), &mut panel, false);

    // Iconos reales de ejecutables del sistema con ruta accesible.
    if let Some(root) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        let exe = |relative: &str| Some(root.join(relative));
        let demo = vec![
            fake(Protocol::Tcp, Family::V4, "0.0.0.0", 445, 4, "System"),
            PortEntry {
                path: exe("System32\\svchost.exe"),
                ..fake(Protocol::Tcp, Family::V6, "[::]", 1900, 6000, "svchost.exe")
            },
            PortEntry {
                path: exe("System32\\ping.exe"),
                ..fake(Protocol::Tcp, Family::V6, "[::]", 3306, 5100, "ping.exe")
            },
            PortEntry {
                path: exe("System32\\cmd.exe"),
                ..fake(Protocol::Udp, Family::V4, "0.0.0.0", 5353, 4200, "cmd.exe")
            },
            PortEntry {
                path: exe("explorer.exe"),
                ..fake(
                    Protocol::Tcp,
                    Family::V4,
                    "0.0.0.0",
                    5432,
                    6100,
                    "explorer.exe",
                )
            },
            PortEntry {
                path: exe("System32\\notepad.exe"),
                ..fake(
                    Protocol::Tcp,
                    Family::V4,
                    "127.0.0.1",
                    8080,
                    4100,
                    "notepad.exe",
                )
            },
        ];
        let mut demo_panel = PortsPanel::bare();
        demo_panel.entries = demo;
        demo_panel.last_sample = Instant::now();
        save("ports-iconos.png", &Theme::dark(), &mut demo_panel, false);
    }
}

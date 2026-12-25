use super::*;

fn fake(pid: u32, name: &str, memory_bytes: u64, cpu_percent: f32) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: 0,
        name: name.to_string(),
        memory_bytes,
        cpu_percent,
        disk_bytes_per_sec: 0,
    }
}

fn with_disk(mut process: ProcessInfo, disk_bytes_per_sec: u64) -> ProcessInfo {
    process.disk_bytes_per_sec = disk_bytes_per_sec;
    process
}

fn sample_processes() -> Vec<ProcessInfo> {
    vec![
        fake(4, "System", 1_000, 0.0),
        fake(120, "chrome.exe", 500_000_000, 12.5),
        with_disk(fake(340, "Code.exe", 900_000_000, 4.0), 2_621_440),
        fake(1200, "explorer.exe", 120_000_000, 1.25),
        with_disk(fake(1205, "Spotify.exe", 250_000_000, 0.05), 52_428_800),
    ]
}

#[test]
fn busqueda_por_nombre_y_pid() {
    let processes = sample_processes();
    let pids = |query: &str| -> Vec<u32> {
        filter_processes(&processes, query)
            .iter()
            .map(|process| process.pid)
            .collect()
    };
    assert_eq!(
        pids(""),
        vec![120, 340, 1200, 1205, 4],
        "orden fijo por CPU"
    );
    assert_eq!(pids("CHROME"), vec![120]);
    // El PID también sirve como búsqueda parcial y el orden se conserva.
    assert_eq!(pids("120"), vec![120, 1200, 1205]);
    assert!(pids("no-existe").is_empty());
}

#[test]
fn orden_fijo_por_cpu_descendente_y_empates() {
    let processes = vec![
        fake(1, "zeta.exe", 100, 5.0),
        fake(2, "alfa.exe", 100, 5.0),
        fake(3, "beta.exe", 300, 5.0),
        fake(4, "gamma.exe", 900, 50.0),
    ];
    let pids: Vec<u32> = filter_processes(&processes, "")
        .iter()
        .map(|process| process.pid)
        .collect();
    // CPU descendente; a igual CPU, más memoria y después nombre.
    assert_eq!(pids, vec![4, 3, 2, 1]);

    // El filtro no cambia el orden fijo (beta.exe antes que zeta.exe por memoria).
    let filtered: Vec<u32> = filter_processes(&processes, "eta")
        .iter()
        .map(|process| process.pid)
        .collect();
    assert_eq!(filtered, vec![3, 1]);
}

#[test]
fn formateo_de_cpu_y_memoria() {
    assert_eq!(format_cpu(12.34), "12.3 %");
    assert_eq!(format_cpu(0.0), "0.0 %");
    assert_eq!(format_cpu(100.0), "100.0 %");
    assert_eq!(format_cpu(180.0), "100.0 %");
    assert_eq!(format_cpu(-3.0), "0.0 %");
    assert_eq!(format_cpu(f32::NAN), "0.0 %");
    assert_eq!(format_memory(0), "0 B");
    assert_eq!(format_memory(1_572_864), "1.5 MB");
    assert_eq!(format_memory(1024 * 1024 * 1024), "1 GB");
}

#[test]
fn formateo_de_disco() {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    assert_eq!(format_disk(0), "0 MB/s");
    assert_eq!(format_disk(300), "<1 KB/s");
    assert_eq!(format_disk(KB), "1 KB/s");
    assert_eq!(format_disk(KB + KB / 2), "2 KB/s");
    assert_eq!(format_disk(512 * KB), "512 KB/s");
    // Justo por debajo de 1 MB redondea a MB/s para no mostrar "1024 KB/s".
    assert_eq!(format_disk(MB - 1), "1.0 MB/s");
    assert_eq!(format_disk(1_572_864), "1.5 MB/s");
    assert_eq!(format_disk(12_897_485), "12.3 MB/s");
    assert_eq!(format_disk(999 * MB), "999.0 MB/s");
    assert_eq!(format_disk(1000 * MB), "1.0 GB/s");
    assert_eq!(format_disk(2 * GB), "2.0 GB/s");
}

#[test]
fn panel_filtra_con_el_buscador_y_teclado() {
    let mut panel = TaskManagerPanel::new();
    assert!(panel.wants_ticks());
    assert!(panel.processes.iter().any(|p| p.pid == std::process::id()));

    // La vista única está ordenada por CPU descendente y acotada a MAX_ROWS.
    let visible = panel.visible_processes();
    assert!(!visible.is_empty());
    assert!(visible.len() <= MAX_ROWS);
    assert!(
        visible
            .windows(2)
            .all(|pair| pair[0].cpu_percent >= pair[1].cpu_percent)
    );

    assert!(panel.char_input('c'));
    assert!(panel.char_input('h'));
    // Selección y copia del texto del buscador.
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("ch"));
    assert!(!panel.paste(""));
    assert!(panel.paste("chrome"));
    // Retroceso y Escape limpian el estado sin fallar.
    assert!(panel.key(0x08, false, false));
    assert!(!panel.key(0x1B, false, false));
    panel.tick();
}

#[test]
fn visible_processes_acota_al_maximo_y_mantiene_orden() {
    let mut panel = TaskManagerPanel::new();
    let total = MAX_ROWS + 20;
    panel.processes = (0..total)
        .map(|index| fake(index as u32 + 1, "x.exe", 0, index as f32))
        .collect();
    let visible = panel.visible_processes();
    assert_eq!(visible.len(), MAX_ROWS);
    assert_eq!(visible[0].pid, total as u32, "mayor CPU primero");
    assert!(
        visible
            .windows(2)
            .all(|pair| pair[0].cpu_percent >= pair[1].cpu_percent)
    );
}

#[test]
fn clic_sin_dibujo_no_entra_en_panico() {
    let mut panel = TaskManagerPanel::new();
    assert_eq!(panel.click(10.0, 10.0), None);
    assert!(!panel.wheel(-120));
    assert!(!panel.key(0x0D, false, false));
    assert!(!panel.char_input('\n'));
}

#[test]
fn embebido_busca_hover_y_confirmacion() {
    let mut panel = TaskManagerPanel::new();
    assert!(panel.is_typing());
    assert_eq!(panel.row_h, ROW_H);

    // Hover: sin regiones no resalta nada; con regiones guarda fila/botón.
    panel.mouse_move(10.0, 10.0);
    assert_eq!(panel.hover, None);
    panel.hits.add(ROW, Rect::new(10.0, 10.0, 100.0, 30.0), 42);
    panel.mouse_move(20.0, 20.0);
    assert_eq!(panel.hover, Some((ROW, 42)));
    panel.mouse_move(500.0, 500.0);
    assert_eq!(panel.hover, None);

    // Clic en Terminar: primer clic pide confirmación; clic fuera la cancela.
    panel.hits.add(KILL, Rect::new(10.0, 10.0, 80.0, 24.0), 42);
    assert_eq!(panel.click(20.0, 20.0), None);
    assert_eq!(panel.confirm_kill, Some(42));
    assert_eq!(panel.selected, Some(42));
    assert_eq!(panel.click(-5.0, -5.0), None);
    assert_eq!(panel.confirm_kill, None);
    // El clic en la fila selecciona el PID y limpia la confirmación pendiente.
    panel.confirm_kill = Some(7);
    panel.hits.add(ROW, Rect::new(10.0, 10.0, 100.0, 30.0), 42);
    panel.click(20.0, 20.0);
    assert_eq!(panel.selected, Some(42));
    assert_eq!(panel.confirm_kill, None);

    // Búsqueda en embebido se comporta igual que en ventana.
    assert!(panel.char_input('x'));
    assert_eq!(panel.search.edit.text(), "x");
    assert!(panel.key(0x08, false, false));
    assert_eq!(panel.search.edit.text(), "");
}

#[test]
fn cache_de_rutas_resuelve_una_vez_por_pid() {
    let mut cache = HashMap::new();
    let own = std::process::id();
    let path = cached_image_path(&mut cache, own, "dux.exe").expect("ruta del proceso actual");
    assert!(path.to_string_lossy().to_lowercase().ends_with(".exe"));
    assert_eq!(cache.len(), 1);
    // La segunda consulta con el mismo nombre sale de la caché.
    assert_eq!(cached_image_path(&mut cache, own, "dux.exe"), Some(path));
    // Otro nombre para el mismo PID invalida la entrada y se vuelve a resolver.
    cached_image_path(&mut cache, own, "otro.exe");
    assert_eq!(
        cache.get(&own).map(|cached| cached.name.as_str()),
        Some("otro.exe")
    );
}

#[test]
fn cache_de_iconos_se_vacia_al_superar_el_limite() {
    let mut cache: HashMap<PathBuf, Option<Vec<u8>>> = HashMap::new();
    for index in 0..ICON_CACHE_LIMIT {
        cache.insert(PathBuf::from(format!("proceso-{index}.exe")), None);
    }
    // Una ruta nueva con la caché llena la vacía y guarda solo la nueva entrada.
    assert_eq!(cached_icon(&mut cache, Path::new("nuevo.exe")), None);
    assert_eq!(cache.len(), 1);
    assert!(cache.contains_key(Path::new("nuevo.exe")));
}

#[test]
fn dibujo_embebido_registra_regiones_e_iconos() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(628, 294) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let mut panel = TaskManagerPanel::new();
    let theme = Theme::dark();
    let size = (628.0, 294.0);
    let hits = target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                panel.draw_embedded(painter, &theme, size)
            })
        })
        .expect("dibujo embebido");
    let regions = hits.regions();
    assert!(regions.iter().any(|region| region.id == SEARCH));
    assert!(regions.iter().any(|region| region.id == REFRESH));
    assert!(regions.iter().any(|region| region.id == ROW));
    assert!(
        regions
            .iter()
            .all(|region| !region.id.starts_with("taskmanager.sort")),
        "sin cabeceras de orden"
    );

    // Regiones propias del panel: ROW y KILL llevan el PID como dato.
    let listed: Vec<u64> = panel
        .visible_processes()
        .iter()
        .map(|process| u64::from(process.pid))
        .collect();
    let rows: Vec<Region> = panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == ROW)
        .copied()
        .collect();
    assert!(!rows.is_empty(), "debe haber filas visibles");
    for row in &rows {
        assert!(listed.contains(&row.extra), "fila de un proceso listado");
    }
    let kills: Vec<&Region> = panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == KILL)
        .collect();
    assert_eq!(
        kills.len(),
        rows.len(),
        "un botón Terminar por fila visible"
    );
    for kill in &kills {
        assert!(
            rows.iter().any(|row| row.extra == kill.extra),
            "cada botón Terminar pertenece a una fila visible"
        );
    }
    // Solo se consultan rutas de las filas dibujadas y sus iconos son PNG válidos.
    assert!(panel.paths.len() <= rows.len());
    for bytes in panel.icons.values().flatten() {
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
    assert!(panel.icons.len() <= ICON_CACHE_LIMIT);
}

#[test]
fn columnas_no_se_solapan_y_caben_los_textos() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // Area embebida 628x294: margen 14 y tarjeta de 600 de ancho.
    let embedded = Columns::new(Rect::new(14.0, 66.0, 600.0, 180.0), true);
    let windowed = Columns::new(Rect::new(24.0, 120.0, 772.0, 400.0), false);
    for (cols, card_right, compact) in [(embedded, 614.0_f32, true), (windowed, 796.0, false)] {
        assert!(cols.icon_x + ICON_DIP <= cols.name_x);
        assert!(cols.name_x + cols.name_w <= cols.pid_x);
        assert!(cols.pid_x + cols.pid_w <= cols.cpu_x);
        assert!(cols.cpu_x + cols.cpu_w <= cols.mem_x);
        assert!(cols.mem_x + cols.mem_w <= cols.disk_x);
        assert!(cols.disk_x + cols.disk_w <= cols.kill_x);
        assert!(cols.kill_x + cols.kill_w <= card_right);
        if compact {
            assert!(cols.name_w >= 200.0, "nombre util: {}", cols.name_w);
        }
    }

    let Ok(target) = BitmapTarget::new(628, 294) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                let header_size = 10.5;
                let value_size = 12.0;
                let checks: [(&str, f32, u16, f32); 10] = [
                    ("Memoria", header_size, 600, embedded.mem_w),
                    ("Disco", header_size, 600, embedded.disk_w),
                    ("CPU %", header_size, 600, embedded.cpu_w),
                    ("PID", header_size, 600, embedded.pid_w),
                    ("100.0 %", value_size, 600, embedded.cpu_w),
                    ("999 MB", value_size, 400, embedded.mem_w),
                    ("999.9 MB/s", value_size, 500, embedded.disk_w),
                    ("10.0 GB/s", value_size, 500, embedded.disk_w),
                    ("0 MB/s", value_size, 500, embedded.disk_w),
                    ("123456", value_size, 400, embedded.pid_w),
                ];
                for (text, size, weight, max_w) in checks {
                    let measured = painter.measure_text(text, size, weight);
                    assert!(
                        measured <= max_w,
                        "{text:?} mide {measured} y no cabe en {max_w}"
                    );
                }
                Ok(())
            })
        })
        .expect("medicion de columnas");
}

#[test]
fn dibujo_embebido_pinta_disco_y_mantiene_regiones_en_el_area() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(628, 294) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let mut panel = TaskManagerPanel::new();
    panel.processes = vec![
        with_disk(fake(120, "chrome.exe", 500_000_000, 12.5), 12_897_485),
        fake(340, "Code.exe", 900_000_000, 4.0),
        with_disk(
            fake(1200, "explorer.exe", 120_000_000, 1.25),
            1024 * 1024 * 1024,
        ),
    ];
    let theme = Theme::dark();
    let hits = target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                panel.draw_embedded(painter, &theme, (628.0, 294.0))
            })
        })
        .expect("dibujo embebido con disco");
    let regions = hits.regions();
    assert_eq!(regions.iter().filter(|region| region.id == ROW).count(), 3);
    assert_eq!(regions.iter().filter(|region| region.id == KILL).count(), 3);
    for region in regions {
        assert!(region.rect.x >= 0.0 && region.rect.y >= 0.0);
        assert!(region.rect.x + region.rect.w <= 628.0 + 0.01);
        assert!(region.rect.y + region.rect.h <= 294.0 + 0.01);
    }
}

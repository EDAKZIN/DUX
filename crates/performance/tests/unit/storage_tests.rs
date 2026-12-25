use super::*;
use dux_ui::paint_target;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const TIB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;

fn gib(value: f64) -> u64 {
    (value * GIB).round() as u64
}

fn tib(value: f64) -> u64 {
    (value * TIB).round() as u64
}

fn simulated_drive(
    letter: char,
    label: &str,
    fs: &str,
    kind: StorageKind,
    total: u64,
    used: u64,
) -> StorageDrive {
    StorageDrive {
        letter,
        label: label.to_string(),
        file_system: fs.to_string(),
        kind,
        total,
        used,
        free: total.saturating_sub(used),
    }
}

fn six_drives() -> Vec<StorageDrive> {
    vec![
        simulated_drive(
            'C',
            "Windows",
            "NTFS",
            StorageKind::Ssd,
            gib(445.4),
            gib(402.6),
        ),
        simulated_drive('D', "Datos", "NTFS", StorageKind::Hdd, tib(2.0), tib(1.2)),
        simulated_drive(
            'E',
            "Multimedia",
            "exFAT",
            StorageKind::Usb,
            gib(128.0),
            gib(96.0),
        ),
        simulated_drive(
            'F',
            "Respaldos",
            "NTFS",
            StorageKind::Removable,
            tib(1.0),
            gib(512.0),
        ),
        simulated_drive('Z', "NAS", "SMB", StorageKind::Network, tib(4.0), tib(3.5)),
        simulated_drive(
            'G',
            "INSTALAR",
            "FAT32",
            StorageKind::Cd,
            gib(7.8),
            gib(0.2),
        ),
    ]
}

/// Pinta la vista embebida en un bitmap Direct2D y devuelve sus regiones.
fn render_regions(
    panel: &mut StoragePanel,
    theme: &Theme,
    size: (f32, f32),
) -> Option<Vec<dux_ui::Region>> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(size.0 as u32, size.1 as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    let hits = target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                panel.draw_embedded(painter, theme, size)
            })
        })
        .ok()?;
    Some(hits.regions().to_vec())
}

#[test]
fn formato_de_bytes_con_decimal_es_o_ingles() {
    assert_eq!(format_storage_bytes(0, ','), "0 B");
    assert_eq!(format_storage_bytes(1023, ','), "1023 B");
    assert_eq!(format_storage_bytes(1024, ','), "1,0 KB");
    assert_eq!(format_storage_bytes(1024, '.'), "1.0 KB");
    assert_eq!(format_storage_bytes(gib(402.6), ','), "402,6 GB");
    assert_eq!(format_storage_bytes(gib(445.4), ','), "445,4 GB");
    assert_eq!(format_storage_bytes(gib(402.6), '.'), "402.6 GB");
    assert_eq!(format_storage_bytes(tib(1.0), ','), "1,0 TB");
    // Al redondear a 1024.0 se sube de unidad en vez de mostrar "1024,0 GB".
    assert_eq!(
        format_storage_bytes((1024.0 * GIB) as u64 - 1, ','),
        "1,0 TB"
    );
    assert_eq!(format_storage_bytes(gib(512.0), ','), "512,0 GB");
}

#[test]
fn porcentaje_y_fraccion_usan_el_uso() {
    // Los argumentos son (total, usado).
    assert_eq!(used_percent(1000, 250), 25.0);
    assert_eq!(used_fraction(200, 100), 0.5);
    assert_eq!(used_percent(0, 10), 0.0);
    // Usado mayor que el total se satura.
    assert_eq!(used_fraction(20, 100), 1.0);
    assert_eq!(used_percent(250, 100), 40.0);
    assert_eq!(format_percent(90.4), "90 %");
    assert_eq!(format_percent(100.0), "100 %");
    assert_eq!(format_percent(-5.0), "0 %");
    assert_eq!(format_percent(f32::NAN), "0 %");
    let c = simulated_drive(
        'C',
        "Windows",
        "NTFS",
        StorageKind::Ssd,
        gib(445.4),
        gib(402.6),
    );
    assert_eq!(c.mount(), "C:");
    assert!((c.used_percent() - used_percent(c.total, c.used)).abs() < 0.001);
}

#[test]
fn barra_cambia_a_peligro_por_encima_del_90() {
    let dark = Theme::dark();
    let light = Theme::light();
    assert_eq!(bar_color(0.0, &dark), dark.load);
    assert_eq!(bar_color(50.0, &dark), dark.load);
    assert_eq!(bar_color(90.0, &dark), dark.load);
    assert_eq!(bar_color(90.1, &dark), dark.danger);
    assert_eq!(bar_color(100.0, &light), light.danger);
    assert_eq!(bar_color(f32::NAN, &light), light.load);
    // Un disco casi lleno (90,38 %) pinta la barra en peligro.
    let c = simulated_drive(
        'C',
        "Windows",
        "NTFS",
        StorageKind::Ssd,
        gib(445.4),
        gib(402.6),
    );
    assert_eq!(bar_color(c.used_percent(), &dark), dark.danger);
}

#[test]
fn resumen_suma_totales_y_formatea_la_linea() {
    let drives = vec![
        simulated_drive(
            'C',
            "Windows",
            "NTFS",
            StorageKind::Ssd,
            gib(445.4),
            gib(402.6),
        ),
        simulated_drive('D', "Datos", "NTFS", StorageKind::Hdd, tib(1.0), gib(160.0)),
    ];
    let summary = summarize(&drives);
    assert_eq!(summary.count, 2);
    assert_eq!(summary.total, gib(445.4) + tib(1.0));
    assert_eq!(summary.used, gib(402.6) + gib(160.0));
    assert_eq!(
        summary.free,
        (gib(445.4) - gib(402.6)) + (tib(1.0) - gib(160.0))
    );
    let template = "{count} unidades · {total} en total · {used} usado";
    let line = summary_line(template, &summary, ',');
    assert!(line.starts_with("2 unidades · "), "línea: {line}");
    assert!(line.ends_with(" usado"), "línea: {line}");
    assert!(line.contains(" · "), "línea: {line}");

    // Tres unidades con 1,2 TB en total y 45 % usado.
    let tres = StorageSummary {
        count: 3,
        total: tib(1.2),
        used: tib(0.54),
        free: tib(0.66),
        percent: 45.0,
    };
    assert_eq!(
        summary_line(template, &tres, ','),
        "3 unidades · 1,2 TB en total · 45 % usado"
    );
    let one = "{count} unidad · {total} en total · {used} usado";
    let una = StorageSummary {
        count: 1,
        total: gib(445.4),
        used: gib(402.6),
        free: gib(42.8),
        percent: 90.38,
    };
    assert_eq!(
        summary_line(one, &una, ','),
        "1 unidad · 445,4 GB en total · 90 % usado"
    );
    assert!(summarize(&[]).count == 0 && summarize(&[]).total == 0);
    assert_eq!(
        fill_template(
            "{used} de {total}",
            &[("used", "402,6 GB"), ("total", "445,4 GB")]
        ),
        "402,6 GB de 445,4 GB"
    );
    assert_eq!(
        fill_template("{free} libres", &[("free", "42,8 GB")]),
        "42,8 GB libres"
    );
}

#[test]
fn collect_real_encuentra_el_disco_del_sistema() {
    let drives = collect_drives();
    assert!(
        !drives.is_empty(),
        "debe haber al menos el disco del sistema"
    );
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let letter = system.chars().next().unwrap_or('C').to_ascii_uppercase();
    let mut letters = std::collections::HashSet::new();
    for drive in &drives {
        assert!(
            drive.letter.is_ascii_uppercase(),
            "letra: {:?}",
            drive.letter
        );
        assert!(
            letters.insert(drive.letter),
            "letra duplicada: {}",
            drive.letter
        );
        assert!(drive.total > 0, "total de {} debe ser > 0", drive.mount());
        assert!(
            drive.used <= drive.total,
            "usado <= total en {}",
            drive.mount()
        );
        assert_eq!(drive.used, drive.total - drive.free, "used = total - free");
        assert!(
            !drive.file_system.is_empty(),
            "sistema de archivos en {}",
            drive.mount()
        );
    }
    let c = drives
        .iter()
        .find(|drive| drive.letter == letter)
        .unwrap_or_else(|| panic!("falta la unidad {letter}:"));
    assert!(c.total > 0);
    assert!(matches!(
        c.kind,
        StorageKind::Ssd | StorageKind::Hdd | StorageKind::Unknown
    ));
    // En esta máquina C: es un SSD NTFS con etiqueta; sin exigir el nombre exacto.
    assert!(
        !c.file_system.is_empty(),
        "C: debe tener sistema de archivos"
    );
}

#[test]
fn vista_embebida_con_una_unidad_pinta_sin_panico() {
    let dark = Theme::dark();
    let drives = vec![simulated_drive(
        'C',
        "Windows",
        "NTFS",
        StorageKind::Ssd,
        gib(445.4),
        gib(402.6),
    )];
    let mut panel = StoragePanel::with_drives(drives);
    let Some(regions) = render_regions(&mut panel, &dark, (628.0, 294.0)) else {
        return;
    };
    assert!(regions.iter().any(|region| region.id == STORAGE_REFRESH));
    let rows: Vec<&dux_ui::Region> = regions
        .iter()
        .filter(|region| region.id == STORAGE_ROW)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].extra, 0);
    assert_eq!(panel.scroll_max(), 0.0);

    // También en tema claro y con etiqueta vacía.
    let light = Theme::light();
    let sin_etiqueta = vec![simulated_drive(
        'D',
        "",
        "FAT32",
        StorageKind::Usb,
        gib(32.0),
        0,
    )];
    let mut panel = StoragePanel::with_drives(sin_etiqueta);
    assert!(render_regions(&mut panel, &light, (628.0, 294.0)).is_some());
}

#[test]
fn varias_unidades_hacen_scroll_con_rueda_y_teclado() {
    let dark = Theme::dark();
    let mut panel = StoragePanel::with_drives(six_drives());
    let Some(regions) = render_regions(&mut panel, &dark, (628.0, 294.0)) else {
        return;
    };
    // 6 tarjetas de 58 + 5 huecos de 8 = 388; el área visible es 294 - 34 = 260.
    assert_eq!(panel.scroll_max(), 128.0);
    let rows: Vec<u64> = regions
        .iter()
        .filter(|region| region.id == STORAGE_ROW)
        .map(|region| region.extra)
        .collect();
    assert_eq!(rows, vec![0, 1, 2, 3]);
    assert_eq!(panel.scroll_fraction(), 0.0);

    // Una muesca hacia abajo avanza dos filas (132 DIP) y se limita al máximo.
    assert!(panel.wheel(-120));
    assert_eq!(panel.scroll_offset(), 128.0);
    assert_eq!(panel.scroll_fraction(), 1.0);
    assert!(!panel.wheel(-120));
    let regions = render_regions(&mut panel, &dark, (628.0, 294.0)).expect("segundo dibujo");
    let rows: Vec<u64> = regions
        .iter()
        .filter(|region| region.id == STORAGE_ROW)
        .map(|region| region.extra)
        .collect();
    assert_eq!(rows, vec![2, 3, 4, 5]);

    // Rueda hacia arriba hasta el principio y teclado: Fin, Inicio y flechas.
    assert!(panel.wheel(120));
    assert_eq!(panel.scroll_offset(), 0.0);
    assert!(!panel.wheel(120));
    assert!(panel.key(0x23, false, false));
    assert_eq!(panel.scroll_offset(), 128.0);
    assert!(panel.key(0x24, false, false));
    assert_eq!(panel.scroll_offset(), 0.0);
    assert!(panel.key(0x28, false, false));
    assert_eq!(panel.scroll_offset(), 66.0);
    assert!(panel.key(0x26, false, false));
    assert_eq!(panel.scroll_offset(), 0.0);
    // Escape y teclas ajenas no se consumen (la app colapsa la isla).
    assert!(!panel.key(0x1B, false, false));
    assert!(!panel.key(0x41, false, false));

    // Sin desbordamiento, la rueda no hace nada.
    let mut corto = StoragePanel::with_drives(six_drives().into_iter().take(2).collect());
    assert!(render_regions(&mut corto, &dark, (628.0, 294.0)).is_some());
    assert_eq!(corto.scroll_max(), 0.0);
    assert!(!corto.wheel(-120));
}

#[test]
fn boton_actualizar_relee_y_hover_cambia() {
    let dark = Theme::dark();
    let mut panel = StoragePanel::with_drives(vec![simulated_drive(
        'Q',
        "SIMULADO",
        "NTFS",
        StorageKind::Ssd,
        gib(100.0),
        gib(10.0),
    )]);
    let Some(regions) = render_regions(&mut panel, &dark, (628.0, 294.0)) else {
        return;
    };
    let button = regions
        .iter()
        .find(|region| region.id == STORAGE_REFRESH)
        .copied()
        .expect("botón Actualizar");
    assert_eq!(
        button.rect,
        Rect::new(628.0 - 14.0 - REFRESH_W, 0.0, REFRESH_W, TOP_H)
    );
    let cx = button.rect.x + button.rect.w / 2.0;
    let cy = button.rect.y + button.rect.h / 2.0;
    assert!(panel.mouse_move(cx, cy));
    assert!(!panel.mouse_move(cx, cy));
    assert!(panel.mouse_move(5.0, 289.0));
    assert!(!panel.click(5.0, 200.0));
    // Pulsar Actualizar sustituye los datos simulados por los reales del equipo.
    assert!(panel.click(cx, cy));
    assert!(panel.drives().iter().all(|drive| drive.label != "SIMULADO"));
    assert!(!panel.drives().is_empty());
}

#[test]
fn vista_vacia_pinta_el_mensaje_sin_panico() {
    let dark = Theme::dark();
    let mut panel = StoragePanel::with_drives(Vec::new());
    let Some(regions) = render_regions(&mut panel, &dark, (628.0, 294.0)) else {
        return;
    };
    assert!(regions.iter().any(|region| region.id == STORAGE_REFRESH));
    assert!(!regions.iter().any(|region| region.id == STORAGE_ROW));
    assert_eq!(panel.scroll_max(), 0.0);
    assert!(panel.wants_ticks());
    panel.tick();
    assert!(
        panel.drives().is_empty(),
        "los datos inyectados no se pisan en tick"
    );
}

/// Captura manual con unidades simuladas para revisar el scroll:
/// `DUX_STORAGE_SNAPSHOT=C:\ruta\scroll.png cargo test -p dux-performance -- --ignored snapshot_de_scroll`.
#[test]
#[ignore = "captura manual con DUX_STORAGE_SNAPSHOT"]
fn snapshot_de_scroll() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let Ok(path) = std::env::var("DUX_STORAGE_SNAPSHOT") else {
        return;
    };
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(628, 312).expect("bitmap");
    let dwrite = dwrite_factory().expect("dwrite");
    let mut panel = StoragePanel::with_drives(six_drives());
    let theme = Theme::dark();
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                painter.clear(theme.window);
                panel.draw_embedded(painter, &theme, (628.0, 312.0))
            })
        })
        .expect("dibujo");
    target.save_png(std::path::Path::new(&path)).expect("png");
    // Segundo estado con la lista desplazada al final.
    let _ = render_regions(&mut panel, &Theme::dark(), (628.0, 312.0));
    panel.wheel(-120);
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                painter.clear(theme.window);
                panel.draw_embedded(painter, &theme, (628.0, 312.0))
            })
        })
        .expect("dibujo 2");
    let shifted = std::path::Path::new(&path).with_file_name("scroll-abajo.png");
    target.save_png(&shifted).expect("png 2");
}

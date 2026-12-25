use super::*;
use dux_contracts::download::DownloadKind;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("dux-downloads-panel-{name}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_format() -> DownloadFormat {
    DownloadFormat::new("direct", "Archivo", "zip", DownloadKind::File)
}

fn sample_entry() -> DownloadEntry {
    DownloadEntry::new(
        DownloadId(7),
        "https://ejemplo.test/a.zip".into(),
        &sample_format(),
        PathBuf::from(r"C:\descargas"),
        "direct",
        "a.zip".into(),
    )
}

fn idle_panel(name: &str) -> (DownloadsPanel, PathBuf) {
    let dir = temp_dir(name);
    let (engine, events) = Engine::new(dir.join("downloads.json"), dir.join("salida"), 2);
    (DownloadsPanel::new(engine, events), dir)
}

#[test]
fn etiquetas_de_estado_en_espanol() {
    assert_eq!(state_label(DownloadState::Queued), "En cola");
    assert_eq!(state_label(DownloadState::Running), "Descargando");
    assert_eq!(state_label(DownloadState::Paused), "En pausa");
    assert_eq!(state_label(DownloadState::Completed), "Completada");
    assert_eq!(state_label(DownloadState::Failed), "Fallida");
    assert_eq!(state_label(DownloadState::Cancelled), "Cancelada");
}

#[test]
fn botones_segun_el_estado() {
    let mut entry = sample_entry();
    assert_eq!(actions_for(&entry), vec![RowAction::Cancel]);

    entry.state = DownloadState::Running;
    assert_eq!(
        actions_for(&entry),
        vec![RowAction::Pause, RowAction::Cancel]
    );
    entry.state = DownloadState::Paused;
    assert_eq!(
        actions_for(&entry),
        vec![RowAction::Resume, RowAction::Cancel]
    );
    entry.state = DownloadState::Failed;
    assert_eq!(
        actions_for(&entry),
        vec![RowAction::Retry, RowAction::Remove]
    );
    entry.state = DownloadState::Cancelled;
    assert_eq!(
        actions_for(&entry),
        vec![RowAction::Retry, RowAction::Remove]
    );
    entry.state = DownloadState::Completed;
    assert_eq!(actions_for(&entry), vec![RowAction::Remove]);
    entry.file_path = Some(PathBuf::from(r"C:\descargas\a.zip"));
    assert_eq!(
        actions_for(&entry),
        vec![RowAction::Open, RowAction::Remove]
    );

    // Etiquetas e ids de región.
    assert_eq!(RowAction::Pause.region_id(), PAUSE);
    assert_eq!(RowAction::Resume.region_id(), RESUME);
    assert_eq!(RowAction::Cancel.region_id(), CANCEL);
    assert_eq!(RowAction::Retry.region_id(), RETRY);
    assert_eq!(RowAction::Remove.region_id(), REMOVE);
    assert_eq!(RowAction::Open.region_id(), OPEN);
    assert_eq!(RowAction::Pause.label(), "Pausar");
    assert_eq!(RowAction::Resume.label(), "Reanudar");
    assert_eq!(RowAction::Cancel.label(), "Cancelar");
    assert_eq!(RowAction::Retry.label(), "Reintentar");
    assert_eq!(RowAction::Remove.label(), "Eliminar");
    assert_eq!(RowAction::Open.label(), "Abrir carpeta");
    assert!(RowAction::Retry.primary());
    assert!(RowAction::Open.primary());
    assert!(!RowAction::Pause.primary());
    assert!(RowAction::Remove.destructive());
    assert!(RowAction::Cancel.destructive());
    assert!(!RowAction::Resume.destructive());
}

#[test]
fn meta_de_entrada_por_estado() {
    let mut entry = sample_entry();
    assert_eq!(entry_meta(&entry), "Archivo");

    entry.state = DownloadState::Running;
    entry.downloaded_bytes = 1_572_864;
    entry.total_bytes = Some(3_145_728);
    entry.fraction = Some(0.5);
    entry.speed_bps = Some(2_500_000.0);
    assert_eq!(
        entry_meta(&entry),
        "Archivo · 1.5 MB / 3 MB · 50 % · 2.4 MB/s"
    );

    entry.state = DownloadState::Paused;
    entry.speed_bps = None;
    assert_eq!(entry_meta(&entry), "Archivo · 1.5 MB / 3 MB · 50 %");

    entry.state = DownloadState::Completed;
    entry.file_path = Some(PathBuf::from(r"C:\descargas\video.mp4"));
    assert_eq!(entry_meta(&entry), "Archivo · video.mp4");
    entry.file_path = None;
    assert_eq!(entry_meta(&entry), "Archivo · 1.5 MB / 3 MB");

    entry.state = DownloadState::Failed;
    entry.error = Some("sin red".into());
    assert_eq!(entry_meta(&entry), "Archivo · sin red");
    entry.error = Some("   ".into());
    assert_eq!(entry_meta(&entry), "Archivo · Fallida");
    entry.error = None;
    assert_eq!(entry_meta(&entry), "Archivo · Fallida");

    entry.state = DownloadState::Cancelled;
    entry.downloaded_bytes = 512;
    entry.total_bytes = None;
    entry.fraction = None;
    assert_eq!(entry_meta(&entry), "Archivo · 512 B");
    entry.downloaded_bytes = 0;
    assert_eq!(entry_meta(&entry), "Archivo · Cancelada");

    // Sin etiqueta de formato se usa el estado como respaldo.
    let mut bare = sample_entry();
    bare.format_label.clear();
    bare.state = DownloadState::Queued;
    assert_eq!(entry_meta(&bare), "En cola");
}

#[test]
fn etiquetas_y_meta_de_formato() {
    let base = sample_format();
    assert_eq!(format_label(&base), "Archivo");
    assert_eq!(format_meta(&base), "ZIP");
    assert_eq!(
        format_meta(&DownloadFormat::new("1", "", "", DownloadKind::File)),
        ""
    );

    let mut labeled = sample_format();
    labeled.label = "  ".into();
    assert_eq!(format_label(&labeled), "direct");

    let full = DownloadFormat::new("137+140", "1080p MP4", "mp4", DownloadKind::Video)
        .with_height(1080)
        .with_bitrate_kbps(4500)
        .with_size_bytes(120_000_000);
    assert_eq!(format_label(&full), "1080p MP4");
    assert_eq!(format_meta(&full), "MP4 · 4500 kbps · 114.4 MB");
}

#[test]
fn analisis_pendiente_resultado_y_edicion() {
    let (mut panel, dir) = idle_panel("probe");
    assert!(!panel.wants_ticks());
    assert!(!panel.is_probing());
    assert_eq!(panel.pending_probe(), None);

    // URL vacía: error y sin petición pendiente.
    assert!(panel.key(0x0D, false, false));
    assert!(panel.error().is_some());
    assert!(!panel.is_probing());
    assert_eq!(panel.pending_probe(), None);
    assert!(panel.key(0x1B, false, false), "Escape limpia el error");
    assert!(panel.error().is_none());

    // Escribir la URL y analizar.
    assert!(panel.paste("  https://ejemplo.test/video  "));
    assert!(panel.key(0x0D, false, false));
    assert!(panel.is_probing());
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/video")
    );
    assert_eq!(panel.pending_probe(), None, "solo se entrega una vez");
    // Mientras se analiza no se lanza otro análisis.
    assert!(!panel.key(0x0D, false, false));

    // Resultado correcto: formatos y primer formato seleccionado.
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert!(!panel.is_probing());
    assert_eq!(panel.formats().len(), 1);
    assert_eq!(panel.selected_format(), Some(0));
    assert!(panel.error().is_none());
    assert!(!panel.move_format_selection(1));
    assert!(!panel.move_format_selection(-1));

    // Un resultado sin petición en curso se ignora.
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert_eq!(panel.formats().len(), 1);

    // Escape descarta los formatos.
    assert!(panel.key(0x1B, false, false));
    assert!(panel.formats().is_empty());
    assert_eq!(panel.selected_format(), None);

    // Resultado vacío y error del motor.
    assert!(panel.key(0x0D, false, false));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(Vec::new()));
    assert!(!panel.is_probing());
    assert!(panel.formats().is_empty());
    assert!(
        panel
            .error()
            .is_some_and(|error| error.contains("No se encontraron formatos"))
    );

    assert!(panel.key(0x0D, false, false));
    let _ = panel.pending_probe();
    panel.set_probe_result(Err("solo se admiten URLs http o https".into()));
    assert!(
        panel
            .error()
            .is_some_and(|error| error.contains("solo se admiten URLs http o https"))
    );
    assert!(!panel.enqueue_selected(), "sin formatos no encola");
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn editar_la_url_descarta_analisis_pendiente_o_en_vuelo() {
    // Petición aún no entregada: editar la cancela por completo.
    let (mut panel, dir) = idle_panel("editar-pendiente");
    assert!(panel.paste("https://ejemplo.test/a.zip"));
    assert!(panel.key(0x0D, false, false));
    assert!(panel.is_probing());
    assert!(panel.char_input('x'));
    assert!(!panel.is_probing());
    assert_eq!(panel.pending_probe(), None);
    // Resultado de la URL vieja: se ignora porque ya no hay análisis en curso.
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert!(panel.formats().is_empty());

    // Petición entregada a la aplicación: el resultado en vuelo se descarta.
    assert!(panel.key(0x41, true, false));
    assert!(panel.paste("https://ejemplo.test/b.zip"));
    assert_eq!(panel.copy(), None);
    assert!(panel.key(0x0D, false, false));
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/b.zip")
    );
    assert!(panel.char_input('2'));
    assert!(
        panel.is_probing(),
        "el análisis en vuelo sigue esperando resultado"
    );
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert!(!panel.is_probing());
    assert!(
        panel.formats().is_empty(),
        "resultado descartado por URL editada"
    );
    assert!(panel.error().is_none());

    // Escape durante un análisis entregado marca el resultado para descartar.
    assert!(panel.key(0x08, false, false));
    assert!(panel.key(0x0D, false, false));
    let _ = panel.pending_probe();
    assert!(panel.key(0x1B, false, false));
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert!(panel.formats().is_empty());
    assert!(!panel.is_probing());

    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn edicion_de_texto_y_limites() {
    let (mut panel, dir) = idle_panel("texto");
    assert!(panel.is_typing());
    assert!(panel.char_input('a'));
    assert!(panel.char_input('b'));
    assert!(!panel.char_input('\n'));
    assert_eq!(panel.copy(), None);
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("ab"));
    // Ctrl+C y Ctrl+V los coordina la aplicación.
    assert!(!panel.key(0x43, true, false));
    assert!(!panel.key(0x56, true, false));
    assert!(panel.paste("cd"));
    assert!(panel.key(0x08, false, false));
    assert!(panel.key(0x41, true, false));
    assert_eq!(panel.copy().as_deref(), Some("c"));
    assert!(panel.key(0x5A, true, false), "deshacer");
    assert!(panel.key(0x59, true, false), "rehacer");
    assert!(!panel.key(0x26, false, false));
    assert!(!panel.key(0x28, false, false));
    assert!(!panel.wheel(-120));
    assert_eq!(panel.click(10.0, 10.0), None);
    panel.tick();
    panel.shutdown();
    let _engine = panel.into_engine();
    std::fs::remove_dir_all(&dir).unwrap();
}

use super::*;
use dux_contracts::download::DownloadKind;
use std::path::{Path, PathBuf};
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

fn sample_formats() -> Vec<DownloadFormat> {
    vec![
        DownloadFormat::new("137+251", "1080p60", "mp4", DownloadKind::Video)
            .with_height(1080)
            .with_bitrate_kbps(4000)
            .with_size_bytes(48_200_000),
        DownloadFormat::new("22", "720p", "mp4", DownloadKind::Video)
            .with_height(720)
            .with_bitrate_kbps(2000)
            .with_size_bytes(21_000_000),
        DownloadFormat::new("18", "360p", "mp4", DownloadKind::Video)
            .with_height(360)
            .with_bitrate_kbps(500)
            .with_size_bytes(6_400_000),
        DownloadFormat::new("251", "160 kbps (webm)", "webm", DownloadKind::Audio)
            .with_bitrate_kbps(160)
            .with_size_bytes(3_100_000),
    ]
}

fn categorized_formats() -> Vec<DownloadFormat> {
    vec![
        DownloadFormat::new("137+251", "1080p60", "mp4", DownloadKind::Video)
            .with_height(1080)
            .with_bitrate_kbps(4000)
            .with_size_bytes(48_200_000),
        DownloadFormat::new("22", "720p", "mp4", DownloadKind::Video)
            .with_height(720)
            .with_bitrate_kbps(2000)
            .with_size_bytes(21_000_000),
        DownloadFormat::new("18", "360p", "mp4", DownloadKind::Video)
            .with_height(360)
            .with_bitrate_kbps(500)
            .with_size_bytes(6_400_000),
        DownloadFormat::new("251", "160 kbps (webm)", "webm", DownloadKind::Audio)
            .with_bitrate_kbps(160)
            .with_size_bytes(3_100_000),
        DownloadFormat::new("140", "130 kbps (m4a)", "m4a", DownloadKind::Audio)
            .with_bitrate_kbps(130)
            .with_size_bytes(2_400_000),
        DownloadFormat::new("mp3:best", "MP3", "mp3", DownloadKind::Audio),
    ]
}

fn playlist_formats() -> Vec<DownloadFormat> {
    vec![DownloadFormat::new(
        "playlist",
        "Lista (12)",
        "mp4",
        DownloadKind::Playlist,
    )]
}

fn resource_formats() -> Vec<DownloadFormat> {
    vec![
        DownloadFormat::new(
            "res:https://stream.ejemplo.test/videos/000167/episodios/000001/926c/g1/index.m3u8",
            "index.m3u8",
            "m3u8",
            DownloadKind::Video,
        ),
        DownloadFormat::new(
            "res:https://stream.ejemplo.test/videos-img/000167/portada/929ac.webp",
            "929ac.webp",
            "webp",
            DownloadKind::Images,
        ),
        DownloadFormat::new(
            "res:https://stream.ejemplo.test/codearc_portada.webp",
            "codearc_portada.webp",
            "webp",
            DownloadKind::Images,
        ),
        DownloadFormat::new(
            "list:https://videos.ejemplo.test/000167/001",
            "Lista (3)",
            "",
            DownloadKind::Playlist,
        ),
    ]
}

fn idle_panel(name: &str) -> (DownloadsPanel, PathBuf) {
    let dir = temp_dir(name);
    let (engine, events) = Engine::new(dir.join("downloads.json"), dir.join("salida"), 2);
    (DownloadsPanel::new(engine, events), dir)
}

fn make_entry(
    id: u64,
    state: DownloadState,
    title: &str,
    url: &str,
    kind: DownloadKind,
    format_label: &str,
) -> DownloadEntry {
    let format = DownloadFormat::new("137+140", format_label, "mp4", kind);
    let mut entry = DownloadEntry::new(
        DownloadId(id),
        url.into(),
        &format,
        PathBuf::from(r"C:\Users\Demo\Downloads"),
        "yt-dlp",
        title.into(),
    );
    entry.state = state;
    entry.format_label = format_label.into();
    entry.backend = "yt-dlp".into();
    entry.format_id = "137+140".into();
    entry
}

fn completed_entry(id: u64, file_name: &str, title: &str) -> DownloadEntry {
    let mut entry = make_entry(
        id,
        DownloadState::Completed,
        title,
        "https://www.tiktok.com/@usuario/video/2136814757755621618",
        DownloadKind::Video,
        "1080p",
    );
    entry.file_path = Some(PathBuf::from(r"C:\Users\Demo\Downloads").join(file_name));
    entry.downloaded_bytes = 48_200_000;
    entry.total_bytes = Some(48_200_000);
    entry.fraction = Some(1.0);
    entry
}

fn running_entry(id: u64) -> DownloadEntry {
    let mut entry = make_entry(
        id,
        DownloadState::Running,
        "2136814757755621618",
        "https://www.tiktok.com/@usuario/video/2136814757755621618",
        DownloadKind::Video,
        "1080p",
    );
    entry.fraction = Some(0.45);
    entry.downloaded_bytes = 12_400_000;
    entry.total_bytes = Some(27_600_000);
    entry.speed_bps = Some(2_300_000.0);
    entry
}

fn failed_entry(id: u64) -> DownloadEntry {
    let mut entry = make_entry(
        id,
        DownloadState::Failed,
        "2136814757755621618",
        "https://www.tiktok.com/@usuario/video/2136814757755621618",
        DownloadKind::Video,
        "1040p",
    );
    entry.error = Some("yt-dlp terminó pero no se encontró el archivo descargado".into());
    entry
}

/// Pinta el panel en un bitmap WIC: isla de 660x378 (modo embebido) o ventana de 760x480.
fn render_bitmap(
    panel: &mut DownloadsPanel,
    theme: &Theme,
    embedded: bool,
    scale: f32,
    path: Option<&Path>,
) -> bool {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let (width, height) = if embedded {
        (660.0_f32, 378.0_f32)
    } else {
        (760.0_f32, 480.0_f32)
    };
    let Ok(target) = BitmapTarget::new(
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    ) else {
        return false;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return false;
    };
    let mut draw_error: Option<String> = None;
    let _ = target.draw(|render_target| {
        dux_ui::paint_target(render_target, &dwrite, scale, |painter| {
            if embedded {
                painter.clear(theme.window);
                painter.rounded_rect(Rect::new(0.0, 0.0, width, height), 28.0, theme.surface)?;
                painter.with_translate(16.0, 64.0, |painter| {
                    if let Err(error) = panel.draw_embedded(painter, theme, (628.0, 304.0)) {
                        draw_error = Some(error.to_string());
                    }
                    Ok(())
                })?;
            } else if let Err(error) = panel.draw(painter, theme, (width, height)) {
                draw_error = Some(error.to_string());
            }
            Ok(())
        })
    });
    if let Some(error) = draw_error {
        panic!("el panel falló al pintar: {error}");
    }
    if let Some(path) = path {
        target.save_png(path).expect("guardar captura PNG");
    }
    true
}

fn region_center(region: &Region) -> (f32, f32) {
    (
        region.rect.x + region.rect.w / 2.0,
        region.rect.y + region.rect.h / 2.0,
    )
}

fn find_region(panel: &DownloadsPanel, id: &str, extra: u64) -> Region {
    panel
        .hits
        .regions
        .iter()
        .rev()
        .find(|region| region.id == id && region.extra == extra)
        .copied()
        .unwrap_or_else(|| panic!("no se dibujó la región {id} ({extra})"))
}

fn click_region(panel: &mut DownloadsPanel, id: &str, extra: u64) -> Option<PanelAction> {
    let (x, y) = region_center(&find_region(panel, id, extra));
    panel.click(x, y)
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
        vec![RowAction::Open, RowAction::Reveal, RowAction::Remove]
    );

    // Etiquetas e ids de región.
    assert_eq!(RowAction::Pause.region_id(), PAUSE);
    assert_eq!(RowAction::Resume.region_id(), RESUME);
    assert_eq!(RowAction::Cancel.region_id(), CANCEL);
    assert_eq!(RowAction::Retry.region_id(), RETRY);
    assert_eq!(RowAction::Remove.region_id(), REMOVE);
    assert_eq!(RowAction::Open.region_id(), OPEN);
    assert_eq!(RowAction::Reveal.region_id(), REVEAL);
    assert_eq!(RowAction::Pause.label(), "Pausar");
    assert_eq!(RowAction::Resume.label(), "Reanudar");
    assert_eq!(RowAction::Cancel.label(), "Cancelar");
    assert_eq!(RowAction::Retry.label(), "Reintentar");
    assert_eq!(RowAction::Remove.label(), "Eliminar");
    assert!(RowAction::Open.label().starts_with("Abrir"));
    assert!(RowAction::Reveal.label().to_lowercase().contains("carpeta"));
    assert!(RowAction::Retry.primary());
    assert!(RowAction::Open.primary());
    assert!(!RowAction::Pause.primary());
    assert!(RowAction::Remove.destructive());
    assert!(RowAction::Cancel.destructive());
    assert!(!RowAction::Resume.destructive());
}

#[test]
fn titulo_legible_y_origen_secundario() {
    // Un id numérico de la URL nunca se muestra como nombre.
    let mut entry = make_entry(
        1,
        DownloadState::Running,
        "2136814757755621618",
        "https://www.tiktok.com/@usuario/video/2136814757755621618",
        DownloadKind::Video,
        "1080p",
    );
    assert_eq!(entry_title(&entry), "Vídeo · tiktok.com");
    let source = entry_source(&entry).unwrap();
    assert!(
        source.starts_with("tiktok.com/@usuario/video/2136814"),
        "{source}"
    );
    assert_ne!(entry_title(&entry), "2136814757755621618");

    // Con título real se usa tal cual y no se muestra el origen.
    entry.title = "Receta de tortilla".into();
    assert_eq!(entry_title(&entry), "Receta de tortilla");
    assert_eq!(entry_source(&entry), None);

    // El dominio como título tampoco sirve: se compone una descripción legible.
    entry.title = "www.ejemplo.test".into();
    entry.url = "https://www.ejemplo.test/".into();
    entry.kind = DownloadKind::File;
    assert_eq!(entry_title(&entry), "Archivo · ejemplo.test");

    // Completada: el nombre del archivo manda (aunque el título guardado sea el id).
    let done = completed_entry(5, "Canción ñandú 🎵.mp4", "2136814757755621618");
    assert_eq!(entry_title(&done), "Canción ñandú 🎵");
    assert_eq!(entry_source(&done), None);

    // Sin título ni URL utilizable: etiqueta del tipo.
    let mut bare = sample_entry();
    bare.title.clear();
    bare.url.clear();
    bare.kind = DownloadKind::Audio;
    assert_eq!(entry_title(&bare), "Audio");
    assert_eq!(entry_source(&bare), None);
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
    assert_eq!(entry_meta(&entry), "50 % · 1.5 MB de 3 MB · 2.4 MB/s");

    entry.state = DownloadState::Paused;
    entry.speed_bps = None;
    assert_eq!(entry_meta(&entry), "50 % · 1.5 MB de 3 MB");

    entry.state = DownloadState::Completed;
    entry.file_path = Some(PathBuf::from(r"C:\descargas\video.mp4"));
    assert_eq!(entry_meta(&entry), "Archivo · 3 MB");
    entry.total_bytes = None;
    entry.downloaded_bytes = 0;
    assert_eq!(entry_meta(&entry), "Archivo");

    entry.state = DownloadState::Failed;
    entry.error = Some("sin red".into());
    assert_eq!(
        entry_meta(&entry),
        "Sin conexión. Comprueba tu red e inténtalo de nuevo"
    );
    entry.error = Some("yt-dlp terminó pero no se encontró el archivo descargado".into());
    assert_eq!(entry_meta(&entry), "No se pudo guardar el archivo");
    entry.error = Some("HTTP 404 Not Found".into());
    assert_eq!(entry_meta(&entry), "El archivo ya no está disponible");
    entry.error = Some("vaya".into());
    assert_eq!(entry_meta(&entry), "No se pudo completar la descarga");
    entry.error = None;
    assert_eq!(entry_meta(&entry), "No se pudo completar la descarga");

    entry.state = DownloadState::Cancelled;
    entry.downloaded_bytes = 512;
    entry.total_bytes = None;
    entry.fraction = None;
    assert_eq!(entry_meta(&entry), "512 B");
    entry.downloaded_bytes = 0;
    assert_eq!(entry_meta(&entry), "");

    // El error técnico nunca se enseña tal cual.
    assert!(!entry_meta(&entry).to_lowercase().contains("yt-dlp"));
    let failed = failed_entry(9);
    assert_eq!(entry_meta(&failed), "No se pudo guardar el archivo");
}

#[test]
fn errores_de_analisis_no_filtran_jerga() {
    assert_eq!(
        human_probe_error("solo se admiten URLs http o https: x"),
        "Escribe un enlace válido que empiece por http:// o https://"
    );
    assert_eq!(
        human_probe_error("yt-dlp no pudo analizar la URL: ERROR: Unsupported URL"),
        "No se pudo analizar el enlace. Comprueba que sea correcto"
    );
    assert_eq!(
        human_probe_error("falta el sidecar `gallery-dl`"),
        "No se pudo analizar el enlace. Comprueba que sea correcto"
    );
    assert_eq!(
        human_probe_error("El servidor no respondió"),
        "El servidor no respondió"
    );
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

    // MP3 sintético: la etiqueta ya es el formato y no se repite en la meta.
    let mp3 = DownloadFormat::new("mp3:best", "MP3", "mp3", DownloadKind::Audio);
    assert_eq!(format_label(&mp3), "MP3");
    assert_eq!(format_meta(&mp3), "");

    // Listas: etiqueta traducible con contador entre paréntesis y sufijo opcional.
    let lista = DownloadFormat::new("playlist", "Lista (12)", "mp4", DownloadKind::Playlist);
    assert_eq!(format_label(&lista), "Lista (12)");
    assert_eq!(format_meta(&lista), "MP4");
    let lista_mp3 = DownloadFormat::new(
        "playlist:mp3",
        "Lista (3) · MP3",
        "mp3",
        DownloadKind::Playlist,
    );
    assert_eq!(format_label(&lista_mp3), "Lista (3) · MP3");
    let lista_sin_contador = DownloadFormat::new("list", "", "", DownloadKind::Playlist);
    assert_eq!(format_label(&lista_sin_contador), "Lista");
}

#[test]
fn formato_categorizado_mp3_y_lista() {
    // Orden por categoría (Vídeo, Solo audio, Imágenes, Archivos, Lista) y calidad descendente.
    let mut formats = vec![
        DownloadFormat::new("mp3:best", "MP3", "mp3", DownloadKind::Audio),
        DownloadFormat::new("251", "160 kbps (webm)", "webm", DownloadKind::Audio)
            .with_bitrate_kbps(160),
        DownloadFormat::new("22", "720p", "mp4", DownloadKind::Video)
            .with_height(720)
            .with_bitrate_kbps(2000),
        DownloadFormat::new("list:x", "Lista (3)", "", DownloadKind::Playlist),
        DownloadFormat::new("137+251", "1080p60", "mp4", DownloadKind::Video)
            .with_height(1080)
            .with_bitrate_kbps(4000),
        DownloadFormat::new("res:foto.webp", "foto.webp", "webp", DownloadKind::Images),
        DownloadFormat::new("file", "Archivo", "zip", DownloadKind::File),
    ];
    sort_formats(&mut formats);
    let kinds: Vec<DownloadKind> = formats.iter().map(|format| format.kind).collect();
    assert_eq!(
        kinds,
        vec![
            DownloadKind::Video,
            DownloadKind::Video,
            DownloadKind::Audio,
            DownloadKind::Audio,
            DownloadKind::Images,
            DownloadKind::File,
            DownloadKind::Playlist,
        ]
    );
    assert_eq!(formats[0].label, "1080p60");
    assert_eq!(formats[1].label, "720p");
    assert_eq!(formats[2].label, "160 kbps (webm)");
    assert_eq!(formats[3].id, "mp3:best");
    assert_eq!(default_selection(&formats), Some(0));
    assert_eq!(default_selection(&playlist_formats()), Some(0));
    assert_eq!(
        default_selection(&[DownloadFormat::new("a", "A", "mp3", DownloadKind::Audio)]),
        Some(0)
    );

    // La mejor opción de vídeo queda preseleccionada aunque el backend las mezcle.
    let (mut panel, dir) = idle_panel("categorias");
    let theme = Theme::dark();
    assert!(panel.paste("https://ejemplo.test/video"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(formats));
    assert_eq!(panel.selected_format(), Some(0));
    assert_eq!(panel.formats()[0].id, "137+251");
    let mp3_index = panel
        .formats()
        .iter()
        .position(|format| format.id == "mp3:best")
        .expect("MP3 ofrecido");
    assert_eq!(mp3_index, 3);
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    // Vídeo y Solo audio (con MP3) caben en la vista inicial; el resto se alcanza con la rueda.
    find_region(&panel, FORMAT, 0);
    find_region(&panel, FORMAT, mp3_index as u64);
    let _ = click_region(&mut panel, FORMAT, mp3_index as u64);
    assert_eq!(panel.selected_format(), Some(mp3_index));
    for _ in 0..6 {
        panel.wheel(-120);
    }
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    find_region(&panel, FORMAT, 6);
    // Con el MP3 seleccionado, Descargar encola el formato sintético como audio de yt-dlp.
    let _ = click_region(&mut panel, DOWNLOAD, 0);
    let entries = panel.engine().list();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].format_id, "mp3:best");
    assert_eq!(entries[0].kind, DownloadKind::Audio);
    assert_eq!(entries[0].extension, "mp3");
    assert_eq!(entries[0].backend, "yt-dlp");
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();

    // Lista de reproducción: opción única en la categoría Lista y preseleccionada.
    let (mut panel, dir) = idle_panel("lista");
    assert!(panel.paste("https://ejemplo.test/playlist"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(playlist_formats()));
    assert_eq!(panel.formats().len(), 1);
    assert_eq!(panel.selected_format(), Some(0));
    assert_eq!(format_label(&panel.formats()[0]), "Lista (12)");
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    find_region(&panel, FORMAT, 0);
    find_region(&panel, DOWNLOAD, 0);
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn boton_x_borra_rapido_y_descarta_sonda_obsoleta() {
    let (mut panel, dir) = idle_panel("boton-x");
    let theme = Theme::dark();
    if !render_bitmap(&mut panel, &theme, true, 1.0, None) {
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    }
    // Vacío: sin botón X y nada que borrar.
    assert!(
        !panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CLEAR_URL)
    );
    assert!(!panel.clear_url());

    // Con texto aparece la X a la derecha del campo sin taparlo.
    for ch in "hola".chars() {
        assert!(panel.char_input(ch));
    }
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    let clear = find_region(&panel, CLEAR_URL, 0);
    let url = find_region(&panel, URL, 0);
    assert!(
        url.rect.x + url.rect.w <= clear.rect.x + 0.01,
        "la X no debe solaparse con el texto del campo"
    );
    let (cx, cy) = region_center(&clear);
    assert!(panel.mouse_move(cx, cy));
    assert_eq!(
        panel
            .hovered_region()
            .map(|region| (region.id, region.extra)),
        Some((CLEAR_URL, 0))
    );
    assert_eq!(panel.click(cx, cy), None);
    assert_eq!(panel.copy(), None);
    assert!(panel.is_typing(), "el campo queda listo para pegar");
    assert!(!panel.wants_ticks());
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    assert!(
        !panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CLEAR_URL)
    );
    // Pegar justo después funciona y analiza la nueva URL.
    assert!(panel.paste("https://ejemplo.test/uno"));
    assert!(panel.is_probing());
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/uno")
    );

    // Sonda en vuelo: la X quita el estado de análisis y el resultado tardío se ignora.
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    let _ = click_region(&mut panel, CLEAR_URL, 0);
    assert!(
        !panel.analyzing(),
        "no debe quedar visible el estado Analizando"
    );
    panel.set_probe_result(Ok(sample_formats()));
    assert!(panel.formats().is_empty());
    assert!(!panel.is_probing());
    assert!(panel.error().is_none());
    assert_eq!(panel.pending_probe(), None);

    // Formatos visibles: la X los descarta y cierra el selector.
    assert!(panel.paste("https://ejemplo.test/dos"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(sample_formats()));
    assert_eq!(panel.formats().len(), 4);
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    let _ = click_region(&mut panel, CLEAR_URL, 0);
    assert!(panel.formats().is_empty());
    assert_eq!(panel.selected_format(), None);
    assert!(!panel.enqueue_selected());
    assert_eq!(panel.copy(), None);

    // Error de análisis con texto: la X también borra el error.
    assert!(panel.paste("https://ejemplo.test/error"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Err("solo se admiten URLs http o https".into()));
    assert!(panel.error().is_some());
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    let _ = click_region(&mut panel, CLEAR_URL, 0);
    assert!(panel.error().is_none());
    assert_eq!(panel.copy(), None);

    // X con sonda en vuelo y luego pegar otra URL: la nueva se lanza al descartar la vieja.
    assert!(panel.paste("https://ejemplo.test/vieja"));
    let _ = panel.pending_probe();
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    let _ = click_region(&mut panel, CLEAR_URL, 0);
    assert!(panel.paste("https://ejemplo.test/nueva"));
    assert!(panel.is_probing());
    assert!(
        panel.pending_probe().is_none(),
        "espera a descartar la sonda anterior"
    );
    panel.set_probe_result(Ok(sample_formats()));
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/nueva")
    );
    panel.set_probe_result(Ok(sample_formats()));
    assert_eq!(panel.formats().len(), 4);

    // Escape sigue descartando los formatos.
    assert!(panel.key(0x1B, false, false));
    assert!(panel.formats().is_empty());
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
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

    // Pegar una URL válida la analiza automáticamente.
    assert!(panel.paste("  https://ejemplo.test/video  "));
    assert!(panel.is_probing());
    assert!(panel.wants_ticks());
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/video")
    );
    assert_eq!(panel.pending_probe(), None, "solo se entrega una vez");
    // Mientras se analiza no se lanza otro análisis.
    assert!(!panel.key(0x0D, false, false));

    // Resultado correcto: formatos y mejor formato preseleccionado.
    panel.set_probe_result(Ok(sample_formats()));
    assert!(!panel.is_probing());
    assert_eq!(panel.formats().len(), 4);
    assert_eq!(panel.selected_format(), Some(0));
    assert!(panel.error().is_none());
    assert!(panel.key(0x28, false, false));
    assert_eq!(panel.selected_format(), Some(1));
    assert!(panel.key(0x26, false, false));
    assert_eq!(panel.selected_format(), Some(0));
    assert!(!panel.key(0x26, false, false));

    // Un resultado sin petición en curso se ignora.
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert_eq!(panel.formats().len(), 4);

    // Enter con formatos visibles encola la opción seleccionada.
    assert!(panel.enqueue_selected());
    assert!(panel.formats().is_empty());
    assert_eq!(panel.selected_format(), None);
    let entries = panel.engine().list();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].format_id, "137+251");
    assert_eq!(entries[0].backend, "yt-dlp");
    panel.engine().remove(entries[0].id);

    // Escape descarta los formatos antes de encolar.
    assert!(panel.paste("https://ejemplo.test/otro"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(sample_formats()));
    assert!(panel.key(0x1B, false, false));
    assert!(panel.formats().is_empty());
    assert_eq!(panel.selected_format(), None);

    // Resultado vacío y error del motor.
    assert!(panel.paste("https://ejemplo.test/vacio"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(Vec::new()));
    assert!(!panel.is_probing());
    assert!(panel.formats().is_empty());
    assert!(
        panel
            .error()
            .is_some_and(|error| error.contains("No se encontraron formatos"))
    );

    assert!(panel.paste("https://ejemplo.test/error"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Err("solo se admiten URLs http o https".into()));
    assert!(
        panel
            .error()
            .is_some_and(|error| error.contains("Escribe un enlace válido"))
    );
    assert!(!panel.enqueue_selected(), "sin formatos no encola");
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pegar_url_valida_analiza_y_un_texto_parcial_no() {
    let (mut panel, dir) = idle_panel("pegar");
    assert!(panel.paste("hola"));
    assert!(!panel.is_probing());
    assert_eq!(panel.pending_probe(), None);

    assert!(panel.paste("https://ejemplo.test/video?id=1"));
    assert!(panel.is_probing());
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/video?id=1")
    );
    panel.set_probe_result(Ok(Vec::new()));
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn editar_la_url_descarta_analisis_pendiente_o_en_vuelo() {
    // Petición aún no entregada: editar la cancela por completo.
    let (mut panel, dir) = idle_panel("editar-pendiente");
    assert!(panel.paste("https://ejemplo.test/a.zip"));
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
    assert!(panel.paste("https://ejemplo.test/c.zip"));
    let _ = panel.pending_probe();
    assert!(panel.key(0x1B, false, false));
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert!(panel.formats().is_empty());
    assert!(!panel.is_probing());

    // Pegar otra URL válida con un análisis en vuelo: al descartar el viejo se lanza el nuevo.
    assert!(panel.paste("https://ejemplo.test/d.zip"));
    let _ = panel.pending_probe();
    assert!(panel.is_probing());
    assert!(panel.paste("https://ejemplo.test/e.zip"));
    assert!(panel.is_probing());
    panel.set_probe_result(Ok(vec![sample_format()]));
    assert!(
        panel.is_probing(),
        "el nuevo análisis se lanza al descartar el viejo"
    );
    assert_eq!(
        panel.pending_probe().as_deref(),
        Some("https://ejemplo.test/e.zip")
    );
    panel.set_probe_result(Ok(sample_formats()));
    assert!(!panel.is_probing());
    assert_eq!(panel.formats().len(), 4);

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

#[test]
fn estados_vacios_y_analizando_dibujan_sus_regiones() {
    let (mut panel, dir) = idle_panel("render-vacio");
    let theme = Theme::dark();
    if !render_bitmap(&mut panel, &theme, true, 1.0, None) {
        return;
    }
    // Estado vacío: cabecera de URL, Analizar discreto y sin limpiar historial.
    let analyze = find_region(&panel, ANALYZE, 0);
    let url = find_region(&panel, URL, 0);
    assert!(
        analyze.rect.w <= 90.0 && analyze.rect.w < url.rect.w * 0.25,
        "Analizar no debe competir con la barra de URL"
    );
    assert!(panel.hits.hit(10.0, 10.0).is_some_and(|hit| hit.id == URL));
    assert!(
        !panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CLEAR_HISTORY),
        "sin historial no se ofrece limpiar"
    );
    assert!(
        !panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == DOWNLOAD)
    );

    // Analizando: tras pegar una URL se muestra el estado y no hay formatos aún.
    assert!(panel.paste("https://www.tiktok.com/@usuario/video/2136814757755621618"));
    assert!(panel.is_probing());
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    assert!(panel.is_probing());
    assert!(panel.pending_probe().is_some());
    assert!(!panel.hits.regions.iter().any(|region| region.id == FORMAT));

    // Error de análisis: aparece Reintentar y al pulsarlo se relanza el análisis.
    panel.set_probe_result(Err("yt-dlp no pudo analizar la URL".into()));
    assert!(!panel.is_probing());
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    assert!(panel.error().is_some());
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == RETRY_PROBE)
    );
    let _ = click_region(&mut panel, RETRY_PROBE, 0);
    assert!(panel.is_probing());
    assert!(panel.pending_probe().is_some());
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn formatos_disponibles_seleccion_y_descarga() {
    let (mut panel, dir) = idle_panel("render-formatos");
    let theme = Theme::light();
    assert!(panel.paste("https://ejemplo.test/video"));
    let _ = panel.pending_probe();
    panel.set_probe_result(Ok(sample_formats()));
    if !render_bitmap(&mut panel, &theme, true, 1.0, None) {
        return;
    }
    // Mejor formato preseleccionado y botón único de descarga.
    assert_eq!(panel.selected_format(), Some(0));
    let download = find_region(&panel, DOWNLOAD, 0);
    assert!(download.rect.w <= 80.0);
    let chips: Vec<Region> = panel
        .hits
        .regions
        .iter()
        .filter(|region| region.id == FORMAT)
        .copied()
        .collect();
    assert_eq!(chips.len(), 4, "los 4 formatos caben en 2 filas de chips");
    assert!(
        !panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CLEAR_HISTORY)
    );

    // Hover y clic en el segundo chip.
    let (cx, cy) = region_center(&find_region(&panel, FORMAT, 1));
    assert!(panel.mouse_move(cx, cy));
    assert_eq!(
        panel
            .hovered_region()
            .map(|region| (region.id, region.extra)),
        Some((FORMAT, 1))
    );
    assert!(!panel.mouse_move(cx, cy), "sin cambio de hover no repinta");
    let _ = click_region(&mut panel, FORMAT, 1);
    assert_eq!(panel.selected_format(), Some(1));

    // Clic en Descargar encola el formato elegido y cierra el selector.
    let _ = click_region(&mut panel, DOWNLOAD, 0);
    assert!(panel.formats().is_empty());
    let entries = panel.engine().list();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].format_id, "22");
    assert_eq!(entries[0].format_label, "720p");
    assert!(panel.wants_ticks(), "hay una descarga en cola");
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cola_e_historial_acciones_por_estado() {
    let (mut panel, dir) = idle_panel("render-cola");
    panel.engine().insert_test_entries(vec![
        running_entry(10),
        {
            let mut paused = running_entry(11);
            paused.state = DownloadState::Paused;
            paused.fraction = Some(0.30);
            paused
        },
        {
            let mut queued = make_entry(
                12,
                DownloadState::Queued,
                "Lista de reproducción",
                "https://ejemplo.test/lista",
                DownloadKind::Playlist,
                "1080p",
            );
            queued.format_label = "1080p".into();
            queued
        },
        failed_entry(13),
        completed_entry(14, "Canción ñandú 🎵.mp4", "2136814757755621618"),
        completed_entry(15, "Tutorial de Rust.mp4", "Tutorial de Rust"),
    ]);
    let theme = Theme::dark();
    if !render_bitmap(&mut panel, &theme, true, 1.0, None) {
        return;
    }
    // Primero el grupo "En curso": pausar, reanudar y cancelar están disponibles.
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == PAUSE && region.extra == 10)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CANCEL && region.extra == 10)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == RESUME && region.extra == 11)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CANCEL && region.extra == 12)
    );
    assert!(
        !panel.hits.regions.iter().any(|region| region.id == OPEN),
        "las completadas quedan más abajo con scroll"
    );

    // Hover en Pausar y clic: la descarga pasa a En pausa.
    let pause = find_region(&panel, PAUSE, 10);
    let (px, py) = region_center(&pause);
    assert!(panel.mouse_move(px, py));
    assert_eq!(
        panel
            .hovered_region()
            .map(|region| (region.id, region.extra)),
        Some((PAUSE, 10))
    );
    let _ = click_region(&mut panel, PAUSE, 10);
    assert_eq!(
        panel.engine().entry(DownloadId(10)).unwrap().state,
        DownloadState::Paused
    );
    // Cancelar la que estaba en cola la marca cancelada.
    let _ = click_region(&mut panel, CANCEL, 12);
    assert_eq!(
        panel.engine().entry(DownloadId(12)).unwrap().state,
        DownloadState::Cancelled
    );

    // Bajar con la rueda hasta el historial.
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    for _ in 0..12 {
        panel.wheel(-120);
    }
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    find_region(&panel, OPEN, 14);
    find_region(&panel, REVEAL, 14);
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == OPEN && region.extra == 14)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == OPEN && region.extra == 15)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == RETRY && region.extra == 13)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == REMOVE && region.extra == 13)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == REMOVE && region.extra == 14)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CLEAR_HISTORY)
    );

    // Abrir devuelve la ruta del archivo; Mostrar en carpeta devuelve la carpeta.
    let expected_file = r"C:\Users\Demo\Downloads\Canción ñandú 🎵.mp4";
    let action = click_region(&mut panel, OPEN, 14);
    assert_eq!(action, Some(PanelAction::Open(expected_file.into())));
    let action = click_region(&mut panel, REVEAL, 14);
    assert_eq!(
        action,
        Some(PanelAction::Open(r"C:\Users\Demo\Downloads".into()))
    );
    // La otra completada también se puede abrir (sin ser la destacada).
    let _ = render_bitmap(&mut panel, &theme, true, 1.0, None);
    let _ = find_region(&panel, OPEN, 15);
    let action = click_region(&mut panel, OPEN, 15);
    assert_eq!(
        action,
        Some(PanelAction::Open(
            r"C:\Users\Demo\Downloads\Tutorial de Rust.mp4".into()
        ))
    );

    // Eliminar una fallida la quita del historial.
    let _ = click_region(&mut panel, REMOVE, 13);
    assert!(panel.engine().entry(DownloadId(13)).is_none());

    // Limpiar historial quita las terminales y conserva las activas.
    render_bitmap(&mut panel, &theme, true, 1.0, None);
    let _ = click_region(&mut panel, CLEAR_HISTORY, 0);
    let remaining: Vec<u64> = panel
        .engine()
        .list()
        .iter()
        .map(|entry| entry.id.0)
        .collect();
    assert!(!remaining.contains(&14));
    assert!(!remaining.contains(&15));
    assert!(!remaining.contains(&12), "cancelada es terminal");
    assert!(remaining.contains(&11), "la pausada sigue en la cola");
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn row_action_expone_abrir_y_carpeta() {
    let (mut panel, dir) = idle_panel("row-action");
    let entry = completed_entry(3, "Video final.webm", "2136814757755621618");
    let path = entry.file_path.clone().unwrap();
    panel.engine().insert_test_entries(vec![entry]);
    assert_eq!(
        panel.row_action(DownloadId(3), RowAction::Open),
        Some(PanelAction::Open(path.to_string_lossy().into_owned()))
    );
    assert_eq!(
        panel.row_action(DownloadId(3), RowAction::Reveal),
        Some(PanelAction::Open(r"C:\Users\Demo\Downloads".into()))
    );
    assert_eq!(panel.row_action(DownloadId(99), RowAction::Open), None);
    // Una entrada sin archivo no ofrece abrir nada.
    let failed = failed_entry(4);
    panel.engine().insert_test_entries(vec![failed]);
    assert_eq!(panel.row_action(DownloadId(4), RowAction::Open), None);
    assert_eq!(panel.row_action(DownloadId(4), RowAction::Reveal), None);
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn hover_en_controles_de_cabecera() {
    let (mut panel, dir) = idle_panel("hover-cabecera");
    let theme = Theme::dark();
    if !render_bitmap(&mut panel, &theme, true, 1.0, None) {
        return;
    }
    let analyze = find_region(&panel, ANALYZE, 0);
    let (ax, ay) = region_center(&analyze);
    assert!(panel.mouse_move(ax, ay));
    assert_eq!(
        panel
            .hovered_region()
            .map(|region| (region.id, region.extra)),
        Some((ANALYZE, 0))
    );
    assert!(
        panel.mouse_move(400.0, 10.0),
        "el hover cambia al pasar por la URL"
    );
    assert_eq!(panel.hovered_region().map(|region| region.id), Some(URL));
    assert!(
        panel.mouse_move(650.0, 300.0),
        "fuera de regiones limpia el hover"
    );
    assert_eq!(panel.hovered_region(), None);
    assert!(!panel.mouse_move(650.0, 300.0));
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ventana_completa_dibuja_cabecera_y_acciones() {
    let (mut panel, dir) = idle_panel("render-ventana");
    panel.engine().insert_test_entries(vec![
        running_entry(21),
        completed_entry(20, "Mi vídeo.mp4", "Mi vídeo"),
        failed_entry(19),
    ]);
    let theme = Theme::dark();
    if !render_bitmap(&mut panel, &theme, false, 1.0, None) {
        return;
    }
    // En ventana caben las tres filas: activa, completada y fallida.
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == PAUSE && region.extra == 21)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == OPEN && region.extra == 20)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == REVEAL && region.extra == 20)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == RETRY && region.extra == 19)
    );
    assert!(
        panel
            .hits
            .regions
            .iter()
            .any(|region| region.id == CLEAR_HISTORY)
    );
    let analyze = find_region(&panel, ANALYZE, 0);
    assert!(analyze.rect.w <= 110.0);
    let _ = click_region(&mut panel, RETRY, 19);
    // Reintentar una fallida la devuelve a la cola (el hilo fallará sin red, pero el clic actúa).
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Genera las capturas PNG de todos los estados (en `DUX_DOWNLOADS_SHOTS` si está definida).
#[test]
fn capturas_de_estados_oscuras_y_claras() {
    let out_dir = std::env::var_os("DUX_DOWNLOADS_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp_dir("capturas"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let themes = [("oscuro", Theme::dark()), ("claro", Theme::light())];

    // Estado vacío.
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-vacio-{suffix}"));
        if render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("vacio-{suffix}.png"))),
        ) {
            // Repintado para asegurar que el estado es estable.
        } else {
            drop(panel);
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        }
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Analizando (buscando formatos).
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-analizando-{suffix}"));
        assert!(panel.paste("https://www.tiktok.com/@usuario/video/2136814757755621618"));
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("analizando-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Formatos disponibles categorizados (mejor opción preseleccionada + MP3 en Solo audio).
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-formatos-{suffix}"));
        assert!(panel.paste("https://www.tiktok.com/@usuario/video/2136814757755621618"));
        let _ = panel.pending_probe();
        panel.set_probe_result(Ok(categorized_formats()));
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("formatos-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Lista de reproducción (opción única en la categoría Lista).
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-lista-{suffix}"));
        assert!(panel.paste("https://www.youtube.com/playlist?list=PLejemplo"));
        let _ = panel.pending_probe();
        panel.set_probe_result(Ok(playlist_formats()));
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("lista-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Recursos de una página (vídeo HLS, imágenes y opción Lista) junto a una descarga activa.
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-recursos-{suffix}"));
        panel.engine().insert_test_entries(vec![running_entry(79)]);
        assert!(panel.paste("https://videos.ejemplo.test/000167/001"));
        let _ = panel.pending_probe();
        panel.set_probe_result(Ok(resource_formats()));
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("recursos-{suffix}.png"))),
        );
        // Desplazado al final: se ven las categorías inferiores y la opción Lista.
        for _ in 0..8 {
            panel.wheel(-120);
        }
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("recursos-lista-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Descarga en progreso (+ una en cola).
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-progreso-{suffix}"));
        panel.engine().insert_test_entries(vec![
            running_entry(30),
            make_entry(
                29,
                DownloadState::Queued,
                "Directo de la tarde",
                "https://ejemplo.test/directo",
                DownloadKind::Video,
                "720p",
            ),
        ]);
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("en-progreso-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Descarga completada (con Abrir y Mostrar en carpeta) y una fallida debajo.
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-completada-{suffix}"));
        panel.engine().insert_test_entries(vec![
            completed_entry(42, "Canción ñandú 🎵.mp4", "2136814757755621618"),
            {
                let mut older = completed_entry(41, "Tutorial de Rust.mp4", "Tutorial de Rust");
                older.format_label = "720p".into();
                older.total_bytes = Some(21_000_000);
                older
            },
            failed_entry(40),
        ]);
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("completada-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Fallida real (id numérico como origen, sin título).
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-fallida-{suffix}"));
        panel.engine().insert_test_entries(vec![failed_entry(50)]);
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("fallida-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // En pausa y en cola.
    for (suffix, theme) in &themes {
        let (mut panel, dir) = idle_panel(&format!("shot-pausada-{suffix}"));
        let mut paused = running_entry(60);
        paused.state = DownloadState::Paused;
        paused.fraction = Some(0.62);
        paused.speed_bps = None;
        panel.engine().insert_test_entries(vec![
            paused,
            make_entry(
                59,
                DownloadState::Running,
                "Podcast de programación",
                "https://ejemplo.test/podcast",
                DownloadKind::Audio,
                "128 kbps (mp3)",
            ),
        ]);
        render_bitmap(
            &mut panel,
            theme,
            true,
            2.0,
            Some(&out_dir.join(format!("pausada-{suffix}.png"))),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Ventana opcional 760x480 con formatos categorizados (oscuro) y con historial mixto (claro).
    {
        let (mut panel, dir) = idle_panel("shot-ventana-formatos");
        assert!(panel.paste("https://www.tiktok.com/@usuario/video/2136814757755621618"));
        let _ = panel.pending_probe();
        panel.set_probe_result(Ok(categorized_formats()));
        render_bitmap(
            &mut panel,
            &Theme::dark(),
            false,
            2.0,
            Some(&out_dir.join("ventana-formatos-oscuro.png")),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    {
        let (mut panel, dir) = idle_panel("shot-ventana-historial");
        panel.engine().insert_test_entries(vec![
            running_entry(70),
            completed_entry(69, "Canción ñandú 🎵.mp4", "2136814757755621618"),
            failed_entry(68),
        ]);
        render_bitmap(
            &mut panel,
            &Theme::light(),
            false,
            2.0,
            Some(&out_dir.join("ventana-completada-claro.png")),
        );
        drop(panel);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn fila_de_carpeta_muestra_destino_y_pide_cambiarlo() {
    let (mut panel, dir) = idle_panel("carpeta-fila");
    let nueva = dir.join("mis-descargas");
    panel.set_download_dir(nueva.clone());
    assert_eq!(panel.download_dir(), nueva);
    for embedded in [true, false] {
        assert!(render_bitmap(
            &mut panel,
            &Theme::dark(),
            embedded,
            1.0,
            None
        ));
        let folder = find_region(&panel, FOLDER, 0);
        assert!(folder.rect.w > 200.0 && folder.rect.h > 0.0);
        assert_eq!(
            click_region(&mut panel, FOLDER, 0),
            Some(PanelAction::PickFolder),
            "embedded={embedded}"
        );
    }
    drop(panel);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ruta_larga_se_recorta_por_el_principio() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(160, 30) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                let larga = r"C:\Users\Alguien\Documents\Descargas\videos\anime";
                let corta = ellipsize_start(painter, larga, 11.0, 500, 110.0);
                assert!(corta.starts_with("..."), "{corta}");
                assert!(corta.ends_with("anime"), "{corta}");
                assert!(painter.measure_text(&corta, 11.0, 500) <= 110.01);
                // Si cabe entera se deja tal cual, y sin ancho no se pinta nada.
                assert_eq!(
                    ellipsize_start(painter, r"C:\Descargas", 11.0, 500, 300.0),
                    r"C:\Descargas"
                );
                assert_eq!(ellipsize_start(painter, larga, 11.0, 500, 0.0), "");
                Ok(())
            })
        })
        .ok();
}

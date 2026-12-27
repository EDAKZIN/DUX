//! Pruebas de integración del backend yt-dlp con un ejecutable simulado (sin red).
//!
//! El proceso de prueba completo usa un único test para poder apuntar `DUX_SIDECARS` a una
//! carpeta temporal con el yt-dlp falso sin interferir con otros tests del crate.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use common::TempDir;
use dux_contracts::download::{DownloadFormat, DownloadKind};
use dux_downloads::{
    DownloadEvent, DownloadId, DownloadState, DownloadsPanel, Engine, PanelAction, RowAction,
};

const WAIT: Duration = Duration::from_secs(20);
const FAKE_YTDLP: &str = env!("CARGO_BIN_EXE_dux-fake-ytdlp");

fn video_format(ext: &str) -> DownloadFormat {
    DownloadFormat::new("137+140", "1080p", ext, DownloadKind::Video)
}

fn wait_event(
    rx: &Receiver<DownloadEvent>,
    timeout: Duration,
    predicate: impl Fn(&DownloadEvent) -> bool,
) -> Option<DownloadEvent> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        match rx.recv_timeout(remaining) {
            Ok(event) if predicate(&event) => return Some(event),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

fn run_mode(root: &Path, mode: &str, ext: &str) -> (Engine, Receiver<DownloadEvent>, DownloadId) {
    let out = root.join("out").join(mode);
    let store = root.join(format!("downloads-{mode}.json"));
    let (engine, rx) = Engine::new(store, out, 1);
    let id = engine.enqueue(
        &format!("https://fake.test/{mode}"),
        video_format(ext),
        None,
    );
    assert!(
        engine.wait_idle(WAIT),
        "la descarga simulada {mode} no terminó a tiempo"
    );
    (engine, rx, id)
}

fn completed_path(root: &Path, mode: &str, ext: &str) -> PathBuf {
    let (engine, rx, id) = run_mode(root, mode, ext);
    let entry = engine.entry(id).expect("entrada");
    assert_eq!(
        entry.state,
        DownloadState::Completed,
        "modo {mode}: error={:?}",
        entry.error
    );
    let path = entry.file_path.clone().expect("file_path");
    assert!(path.is_file(), "no existe {}", path.display());
    assert!(fs::metadata(&path).unwrap().len() > 0);
    let completed_event = wait_event(
        &rx,
        WAIT,
        |event| matches!(event, DownloadEvent::Completed { id: event_id, .. } if *event_id == id),
    )
    .map(|event| match event {
        DownloadEvent::Completed { path, .. } => path,
        _ => unreachable!(),
    })
    .expect("evento Completed");
    assert_eq!(completed_event, path);
    path
}

fn failed_error(root: &Path, mode: &str) -> String {
    let (engine, rx, id) = run_mode(root, mode, "mp4");
    let entry = engine.entry(id).expect("entrada");
    assert_eq!(
        entry.state,
        DownloadState::Failed,
        "modo {mode}: no debía completarse"
    );
    assert!(entry.file_path.is_none());
    let error = entry.error.clone().expect("error");
    assert!(
        wait_event(&rx, WAIT, |event| {
            matches!(event, DownloadEvent::Failed { id: event_id, .. } if *event_id == id)
        })
        .is_some(),
        "falta el evento Failed en {mode}"
    );
    error
}

#[test]
fn ytdlp_falso_marca_completada_y_localiza_el_archivo() {
    let tmp = TempDir::new("ytdlp-falso");
    let sidecars = tmp.join("sidecars");
    fs::create_dir_all(&sidecars).unwrap();
    let fake = sidecars.join("yt-dlp.exe");
    fs::copy(FAKE_YTDLP, &fake).expect("copiar yt-dlp simulado");
    // Proceso único de este binario de pruebas: no hay otros tests que lean la variable.
    unsafe {
        std::env::set_var("DUX_SIDECARS", &sidecars);
    }

    // 1. yt-dlp no imprime after_move ni Destination, pero el archivo está en la carpeta.
    let root = tmp.path();
    let normal = completed_path(root, "missing-after-move", "mp4");
    assert_eq!(
        normal,
        root.join("out")
            .join("missing-after-move")
            .join("Video de prueba.mp4")
    );

    // 2. Título Unicode con emojis y acentos; la ruta impresa llega corrupta (cp1252).
    let unicode = completed_path(root, "unicode", "mp4");
    assert_eq!(
        unicode,
        root.join("out")
            .join("unicode")
            .join("Canción 🎵 ñandú.mp4")
    );

    // 3. yt-dlp termina con éxito y el archivo final tiene otra extensión (.webm).
    let webm = completed_path(root, "webm", "mp4");
    assert_eq!(webm, root.join("out").join("webm").join("Clip final.webm"));

    // 4. El archivo queda dentro de una subcarpeta de la carpeta de salida.
    let nested = completed_path(root, "subfolder", "mp4");
    assert_eq!(
        nested,
        root.join("out")
            .join("subfolder")
            .join("subcarpeta")
            .join("Video dentro.mp4")
    );

    // 5. Ruta impresa correcta por stdout.
    let printed = completed_path(root, "printed", "mp4");
    assert_eq!(
        printed,
        root.join("out").join("printed").join("Impreso exacto.mp4")
    );

    // 5b. Ruta final dejada en el archivo de --print-to-file (sin imprimirla en consola).
    let from_file = completed_path(root, "printed-file", "mp4");
    assert_eq!(
        from_file,
        root.join("out")
            .join("printed-file")
            .join("Ruta en archivo.mp4")
    );
    // El archivo temporal de la ruta no debe quedar en la carpeta de salida.
    let leftovers: Vec<_> = fs::read_dir(root.join("out").join("printed-file"))
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".dux-ytdlp-")
        })
        .collect();
    assert!(leftovers.is_empty(), "quedó el temporal de --print-to-file");

    // 6. Fallo real (código distinto de 0): Fallida con el resumen del error.
    let fail = failed_error(root, "fail");
    assert!(fail.contains("yt-dlp falló"), "error inesperado: {fail}");
    assert!(
        !root.join("out").join("fail").exists()
            || fs::read_dir(root.join("out").join("fail"))
                .unwrap()
                .next()
                .is_none()
    );

    // 7. Éxito sin archivo final: Fallida con el mensaje de archivo no encontrado.
    let missing = failed_error(root, "nofile");
    assert!(
        missing.contains("no se encontró el archivo"),
        "error inesperado: {missing}"
    );

    // 8. Solo hay un .part: no es una descarga completada.
    let partial = failed_error(root, "partonly");
    assert!(
        partial.contains("no se encontró el archivo"),
        "error inesperado: {partial}"
    );

    // 9. Una entrada Completada con archivo existente se puede Abrir y Mostrar en carpeta.
    let out = root.join("out").join("missing-after-move");
    let (engine, rx, id) = run_mode(root, "missing-after-move", "mp4");
    let mut panel = DownloadsPanel::new(engine, rx);
    let expected_file = out.join("Video de prueba.mp4");
    assert_eq!(
        panel.row_action(id, RowAction::Open),
        Some(PanelAction::Open(
            expected_file.to_string_lossy().into_owned()
        ))
    );
    assert_eq!(
        panel.row_action(id, RowAction::Reveal),
        Some(PanelAction::Open(out.to_string_lossy().into_owned()))
    );
    // El motor del panel conserva el archivo como ruta de la entrada.
    let entry = panel.engine().entry(id).expect("entrada en el panel");
    assert_eq!(entry.file_path.as_deref(), Some(expected_file.as_path()));

    // 10. Análisis de playlist con el sidecar simulado y descarga de todos los elementos.
    let playlist_url = "https://fake.test/playlist";
    let formats = panel
        .engine()
        .probe(playlist_url)
        .expect("formatos de playlist");
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].kind, DownloadKind::Playlist);
    assert_eq!(formats[0].label, "Lista (2)");
    assert_eq!(formats[0].id, "playlist");
    let playlist_id = panel.engine().enqueue(
        playlist_url,
        formats[0].clone(),
        Some(root.join("out").join("playlist")),
    );
    assert!(panel.engine().wait_idle(WAIT));
    let entry = panel.engine().entry(playlist_id).expect("entrada de lista");
    assert_eq!(
        entry.state,
        DownloadState::Completed,
        "error={:?}",
        entry.error
    );
    assert_eq!(entry.kind, DownloadKind::Playlist);
    let playlist_dir = root.join("out").join("playlist");
    let first = entry.file_path.expect("primer archivo de la lista");
    assert_eq!(first, playlist_dir.join("1 - Uno.mp4"));
    assert!(playlist_dir.join("2 - Dos.mp4").is_file());
    assert!(
        fs::read_dir(&playlist_dir).unwrap().all(|item| {
            !item
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".dux-ytdlp-")
        }),
        "no debe quedar el temporal de ruta"
    );

    // 10b. Vídeo abierto dentro de una lista (watch?v=…&list=…): se ofrecen los formatos del
    // vídeo y, al final, la lista completa; se puede elegir solo el vídeo o toda la lista.
    let watch_url = "https://fake.test/watchlist?v=abc&list=PL1";
    let formats = panel
        .engine()
        .probe(watch_url)
        .expect("formatos de video con lista");
    assert!(formats.iter().any(|f| f.kind == DownloadKind::Video));
    assert!(formats.iter().any(|f| f.kind == DownloadKind::Audio));
    let list = formats
        .iter()
        .find(|f| f.kind == DownloadKind::Playlist)
        .expect("opcion de lista")
        .clone();
    assert_eq!(list.id, "playlist");
    assert_eq!(list.label, "Lista (2)");
    assert_eq!(
        formats.last().map(|f| f.id.as_str()),
        Some("playlist"),
        "la lista va al final de las opciones"
    );
    // (a) Solo el vídeo abierto: `--no-playlist` y `-f <formato>`.
    let video = formats
        .iter()
        .find(|f| f.kind == DownloadKind::Video)
        .cloned()
        .expect("formato de video");
    let video_dir = root.join("out").join("watchlist-video");
    let video_id = panel
        .engine()
        .enqueue(watch_url, video, Some(video_dir.clone()));
    assert!(panel.engine().wait_idle(WAIT));
    let entry = panel.engine().entry(video_id).expect("entrada de video");
    assert_eq!(
        entry.state,
        DownloadState::Completed,
        "error={:?}",
        entry.error
    );
    assert_eq!(entry.kind, DownloadKind::Video);
    assert_eq!(
        entry.file_path.as_deref(),
        Some(video_dir.join("Video abierto.mp4").as_path())
    );
    assert!(video_dir.join("Video abierto.mp4").is_file());
    assert!(!video_dir.join("1 - Uno.mp4").exists());
    // (b) Toda la lista: `--yes-playlist` y descarga de todos los elementos.
    let list_dir = root.join("out").join("watchlist-list");
    let list_id = panel
        .engine()
        .enqueue(watch_url, list, Some(list_dir.clone()));
    assert!(panel.engine().wait_idle(WAIT));
    let entry = panel.engine().entry(list_id).expect("entrada de lista");
    assert_eq!(
        entry.state,
        DownloadState::Completed,
        "error={:?}",
        entry.error
    );
    assert_eq!(entry.kind, DownloadKind::Playlist);
    assert_eq!(
        entry.file_path.as_deref(),
        Some(list_dir.join("1 - Uno.mp4").as_path())
    );
    assert!(list_dir.join("2 - Dos.mp4").is_file());

    // 10c. Radio/mix de YouTube: el análisis base ya es la lista y se añaden los formatos del
    // vídeo abierto pidiéndolos con `--no-playlist`.
    let mix_url = "https://fake.test/watchmix?v=abc&list=RDabc&start_radio=1";
    let formats = panel
        .engine()
        .probe(mix_url)
        .expect("formatos de radio con video");
    assert!(formats.iter().any(|f| f.kind == DownloadKind::Video));
    assert!(formats.iter().any(|f| f.kind == DownloadKind::Audio));
    let list = formats
        .iter()
        .find(|f| f.kind == DownloadKind::Playlist)
        .expect("lista de la radio")
        .clone();
    assert_eq!(list.label, "Lista (2)");
    assert_eq!(formats.last().map(|f| f.id.as_str()), Some("playlist"));
    let video = formats
        .iter()
        .find(|f| f.kind == DownloadKind::Video)
        .cloned()
        .expect("formato de video de la radio");
    let mix_dir = root.join("out").join("watchmix-video");
    let mix_id = panel
        .engine()
        .enqueue(mix_url, video, Some(mix_dir.clone()));
    assert!(panel.engine().wait_idle(WAIT));
    let entry = panel.engine().entry(mix_id).expect("entrada de radio");
    assert_eq!(
        entry.state,
        DownloadState::Completed,
        "error={:?}",
        entry.error
    );
    assert_eq!(
        entry.file_path.as_deref(),
        Some(mix_dir.join("Video abierto.mp4").as_path())
    );
    assert!(!mix_dir.join("1 - Uno.mp4").exists());

    // 11. MP3: el backend pasa -x/--audio-format mp3 y localiza el .mp3 resultante.
    let mp3_format = DownloadFormat::new("mp3:best", "MP3", "mp3", DownloadKind::Audio);
    let mp3_id = panel.engine().enqueue(
        "https://fake.test/mp3",
        mp3_format,
        Some(root.join("out").join("mp3")),
    );
    assert!(panel.engine().wait_idle(WAIT));
    let entry = panel.engine().entry(mp3_id).expect("entrada mp3");
    assert_eq!(
        entry.state,
        DownloadState::Completed,
        "error={:?}",
        entry.error
    );
    assert_eq!(entry.kind, DownloadKind::Audio);
    let mp3_path = entry.file_path.expect("ruta mp3");
    assert_eq!(mp3_path, root.join("out").join("mp3").join("Tema.mp3"));
    assert!(mp3_path.is_file());

    drop(panel);
}

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn playing() -> MediaSnapshot {
    MediaSnapshot {
        title: "Canción".into(),
        artist: "Artista".into(),
        album: "Álbum".into(),
        status: PlaybackStatus::Playing,
        position_ms: 30_000,
        duration_ms: 120_000,
        can_play: true,
        can_pause: true,
        can_next: true,
        can_previous: true,
        source_app: "Spotify".into(),
    }
}

fn fake_panel(
    snapshot: MediaSnapshot,
) -> (
    MusicPanel,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
) {
    let plays = Arc::new(AtomicUsize::new(0));
    let nexts = Arc::new(AtomicUsize::new(0));
    let prevs = Arc::new(AtomicUsize::new(0));
    let panel = MusicPanel::from_source(Box::new(FakeSource {
        snapshot,
        plays: Arc::clone(&plays),
        nexts: Arc::clone(&nexts),
        prevs: Arc::clone(&prevs),
        cover: Arc::new(Mutex::new(None)),
        cover_requests: Arc::new(AtomicUsize::new(0)),
    }));
    (panel, plays, nexts, prevs)
}

#[test]
fn portada_se_pide_al_cambiar_pista_y_se_limpia_sin_sesion() {
    let cover = Arc::new(Mutex::new(None));
    let requests = Arc::new(AtomicUsize::new(0));
    let mut panel = MusicPanel::from_source(Box::new(FakeSource {
        snapshot: playing(),
        plays: Arc::new(AtomicUsize::new(0)),
        nexts: Arc::new(AtomicUsize::new(0)),
        prevs: Arc::new(AtomicUsize::new(0)),
        cover: Arc::clone(&cover),
        cover_requests: Arc::clone(&requests),
    }));
    let snapshot = playing();
    // Primera petición: aún no hay bytes y se reintenta en el siguiente dibujo.
    panel.refresh_cover(&snapshot);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert!(panel.cover.is_none());
    panel.refresh_cover(&snapshot);
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    // Llegan los bytes: se guardan y no se vuelve a pedir mientras siga la pista.
    *cover.lock().unwrap() = Some(vec![1, 2, 3]);
    panel.refresh_cover(&snapshot);
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    assert_eq!(panel.cover.as_deref(), Some(&[1, 2, 3][..]));
    panel.refresh_cover(&snapshot);
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    assert_eq!(panel.cover.as_deref(), Some(&[1, 2, 3][..]));
    // Cambia la pista: se descarta la portada anterior y se vuelve a pedir.
    let mut otra = playing();
    otra.title = "Otra".into();
    panel.refresh_cover(&otra);
    assert_eq!(requests.load(Ordering::SeqCst), 4);
    assert!(panel.cover.is_none());
    // Sin sesión se limpia la portada y se descartan bytes pendientes.
    *cover.lock().unwrap() = Some(vec![9]);
    let vacia = MediaSnapshot::default();
    panel.refresh_cover(&vacia);
    assert!(panel.cover.is_none());
    assert!(panel.cover_key.is_none());
    assert!(cover.lock().unwrap().is_none());
    assert_eq!(requests.load(Ordering::SeqCst), 4);
}

#[test]
fn formatea_tiempos() {
    assert_eq!(format_time(0), "0:00");
    assert_eq!(format_time(5_000), "0:05");
    assert_eq!(format_time(65_000), "1:05");
    assert_eq!(format_time(3_599_000), "59:59");
    assert_eq!(format_time(3_600_000), "1:00:00");
    assert_eq!(format_time(3_723_000), "1:02:03");
}

#[test]
fn formatea_tiempo_restante() {
    assert_eq!(format_remaining(0, 65_000), "-1:05");
    assert_eq!(format_remaining(53_000, 65_000), "-0:12");
    assert_eq!(format_remaining(30_000, 3_723_000), "-1:01:33");
    assert_eq!(format_remaining(10_000, 0), "--:--");
    // Posición por encima de la duración se satura en cero.
    assert_eq!(format_remaining(200_000, 60_000), "-0:00");
}

#[test]
fn fraccion_de_progreso() {
    let mut snapshot = playing();
    assert_eq!(progress_fraction(&snapshot), Some(0.25));
    snapshot.position_ms = 0;
    assert_eq!(progress_fraction(&snapshot), Some(0.0));
    snapshot.position_ms = 500_000;
    assert_eq!(progress_fraction(&snapshot), Some(1.0));
    snapshot.duration_ms = 0;
    assert_eq!(progress_fraction(&snapshot), None);
}

#[test]
fn controles_segun_estado_y_permisos() {
    let mut snapshot = MediaSnapshot::default();
    assert_eq!(controls_enabled(&snapshot), (false, false, false));

    snapshot.can_play = true;
    snapshot.can_previous = true;
    snapshot.status = PlaybackStatus::Paused;
    assert_eq!(controls_enabled(&snapshot), (true, true, false));

    let mut snapshot = playing();
    assert_eq!(controls_enabled(&snapshot), (true, true, true));

    // Sonando, reproducir/pausar depende de can_pause, no de can_play.
    snapshot.can_pause = false;
    assert_eq!(controls_enabled(&snapshot), (true, false, true));
}

#[test]
fn detecta_sesion_activa() {
    let mut snapshot = MediaSnapshot::default();
    assert!(!has_session(&snapshot));
    snapshot.status = PlaybackStatus::Closed;
    snapshot.title = "Algo".into();
    assert!(has_session(&snapshot));
    snapshot.title.clear();
    snapshot.status = PlaybackStatus::Stopped;
    assert!(!has_session(&snapshot));
    snapshot.status = PlaybackStatus::Paused;
    assert!(has_session(&snapshot));
}

#[test]
fn teclado_controla_la_reproduccion() {
    let (mut panel, plays, nexts, prevs) = fake_panel(playing());
    assert!(panel.key(VK_SPACE, false, false));
    assert_eq!(plays.load(Ordering::SeqCst), 1);
    assert!(panel.key(VK_LEFT, false, false));
    assert_eq!(prevs.load(Ordering::SeqCst), 1);
    assert!(panel.key(VK_RIGHT, false, false));
    assert_eq!(nexts.load(Ordering::SeqCst), 1);

    // Con Ctrl o Mayús no se ejecuta nada.
    assert!(!panel.key(VK_SPACE, true, false));
    assert!(!panel.key(VK_LEFT, false, true));
    assert_eq!(plays.load(Ordering::SeqCst), 1);
    assert_eq!(prevs.load(Ordering::SeqCst), 1);

    // Teclas ajenas se ignoran.
    assert!(!panel.key(0x41, false, false));
}

#[test]
fn controles_desactivados_se_ignoran() {
    let mut snapshot = playing();
    snapshot.can_play = false;
    snapshot.can_pause = false;
    snapshot.can_next = false;
    snapshot.can_previous = false;
    let (mut panel, plays, nexts, prevs) = fake_panel(snapshot);
    assert!(!panel.key(VK_SPACE, false, false));
    assert!(!panel.key(VK_LEFT, false, false));
    assert!(!panel.key(VK_RIGHT, false, false));
    assert!(!panel.key(VK_SPACE, false, false));
    assert_eq!(plays.load(Ordering::SeqCst), 0);
    assert_eq!(prevs.load(Ordering::SeqCst), 0);
    assert_eq!(nexts.load(Ordering::SeqCst), 0);
    // Sin dibujo previo, un clic fuera de botones no hace nada.
    assert_eq!(panel.click(10.0, 10.0), None);
    assert_eq!(plays.load(Ordering::SeqCst), 0);
}

#[test]
fn sin_entrada_de_texto_ni_portapapeles() {
    let (mut panel, _, _, _) = fake_panel(playing());
    assert!(!panel.is_typing());
    assert!(!panel.char_input('a'));
    assert!(!panel.wheel(120));
    assert!(!panel.paste("texto"));
    assert_eq!(panel.copy(), None);
    assert_eq!(panel.click(10.0, 10.0), None);
    assert_eq!(panel.snapshot(), playing());
}

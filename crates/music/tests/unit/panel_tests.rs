use super::*;
use dux_ui::HitMap;
use std::sync::atomic::Ordering;

const WINDOW: (f32, f32) = (600.0, 278.0);
const EMBED: (f32, f32) = (568.0, 204.0);
const DARK: Theme = Theme::dark();
const LIGHT: Theme = Theme::light();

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
        can_seek: true,
        can_shuffle: true,
        shuffle: Some(false),
        can_repeat: true,
        repeat: Some(RepeatMode::Off),
        source_app: "Spotify".into(),
    }
}

fn fake(snapshot: MediaSnapshot) -> (MusicPanel, FakeSource) {
    let source = FakeSource::new(snapshot);
    (MusicPanel::from_source(Box::new(source.clone())), source)
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn se_overlapan(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn init_com() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// Dibuja el panel en un bitmap sin ventana; `None` si el entorno no tiene Direct2D.
fn render(
    panel: &mut MusicPanel,
    theme: &Theme,
    size: (f32, f32),
    embedded: bool,
) -> Option<HitMap> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    init_com();
    let target = BitmapTarget::new(size.0.round() as u32, size.1.round() as u32).ok()?;
    let dwrite = dwrite_factory().ok()?;
    let mut hits = None;
    target
        .draw(|rt| {
            let map = paint_target(rt, &dwrite, 1.0, |painter| {
                painter.clear(theme.window);
                if embedded {
                    panel.draw_embedded(painter, theme, size)
                } else {
                    panel.draw(painter, theme, size)
                }
            })?;
            hits = Some(map);
            Ok(())
        })
        .ok()?;
    hits
}

/// Portada PNG de prueba con degradado e icono, generada con el pintor real.
fn fake_cover_png() -> Option<Vec<u8>> {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    init_com();
    let target = BitmapTarget::new(224, 224).ok()?;
    let dwrite = dwrite_factory().ok()?;
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 2.0, |painter| {
                painter.clear(Rgba::BLACK);
                painter.linear_gradient(
                    Rect::new(0.0, 0.0, 112.0, 112.0),
                    0.0,
                    &[
                        (0.0, Rgba(46, 44, 110, 255)),
                        (0.55, Rgba(122, 58, 148, 255)),
                        (1.0, Rgba(226, 104, 122, 255)),
                    ],
                )?;
                painter.rounded_rect(
                    Rect::new(30.0, 30.0, 52.0, 52.0),
                    26.0,
                    Rgba(255, 255, 255, 28),
                )?;
                painter.icon(
                    GLYPH_MUSIC,
                    Rect::new(30.0, 30.0, 52.0, 52.0),
                    26.0,
                    Rgba(255, 255, 255, 230),
                    Align::Center,
                )
            })
        })
        .ok()?;
    // Nombre único: los tests del mismo proceso corren en paralelo y comparten PID.
    static SECUENCIA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let turno = SECUENCIA.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "dux-music-cover-{}-{turno}.png",
        std::process::id()
    ));
    target.save_png(&path).ok()?;
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    Some(bytes)
}

#[test]
fn portada_se_pide_una_vez_por_pista_y_se_limpia_sin_sesion() {
    let (mut panel, source) = fake(playing());
    let snapshot = playing();
    // Primera petición: aún no hay bytes y no se repite en cada dibujo.
    panel.refresh_cover(&snapshot);
    assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 1);
    assert!(panel.cover.is_none());
    panel.refresh_cover(&snapshot);
    assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 1);
    // Llegan bytes que no son una imagen: se descartan y no se vuelve a pedir.
    *source.inner.cover.lock().unwrap() = Some(vec![1, 2, 3]);
    panel.refresh_cover(&snapshot);
    assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 1);
    assert!(panel.cover.is_none());
    panel.refresh_cover(&snapshot);
    assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 1);
    // Cambia la pista: se descarta la portada anterior y se pide la nueva una vez.
    let mut otra = playing();
    otra.title = "Otra".into();
    panel.refresh_cover(&otra);
    assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 2);
    assert!(panel.cover.is_none());
    // Con un PNG válido se decodifica una vez, en tamaño reducido, y no se vuelve a pedir.
    if let Some(bytes) = fake_cover_png() {
        *source.inner.cover.lock().unwrap() = Some(bytes);
        panel.refresh_cover(&otra);
        assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 2);
        let image = panel.cover.as_ref().expect("portada decodificada");
        assert!(image.width() > 0 && image.height() > 0);
        assert!(image.width() <= COVER_MAX_PX && image.height() <= COVER_MAX_PX);
        panel.refresh_cover(&otra);
        assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 2);
    }
    // Sin sesión se limpia la portada y se descartan bytes pendientes.
    *source.inner.cover.lock().unwrap() = Some(vec![9]);
    let vacia = MediaSnapshot::default();
    panel.refresh_cover(&vacia);
    assert!(panel.cover.is_none());
    assert!(panel.cover_key.is_none());
    assert!(source.inner.cover.lock().unwrap().is_none());
    assert_eq!(source.inner.cover_requests.load(Ordering::SeqCst), 2);
}

#[test]
fn quiere_ticks_solo_mientras_reproduce() {
    let (panel, _) = fake(playing());
    assert!(panel.wants_ticks());
    let mut pausa = playing();
    pausa.status = PlaybackStatus::Paused;
    let (panel, _) = fake(pausa);
    assert!(!panel.wants_ticks());
    let (panel, _) = fake(MediaSnapshot::default());
    assert!(!panel.wants_ticks());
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
fn funciones_puras_de_busqueda() {
    assert_eq!(position_from_fraction(0.5, 120_000), 60_000);
    assert_eq!(position_from_fraction(1.0, 120_000), 120_000);
    assert_eq!(position_from_fraction(2.0, 120_000), 120_000);
    assert_eq!(position_from_fraction(-1.0, 120_000), 0);
    assert_eq!(position_from_fraction(f32::NAN, 120_000), 0);
    assert_eq!(position_from_fraction(f32::INFINITY, 120_000), 0);
    assert_eq!(position_from_fraction(f32::NEG_INFINITY, 120_000), 0);
    assert_eq!(position_from_fraction(0.5, 0), 0);

    let track = Rect::new(100.0, 0.0, 200.0, 20.0);
    assert_eq!(fraction_at_x(track, 100.0), 0.0);
    assert_eq!(fraction_at_x(track, 200.0), 0.5);
    assert_eq!(fraction_at_x(track, 300.0), 1.0);
    assert_eq!(fraction_at_x(track, 50.0), 0.0);
    assert_eq!(fraction_at_x(track, 999.0), 1.0);
    assert_eq!(fraction_at_x(Rect::new(0.0, 0.0, 0.0, 20.0), 10.0), 0.0);

    let snapshot = playing();
    assert_eq!(seek_target_from_fraction(&snapshot, 0.5), Some(60_000));
    assert_eq!(seek_target_from_fraction(&snapshot, 9.0), Some(120_000));
    let mut sin = snapshot.clone();
    sin.can_seek = false;
    assert!(!can_seek(&sin));
    assert_eq!(seek_target_from_fraction(&sin, 0.5), None);
    let mut cero = snapshot.clone();
    cero.duration_ms = 0;
    assert!(!can_seek(&cero));
    assert_eq!(seek_target_from_fraction(&cero, 0.5), None);

    assert_eq!(seek_step(&snapshot, 5_000), Some(35_000));
    assert_eq!(seek_step(&snapshot, -30_000), Some(0));
    assert_eq!(seek_step(&snapshot, 500_000), Some(120_000));
    assert_eq!(seek_step(&sin, 5_000), None);
    assert_eq!(seek_step(&cero, 5_000), None);
    let mut inicio = snapshot.clone();
    inicio.position_ms = 0;
    assert_eq!(seek_step(&inicio, -5_000), None);
    let mut fin = snapshot.clone();
    fin.position_ms = 120_000;
    assert_eq!(seek_step(&fin, 5_000), None);
}

#[test]
fn teclado_controla_reproduccion_y_busqueda() {
    let (mut panel, source) = fake(playing());
    assert!(panel.key(VK_SPACE, false, false));
    assert_eq!(source.inner.plays.load(Ordering::SeqCst), 1);
    // Flechas sin modificadores: ±5 s sobre la posición actual.
    assert!(panel.key(VK_RIGHT, false, false));
    assert!(panel.key(VK_LEFT, false, false));
    assert_eq!(*source.inner.seeks.lock().unwrap(), vec![35_000, 30_000]);
    // Mayús: ±30 s.
    assert!(panel.key(VK_RIGHT, false, true));
    assert!(panel.key(VK_LEFT, false, true));
    assert_eq!(
        *source.inner.seeks.lock().unwrap(),
        vec![35_000, 30_000, 60_000, 30_000]
    );
    // Ctrl+flechas: pista anterior/siguiente (también con Mayús pulsado).
    assert!(panel.key(VK_LEFT, true, false));
    assert!(panel.key(VK_RIGHT, true, false));
    assert!(panel.key(VK_LEFT, true, true));
    assert_eq!(source.inner.prevs.load(Ordering::SeqCst), 2);
    assert_eq!(source.inner.nexts.load(Ordering::SeqCst), 1);
    assert_eq!(source.inner.seeks.lock().unwrap().len(), 4);
    // Ctrl o Mayús con Espacio no hacen nada; teclas ajenas se ignoran.
    assert!(!panel.key(VK_SPACE, true, false));
    assert!(!panel.key(VK_SPACE, false, true));
    assert!(!panel.key(VK_SPACE, true, true));
    assert_eq!(source.inner.plays.load(Ordering::SeqCst), 1);
    assert!(!panel.key(0x41, false, false));
    assert!(!panel.key(0x41, true, false));
}

#[test]
fn seek_por_teclado_limita_a_cero_y_duracion() {
    let mut snapshot = playing();
    snapshot.position_ms = 2_000;
    let (mut panel, source) = fake(snapshot);
    assert!(panel.key(VK_LEFT, false, false));
    assert_eq!(*source.inner.seeks.lock().unwrap(), vec![0]);
    // Ya en el inicio: no se repite la llamada.
    assert!(!panel.key(VK_LEFT, false, false));
    assert!(!panel.key(VK_LEFT, false, true));
    assert_eq!(source.inner.seeks.lock().unwrap().len(), 1);

    // Cerca del final: se limita a la duración y luego no hace nada.
    let mut snapshot = playing();
    snapshot.position_ms = 119_000;
    let (mut panel, source) = fake(snapshot);
    assert!(panel.key(VK_RIGHT, false, false));
    assert!(!panel.key(VK_RIGHT, false, false));
    assert!(!panel.key(VK_RIGHT, false, true));
    assert_eq!(*source.inner.seeks.lock().unwrap(), vec![120_000]);
}

#[test]
fn controles_desactivados_se_ignoran() {
    let mut snapshot = playing();
    snapshot.can_play = false;
    snapshot.can_pause = false;
    snapshot.can_next = false;
    snapshot.can_previous = false;
    snapshot.can_seek = false;
    snapshot.can_shuffle = false;
    snapshot.can_repeat = false;
    snapshot.shuffle = None;
    snapshot.repeat = None;
    let (mut panel, source) = fake(snapshot);
    assert!(!panel.key(VK_SPACE, false, false));
    assert!(!panel.key(VK_LEFT, false, false));
    assert!(!panel.key(VK_RIGHT, false, false));
    assert!(!panel.key(VK_RIGHT, false, true));
    assert!(!panel.key(VK_LEFT, true, false));
    assert!(!panel.key(VK_RIGHT, true, false));
    assert_eq!(source.inner.plays.load(Ordering::SeqCst), 0);
    assert_eq!(source.inner.prevs.load(Ordering::SeqCst), 0);
    assert_eq!(source.inner.nexts.load(Ordering::SeqCst), 0);
    assert!(source.inner.seeks.lock().unwrap().is_empty());

    let Some(hits) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    // Sin permisos no hay botones de aleatorio/repetir ni la barra inicia arrastre.
    assert!(
        !hits
            .regions()
            .iter()
            .any(|region| region.id == SHUFFLE_ID || region.id == REPEAT_ID)
    );
    assert!(panel.shuffle_rect.is_none());
    assert!(panel.repeat_rect.is_none());
    let track = panel.seek_track.expect("pista");
    let (x, y) = (track.x + track.w * 0.5, track.y + track.h * 0.5);
    assert_eq!(panel.click(x, y), None);
    assert!(!panel.is_dragging());
    assert!(!panel.mouse_up(x, y));
    assert!(source.inner.seeks.lock().unwrap().is_empty());

    // Sin dibujo previo (o fuera de botones) un clic no hace nada.
    let (mut panel, source) = fake(MediaSnapshot::default());
    assert_eq!(panel.click(10.0, 10.0), None);
    assert!(!panel.mouse_up(10.0, 10.0));
    assert!(!panel.cancel_drag());
    assert_eq!(source.inner.plays.load(Ordering::SeqCst), 0);
}

#[test]
fn clic_en_controles_actua_sobre_la_sesion() {
    let (mut panel, source) = fake(playing());
    let Some(hits) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    // Cada control registra su región y el centro del botón apunta a ella.
    let play = panel.play_rect.expect("play");
    let (px, py) = center(play);
    assert_eq!(hits.hit(px, py), Some(PLAY_ID));
    let prev = panel.prev_rect.expect("prev");
    assert_eq!(hits.hit(center(prev).0, center(prev).1), Some(PREV_ID));
    let next = panel.next_rect.expect("next");
    assert_eq!(hits.hit(center(next).0, center(next).1), Some(NEXT_ID));
    let shuffle = panel.shuffle_rect.expect("shuffle");
    assert_eq!(
        hits.hit(center(shuffle).0, center(shuffle).1),
        Some(SHUFFLE_ID)
    );
    let repeat = panel.repeat_rect.expect("repeat");
    assert_eq!(
        hits.hit(center(repeat).0, center(repeat).1),
        Some(REPEAT_ID)
    );
    let track = panel.seek_track.expect("pista");
    assert_eq!(
        hits.hit(track.x + track.w * 0.5, track.y + track.h * 0.5),
        Some(SEEK_ID)
    );

    assert_eq!(panel.click(px, py), None);
    assert_eq!(source.inner.plays.load(Ordering::SeqCst), 1);
    panel.click(center(prev).0, center(prev).1);
    panel.click(center(next).0, center(next).1);
    assert_eq!(source.inner.prevs.load(Ordering::SeqCst), 1);
    assert_eq!(source.inner.nexts.load(Ordering::SeqCst), 1);

    // Aleatorio: alterna con el estado leído de la sesión.
    panel.click(center(shuffle).0, center(shuffle).1);
    assert_eq!(*source.inner.shuffles.lock().unwrap(), vec![true]);
    assert_eq!(panel.snapshot().shuffle, Some(true));
    panel.click(center(shuffle).0, center(shuffle).1);
    assert_eq!(*source.inner.shuffles.lock().unwrap(), vec![true, false]);
    assert_eq!(panel.snapshot().shuffle, Some(false));

    // Repetir: sin repetición -> lista -> pista -> sin repetición.
    panel.click(center(repeat).0, center(repeat).1);
    assert_eq!(panel.snapshot().repeat, Some(RepeatMode::All));
    panel.click(center(repeat).0, center(repeat).1);
    assert_eq!(panel.snapshot().repeat, Some(RepeatMode::One));
    panel.click(center(repeat).0, center(repeat).1);
    assert_eq!(panel.snapshot().repeat, Some(RepeatMode::Off));
    assert_eq!(source.inner.repeats.load(Ordering::SeqCst), 3);
    // Ningún clic de botón inició un arrastre de la barra.
    assert!(!panel.is_dragging());
    assert!(source.inner.seeks.lock().unwrap().is_empty());
}

#[test]
fn barra_clic_y_soltar_busca_en_la_fraccion() {
    let (mut panel, source) = fake(playing());
    let Some(_) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    let track = panel.seek_track.expect("pista");
    let y = track.y + track.h / 2.0;
    // El clic inicia el arrastre con vista previa; todavía no busca.
    assert_eq!(panel.click(track.x + track.w * 0.5, y), None);
    assert!(panel.is_dragging());
    assert!(source.inner.seeks.lock().unwrap().is_empty());
    assert!(panel.mouse_up(track.x + track.w * 0.5, y));
    assert!(!panel.is_dragging());
    assert_eq!(*source.inner.seeks.lock().unwrap(), vec![60_000]);

    // Un clic cerca del extremo derecho nunca supera la duración.
    assert!(render(&mut panel, &DARK, EMBED, true).is_some());
    let track = panel.seek_track.expect("pista");
    panel.click(track.x + track.w * 0.999, y);
    assert!(panel.mouse_up(track.x + track.w * 0.999, y));
    let seeks = source.inner.seeks.lock().unwrap().clone();
    assert_eq!(seeks.len(), 2);
    let ultimo = *seeks.last().unwrap();
    assert!((118_000..=120_000).contains(&ultimo), "{ultimo}");

    // Un segundo clic sin soltar el anterior reinicia la vista previa sin buscar.
    panel.click(track.x + track.w * 0.2, y);
    assert!(panel.mouse_move(track.x + track.w * 0.3, y));
    panel.click(track.x + track.w * 0.8, y);
    assert!((panel.drag.unwrap() - 0.8).abs() < 1e-5);
    assert_eq!(source.inner.seeks.lock().unwrap().len(), 2);
    // Un clic en un botón descarta el arrastre pendiente y ejecuta el botón.
    panel.click(
        center(panel.play_rect.unwrap()).0,
        center(panel.play_rect.unwrap()).1,
    );
    assert!(!panel.is_dragging());
    assert!(!panel.mouse_up(track.x + track.w * 0.8, y));

    // mouse_up sin arrastre no hace nada.
    assert!(!panel.mouse_up(0.0, 0.0));
}

#[test]
fn arrastre_muestra_vista_previa_y_confirma_al_soltar() {
    let (mut panel, source) = fake(playing());
    let Some(_) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    let track = panel.seek_track.expect("pista");
    let y = track.y + track.h / 2.0;
    panel.click(track.x + track.w * 0.25, y);
    assert_eq!(panel.drag, Some(0.25));

    // Movimiento dentro de la pista actualiza la vista previa sin buscar todavía.
    assert!(panel.mouse_move(track.x + track.w * 0.75, y));
    assert_eq!(panel.drag, Some(0.75));
    assert!(!panel.mouse_move(track.x + track.w * 0.75, y));
    assert_eq!(panel.drag, Some(0.75));

    // Fuera de la pista por la derecha se limita al final; en vertical sigue arrastrando.
    assert!(panel.mouse_move(track.x + track.w + 100.0, y));
    assert_eq!(panel.drag, Some(1.0));
    assert!(!panel.mouse_move(track.x + track.w + 200.0, y));
    assert!(panel.mouse_move(track.x - 100.0, y));
    assert_eq!(panel.drag, Some(0.0));
    assert!(panel.mouse_move(track.x + track.w * 0.6, y - 40.0));
    assert!((panel.drag.unwrap() - 0.6).abs() < 1e-5);
    assert!(source.inner.seeks.lock().unwrap().is_empty());
    // La instantánea no cambia hasta soltar.
    assert_eq!(panel.snapshot().position_ms, 30_000);

    assert!(panel.mouse_up(track.x + track.w * 0.6, y));
    assert!(!panel.is_dragging());
    let seeks = source.inner.seeks.lock().unwrap().clone();
    assert_eq!(seeks.len(), 1);
    assert!((seeks[0] as i64 - 72_000).abs() <= 1, "{}", seeks[0]);
    assert_eq!(panel.snapshot().position_ms, seeks[0]);
}

#[test]
fn arrastre_en_los_extremos_busca_cero_y_duracion() {
    let (mut panel, source) = fake(playing());
    let Some(_) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    let track = panel.seek_track.expect("pista");
    let y = track.y + track.h / 2.0;
    // Arrastrar muy a la izquierda se limita a 0.
    panel.click(track.x + track.w * 0.5, y);
    assert!(panel.mouse_move(track.x - 50.0, y));
    assert_eq!(panel.drag, Some(0.0));
    assert!(panel.mouse_up(track.x - 50.0, y));
    assert_eq!(*source.inner.seeks.lock().unwrap(), vec![0]);
    // Arrastrar muy a la derecha se limita a la duración.
    panel.click(track.x + track.w * 0.5, y);
    assert!(panel.mouse_move(track.x + track.w + 100.0, y));
    assert_eq!(panel.drag, Some(1.0));
    assert!(panel.mouse_up(track.x + track.w + 100.0, y));
    assert_eq!(*source.inner.seeks.lock().unwrap(), vec![0, 120_000]);
}

#[test]
fn cancelar_arrastre_no_busca() {
    let (mut panel, source) = fake(playing());
    let Some(_) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    assert!(!panel.cancel_drag());
    let track = panel.seek_track.expect("pista");
    let y = track.y + track.h / 2.0;
    panel.click(track.x + track.w * 0.4, y);
    assert!(panel.mouse_move(track.x + track.w * 0.8, y));
    assert!(panel.is_dragging());
    assert_eq!(panel.hover, Some(Control::Seek));

    assert!(panel.cancel_drag());
    assert!(!panel.is_dragging());
    assert!(panel.drag.is_none());
    assert!(!panel.cancel_drag());
    assert!(!panel.mouse_up(track.x + track.w * 0.8, y));
    assert!(source.inner.seeks.lock().unwrap().is_empty());
    assert_eq!(panel.snapshot().position_ms, 30_000);
}

#[test]
fn mouse_move_actualiza_el_hover() {
    let (mut panel, _source) = fake(playing());
    let Some(_) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    assert_eq!(panel.hover, None);
    assert!(!panel.mouse_move(2.0, 2.0));
    let play = center(panel.play_rect.unwrap());
    assert!(panel.mouse_move(play.0, play.1));
    assert_eq!(panel.hover, Some(Control::PlayPause));
    assert!(!panel.mouse_move(play.0, play.1));
    let prev = center(panel.prev_rect.unwrap());
    assert!(panel.mouse_move(prev.0, prev.1));
    assert_eq!(panel.hover, Some(Control::Previous));
    let next = center(panel.next_rect.unwrap());
    assert!(panel.mouse_move(next.0, next.1));
    assert_eq!(panel.hover, Some(Control::Next));
    let shuffle = center(panel.shuffle_rect.unwrap());
    assert!(panel.mouse_move(shuffle.0, shuffle.1));
    assert_eq!(panel.hover, Some(Control::Shuffle));
    let repeat = center(panel.repeat_rect.unwrap());
    assert!(panel.mouse_move(repeat.0, repeat.1));
    assert_eq!(panel.hover, Some(Control::Repeat));
    // La zona de la barra tiene 20 DIP de alto: basta con estar cerca de la pista.
    let track = panel.seek_track.unwrap();
    assert!(panel.mouse_move(track.x + track.w * 0.5, track.y + 2.0));
    assert_eq!(panel.hover, Some(Control::Seek));
    assert!(panel.mouse_move(2.0, 2.0));
    assert_eq!(panel.hover, None);
}

#[test]
fn barra_sin_duracion_no_busca() {
    let mut snapshot = playing();
    snapshot.duration_ms = 0;
    snapshot.status = PlaybackStatus::Stopped;
    let (mut panel, source) = fake(snapshot);
    let Some(hits) = render(&mut panel, &DARK, EMBED, true) else {
        return;
    };
    // Sin duración la barra indeterminada se dibuja pero no inicia arrastre.
    assert!(hits.regions().iter().any(|region| region.id == SEEK_ID));
    let track = panel.seek_track.expect("pista");
    panel.click(track.x + track.w * 0.5, track.y + track.h * 0.5);
    assert!(!panel.is_dragging());
    assert!(!panel.mouse_up(track.x + track.w * 0.5, track.y + track.h * 0.5));
    assert!(!panel.key(VK_RIGHT, false, false));
    assert!(source.inner.seeks.lock().unwrap().is_empty());
}

#[test]
fn ancho_estrecho_oculta_aleatorio_y_repetir() {
    let (mut panel, source) = fake(playing());
    let Some(hits) = render(&mut panel, &DARK, (360.0, 204.0), true) else {
        return;
    };
    assert!(panel.shuffle_rect.is_none());
    assert!(panel.repeat_rect.is_none());
    assert!(
        !hits
            .regions()
            .iter()
            .any(|region| region.id == SHUFFLE_ID || region.id == REPEAT_ID)
    );
    assert!(panel.play_rect.is_some());
    assert!(panel.seek_track.unwrap().w > 50.0);
    // El teclado sigue funcionando.
    assert!(panel.key(VK_SPACE, false, false));
    assert_eq!(source.inner.plays.load(Ordering::SeqCst), 1);
}

#[test]
fn sin_entrada_de_texto_ni_portapapeles() {
    let (mut panel, _source) = fake(playing());
    assert!(!panel.is_typing());
    assert!(!panel.char_input('a'));
    assert!(!panel.wheel(120));
    assert!(!panel.paste("texto"));
    assert_eq!(panel.copy(), None);
    assert_eq!(panel.click(10.0, 10.0), None);
    assert_eq!(panel.snapshot(), playing());
}

#[test]
fn render_oscuro_y_claro_con_y_sin_caratula_y_sesion() {
    init_com();
    let cover = fake_cover_png();
    let sizes = [(WINDOW, false), (EMBED, true), ((588.0, 258.0), true)];
    for theme in [Theme::dark(), Theme::light()] {
        for (size, embedded) in sizes {
            for snapshot in [playing(), MediaSnapshot::default()] {
                for with_cover in [false, true] {
                    let (mut panel, source) = fake(snapshot.clone());
                    if with_cover && let Some(bytes) = cover.clone() {
                        *source.inner.cover.lock().unwrap() = Some(bytes);
                    }
                    let Some(hits) = render(&mut panel, &theme, size, embedded) else {
                        return;
                    };
                    for region in hits.regions() {
                        let r = region.rect;
                        assert!(r.x >= 0.0 && r.y >= 0.0, "{region:?} en {size:?}");
                        assert!(r.x + r.w > r.x && r.y + r.h > r.y, "{region:?}");
                        assert!(
                            r.x + r.w <= size.0 + 0.01 && r.y + r.h <= size.1 + 0.01,
                            "{region:?} fuera de {size:?}"
                        );
                    }
                    if !has_session(&snapshot) {
                        assert!(hits.regions().is_empty());
                        continue;
                    }
                    let ids: Vec<&str> = hits.regions().iter().map(|r| r.id).collect();
                    for id in [SEEK_ID, PREV_ID, PLAY_ID, NEXT_ID, SHUFFLE_ID, REPEAT_ID] {
                        assert!(
                            ids.contains(&id),
                            "falta {id} en {size:?} embebido={embedded}"
                        );
                    }
                    // Los controles no se solapan entre sí ni con la zona de la barra.
                    let controls = [
                        panel.prev_rect,
                        panel.play_rect,
                        panel.next_rect,
                        panel.shuffle_rect,
                        panel.repeat_rect,
                    ];
                    let hit = panel.seek_hit.expect("zona de la barra");
                    for (index, a) in controls.iter().enumerate() {
                        let Some(a) = a else { continue };
                        assert!(a.x >= 0.0 && a.y >= 0.0);
                        assert!(a.x + a.w <= size.0 && a.y + a.h <= size.1);
                        for b in controls.iter().skip(index + 1).flatten() {
                            assert!(!se_overlapan(*a, *b), "solape {a:?} con {b:?}");
                        }
                        assert!(
                            hit.y + hit.h <= a.y + 0.01,
                            "la barra pisa {a:?} en {size:?} (fin barra {})",
                            hit.y + hit.h
                        );
                    }
                    // La pista queda dentro de la zona clicable y cabe texto a ambos lados.
                    let track = panel.seek_track.expect("pista");
                    assert!(track.x >= hit.x && track.x + track.w <= hit.x + hit.w + 0.01);
                    assert!(hit.x > 0.0 && hit.x + hit.w < size.0);
                }
            }
        }
    }
}

/// Capturas de la ronda 16. `DUX_MUSIC_SNAPSHOT=<carpeta> cargo test -p dux-music -- --ignored snapshot_de_musica`.
#[test]
#[ignore = "captura manual con DUX_MUSIC_SNAPSHOT=<carpeta>"]
fn snapshot_de_musica() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use dux_ui::paint_target;
    let Ok(dir) = std::env::var("DUX_MUSIC_SNAPSHOT") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    init_com();
    let cover = fake_cover_png();

    let save =
        |name: &str, panel: &mut MusicPanel, theme: &Theme, size: (f32, f32), embedded: bool| {
            let target =
                BitmapTarget::new(size.0.round() as u32, size.1.round() as u32).expect("bitmap");
            let dwrite = dwrite_factory().expect("dwrite");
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
                .expect("dibujo");
            target.save_png(&dir.join(name)).expect("png");
        };
    let with_cover = |snapshot: MediaSnapshot| -> (MusicPanel, FakeSource) {
        let (panel, source) = fake(snapshot);
        if let Some(bytes) = cover.clone() {
            *source.inner.cover.lock().unwrap() = Some(bytes);
        }
        (panel, source)
    };

    // 01: reproduciendo en la isla, tema oscuro, carátula real y hover en la barra.
    let (mut panel, _source) = with_cover(playing());
    let _ = render(&mut panel, &DARK, EMBED, true).expect("render");
    let track = panel.seek_track.unwrap();
    assert!(panel.mouse_move(track.x + track.w * 0.32, track.y + track.h / 2.0));
    save(
        "01-reproduciendo-oscuro.png",
        &mut panel,
        &DARK,
        EMBED,
        true,
    );

    // 02: arrastrando la barra (vista previa de cabeza y tiempo destino).
    assert_eq!(
        panel.click(track.x + track.w * 0.68, track.y + track.h / 2.0),
        None
    );
    save("02-arrastre-oscuro.png", &mut panel, &DARK, EMBED, true);
    assert!(panel.mouse_up(track.x + track.w * 0.68, track.y + track.h / 2.0));

    // 03: ventana completa en oscuro con hover en reproducir.
    let (mut panel, _source) = with_cover(playing());
    let _ = render(&mut panel, &DARK, WINDOW, false).expect("render");
    let play = center(panel.play_rect.unwrap());
    assert!(panel.mouse_move(play.0, play.1));
    save("03-ventana-oscuro.png", &mut panel, &DARK, WINDOW, false);

    // 04: tema claro en la isla con hover en la barra.
    let (mut panel, _source) = with_cover(playing());
    let _ = render(&mut panel, &LIGHT, EMBED, true).expect("render");
    let track = panel.seek_track.unwrap();
    assert!(panel.mouse_move(track.x + track.w * 0.32, track.y + track.h / 2.0));
    save(
        "04-reproduciendo-claro.png",
        &mut panel,
        &LIGHT,
        EMBED,
        true,
    );

    // 05: ventana completa en claro con hover en la barra.
    let (mut panel, _source) = with_cover(playing());
    let _ = render(&mut panel, &LIGHT, WINDOW, false).expect("render");
    let track = panel.seek_track.unwrap();
    assert!(panel.mouse_move(track.x + track.w * 0.55, track.y + track.h / 2.0));
    save("05-ventana-claro.png", &mut panel, &LIGHT, WINDOW, false);

    // 06 y 07: estado vacío en la isla (oscuro) y en ventana (claro).
    let (mut panel, _source) = fake(MediaSnapshot::default());
    save("06-vacio-oscuro.png", &mut panel, &DARK, EMBED, true);
    let (mut panel, _source) = fake(MediaSnapshot::default());
    save(
        "07-vacio-claro-ventana.png",
        &mut panel,
        &LIGHT,
        WINDOW,
        false,
    );

    // 08: sin carátula, con aleatorio activo y repetición de una pista (tema oscuro).
    let mut snapshot = playing();
    snapshot.shuffle = Some(true);
    snapshot.repeat = Some(RepeatMode::One);
    let (mut panel, _source) = fake(snapshot);
    save("08-sin-caratura-oscuro.png", &mut panel, &DARK, EMBED, true);

    // 09: reproduciendo en claro sin carátula y pausa (icono de reproducir).
    let mut snapshot = playing();
    snapshot.status = PlaybackStatus::Paused;
    snapshot.position_ms = 75_000;
    snapshot.shuffle = Some(false);
    snapshot.repeat = Some(RepeatMode::All);
    let (mut panel, _source) = fake(snapshot);
    save("09-pausa-claro.png", &mut panel, &LIGHT, EMBED, true);
}

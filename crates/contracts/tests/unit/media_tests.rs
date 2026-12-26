use super::*;

#[test]
fn instantanea_por_defecto_esta_cerrada() {
    let snapshot = MediaSnapshot::default();
    assert_eq!(snapshot.status, PlaybackStatus::Closed);
    assert!(snapshot.title.is_empty());
    assert!(!snapshot.can_play);
    assert_eq!(snapshot.position_ms, 0);
    assert_eq!(snapshot.duration_ms, 0);
    assert!(!snapshot.can_seek);
    assert!(!snapshot.can_shuffle);
    assert!(!snapshot.can_repeat);
    assert_eq!(snapshot.shuffle, None);
    assert_eq!(snapshot.repeat, None);
    assert_eq!(snapshot.repeat.unwrap_or_default(), RepeatMode::Off);
}

#[test]
fn modo_de_repeticion_cicla_sin_repetir_lista_pista() {
    assert_eq!(RepeatMode::default(), RepeatMode::Off);
    assert_eq!(RepeatMode::Off.next(), RepeatMode::All);
    assert_eq!(RepeatMode::All.next(), RepeatMode::One);
    assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
    // Tres pasos vuelven al punto de partida.
    let mut mode = RepeatMode::Off;
    for _ in 0..3 {
        mode = mode.next();
    }
    assert_eq!(mode, RepeatMode::Off);
}

/// Controlador mínimo para comprobar que el contrato expone las acciones nuevas.
struct MockController {
    snapshot: MediaSnapshot,
}

impl MediaController for MockController {
    fn snapshot(&self) -> MediaSnapshot {
        self.snapshot.clone()
    }

    fn play_pause(&self) {}

    fn next(&self) {}

    fn previous(&self) {}

    fn seek(&self, position_ms: u64) -> bool {
        self.snapshot.can_seek && position_ms <= self.snapshot.duration_ms
    }

    fn set_shuffle(&self, _on: bool) -> bool {
        self.snapshot.can_shuffle
    }

    fn cycle_repeat(&self) -> bool {
        self.snapshot.can_repeat
    }
}

#[test]
fn el_contrato_acepta_seek_aleatorio_y_repeticion() {
    let mut snapshot = MediaSnapshot {
        duration_ms: 120_000,
        can_seek: true,
        can_shuffle: true,
        can_repeat: true,
        ..MediaSnapshot::default()
    };
    let controller = MockController {
        snapshot: snapshot.clone(),
    };
    assert!(controller.seek(30_000));
    assert!(!controller.seek(200_000));
    assert!(controller.set_shuffle(true));
    assert!(controller.cycle_repeat());

    snapshot.can_seek = false;
    let controller = MockController { snapshot };
    assert!(!controller.seek(30_000));
}

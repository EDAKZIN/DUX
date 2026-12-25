use super::*;

fn cfg(hide_in_fullscreen: bool) -> IslandConfig {
    IslandConfig {
        hide_in_fullscreen,
        ..IslandConfig::default()
    }
}

#[test]
fn sin_ventanas_delante_queda_compacta() {
    assert_eq!(
        presence(ScreenState::default(), &cfg(true)),
        Presence::Compact
    );
    assert_eq!(
        presence(ScreenState::default(), &cfg(false)),
        Presence::Compact
    );
}

#[test]
fn maximizada_deja_la_muesca() {
    let state = ScreenState {
        fullscreen: false,
        covered: true,
    };
    assert_eq!(presence(state, &cfg(true)), Presence::Notch);
    assert_eq!(presence(state, &cfg(false)), Presence::Notch);
}

#[test]
fn pantalla_completa_exclusiva_oculta_la_isla() {
    let state = ScreenState {
        fullscreen: true,
        covered: false,
    };
    assert_eq!(presence(state, &cfg(true)), Presence::Hidden);
    let covered = ScreenState {
        fullscreen: true,
        covered: true,
    };
    assert_eq!(presence(covered, &cfg(true)), Presence::Hidden);
}

#[test]
fn pantalla_completa_sin_ocultar_deja_la_muesca() {
    let state = ScreenState {
        fullscreen: true,
        covered: false,
    };
    assert_eq!(presence(state, &cfg(false)), Presence::Notch);
    let covered = ScreenState {
        fullscreen: true,
        covered: true,
    };
    assert_eq!(presence(covered, &cfg(false)), Presence::Notch);
}

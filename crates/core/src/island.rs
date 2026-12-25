//! Visibilidad de la isla según lo que ocupe el monitor.
//! Lógica pura; la detección de ventanas vive en `dux-platform`.

use crate::config::IslandConfig;

/// Estado de la isla: oculta, muesca o pill compacta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Pantalla completa exclusiva con `hide_in_fullscreen`: no se muestra nada.
    Hidden,
    /// Ventana maximizada o pantalla completa sin ocultar: muesca en el borde superior.
    Notch,
    /// Pill pequeña (96×24) con hora y fecha en el escritorio o con una ventana normal.
    Compact,
}

/// Lo que hay delante de la isla en su monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenState {
    /// Una ventana en primer plano ocupa todo el monitor (juego, vídeo...).
    pub fullscreen: bool,
    /// Una ventana maximizada o ajustada tapa la franja superior central.
    pub covered: bool,
}

/// Decide cómo se muestra la isla con lo que hay en pantalla.
/// La pantalla completa exclusiva la oculta si así está configurado; una ventana
/// maximizada o ancha pegada arriba la deja en muesca; el resto, en pill compacta.
pub fn presence(state: ScreenState, cfg: &IslandConfig) -> Presence {
    if state.fullscreen && cfg.hide_in_fullscreen {
        Presence::Hidden
    } else if state.fullscreen || state.covered {
        Presence::Notch
    } else {
        Presence::Compact
    }
}

#[cfg(test)]
mod tests {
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
}

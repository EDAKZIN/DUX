//! Visibilidad de la isla según lo que ocupe el monitor.
//! Lógica pura; la detección de ventanas vive en `dux-platform`.

use crate::config::IslandConfig;

/// Estado de la isla: visible normal, reducida o escondida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Hidden,
    Slim,
    Normal,
}

/// Lo que hay delante de la isla en su monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenState {
    /// Una ventana en primer plano ocupa todo el monitor (juego, vídeo...).
    pub fullscreen: bool,
    /// Una ventana maximizada o ajustada tapa la parte superior central.
    pub covered: bool,
}

/// Decide cómo se muestra la isla con lo que hay en pantalla.
pub fn presence(state: ScreenState, cfg: &IslandConfig) -> Presence {
    if state.fullscreen && cfg.hide_in_fullscreen {
        return Presence::Hidden;
    }
    if cfg.shrink_on_maximized && (state.fullscreen || state.covered) {
        return Presence::Slim;
    }
    Presence::Normal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(hide_in_fullscreen: bool, shrink_on_maximized: bool) -> IslandConfig {
        IslandConfig {
            hide_in_fullscreen,
            shrink_on_maximized,
            ..IslandConfig::default()
        }
    }

    #[test]
    fn sin_ventanas_delante_queda_normal() {
        assert_eq!(
            presence(ScreenState::default(), &cfg(true, true)),
            Presence::Normal
        );
    }

    #[test]
    fn maximizada_reduce_si_esta_activo() {
        let state = ScreenState {
            fullscreen: false,
            covered: true,
        };
        assert_eq!(presence(state, &cfg(true, true)), Presence::Slim);
        assert_eq!(presence(state, &cfg(true, false)), Presence::Normal);
    }

    #[test]
    fn pantalla_completa_oculta_si_esta_activo() {
        let state = ScreenState {
            fullscreen: true,
            covered: true,
        };
        assert_eq!(presence(state, &cfg(true, true)), Presence::Hidden);
        assert_eq!(presence(state, &cfg(true, false)), Presence::Hidden);
    }

    #[test]
    fn pantalla_completa_sin_ocultar_cae_a_reducida_o_normal() {
        let state = ScreenState {
            fullscreen: true,
            covered: true,
        };
        assert_eq!(presence(state, &cfg(false, true)), Presence::Slim);
        assert_eq!(presence(state, &cfg(false, false)), Presence::Normal);
    }
}

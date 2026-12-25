//! Visibilidad de la isla según lo que ocupe el monitor.
//! Lógica pura; la detección de ventanas vive en `dux-platform`.

use crate::config::IslandConfig;

/// Estado de la isla: muesca en pantalla completa o pill compacta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Pantalla completa con `hide_in_fullscreen`: muesca en el borde superior.
    Notch,
    /// Pill pequeña (96×24) en cualquier otro caso.
    Compact,
}

/// Lo que hay delante de la isla en su monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenState {
    /// Una ventana en primer plano ocupa todo el monitor (juego, vídeo...).
    pub fullscreen: bool,
    /// Una ventana maximizada o ajustada tapa la parte superior; se conserva por
    /// la sonda, pero ya no cambia el tamaño de la isla.
    pub covered: bool,
}

/// Decide cómo se muestra la isla con lo que hay en pantalla.
/// La pill compacta es el único modo cerrado; solo la pantalla completa la cambia.
pub fn presence(state: ScreenState, cfg: &IslandConfig) -> Presence {
    if state.fullscreen && cfg.hide_in_fullscreen {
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
    }

    #[test]
    fn maximizada_sigue_compacta() {
        let state = ScreenState {
            fullscreen: false,
            covered: true,
        };
        assert_eq!(presence(state, &cfg(true)), Presence::Compact);
        assert_eq!(presence(state, &cfg(false)), Presence::Compact);
    }

    #[test]
    fn pantalla_completa_con_muesca_queda_en_muesca() {
        let state = ScreenState {
            fullscreen: true,
            covered: false,
        };
        assert_eq!(presence(state, &cfg(true)), Presence::Notch);
    }

    #[test]
    fn pantalla_completa_sin_muesca_queda_compacta() {
        let state = ScreenState {
            fullscreen: true,
            covered: true,
        };
        assert_eq!(presence(state, &cfg(false)), Presence::Compact);
    }
}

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
#[path = "../tests/unit/island_tests.rs"]
mod tests;

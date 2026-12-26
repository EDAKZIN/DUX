//! Funciones puras de metadatos y estado para la sesión de medios.

use dux_contracts::media::{PlaybackStatus, RepeatMode};

/// Convierte el código bruto de `GlobalSystemMediaTransportControlsSessionPlaybackStatus`.
pub fn playback_status_from_raw(raw: i32) -> PlaybackStatus {
    match raw {
        0 => PlaybackStatus::Closed,
        1 | 3 => PlaybackStatus::Stopped,
        2 => PlaybackStatus::Changing,
        4 => PlaybackStatus::Playing,
        5 => PlaybackStatus::Paused,
        _ => PlaybackStatus::Closed,
    }
}

/// Convierte el valor bruto de `MediaPlaybackAutoRepeatMode` de GSMTC
/// (`0` ninguno, `1` pista, `2` lista) al modo del contrato.
pub fn repeat_mode_from_raw(raw: i32) -> Option<RepeatMode> {
    match raw {
        0 => Some(RepeatMode::Off),
        1 => Some(RepeatMode::One),
        2 => Some(RepeatMode::All),
        _ => None,
    }
}

/// Valor bruto de `MediaPlaybackAutoRepeatMode` para un modo del contrato.
pub fn repeat_mode_to_raw(mode: RepeatMode) -> i32 {
    match mode {
        RepeatMode::Off => 0,
        RepeatMode::One => 1,
        RepeatMode::All => 2,
    }
}

/// Convierte milisegundos a ticks de 100 ns para `TryChangePlaybackPositionAsync`,
/// saturando en vez de desbordar.
pub fn ms_to_ticks(ms: u64) -> i64 {
    let max_ms = (i64::MAX / 10_000) as u64;
    (ms.min(max_ms) * 10_000) as i64
}

/// Objetivo válido para un seek: exige `can_seek` y duración conocida, y lo limita a la
/// duración para no saltar al inicio cuando el valor la supera.
pub fn seek_target(position_ms: u64, duration_ms: u64, can_seek: bool) -> Option<u64> {
    (can_seek && duration_ms > 0).then(|| position_ms.min(duration_ms))
}

/// Limpia espacios sobrantes de un texto de metadatos.
fn clean(text: &str) -> String {
    text.trim().to_string()
}

/// Normaliza título y artista. Si no hay artista pero el título tiene la forma
/// `"Artista - Título"`, separa ambos; si no hay artista usa `album_artist` como respaldo.
pub fn parse_title_artist(title: &str, artist: &str, album_artist: &str) -> (String, String) {
    let title = clean(title);
    let artist = clean(artist);
    if !artist.is_empty() {
        return (title, artist);
    }
    let album_artist = clean(album_artist);
    if !album_artist.is_empty() {
        return (title, album_artist);
    }
    if let Some((left, right)) = title.split_once(" - ") {
        let left = left.trim();
        let right = right.trim();
        if !left.is_empty() && !right.is_empty() {
            return (right.to_string(), left.to_string());
        }
    }
    (title, String::new())
}

/// Deriva un nombre legible de aplicación desde el AUMID de la sesión.
/// `"Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"` -> `"Microsoft.ZuneMusic"`;
/// `"Spotify.exe"` -> `"Spotify"`.
pub fn friendly_app_name(aumid: &str) -> String {
    let aumid = aumid.trim();
    let name = match aumid.rsplit_once('!') {
        Some((_, after)) => after,
        None => aumid,
    };
    let name = name.trim();
    let name = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name);
    name.to_string()
}

/// Milisegundos a partir de un `TimeSpan` en unidades de 100 ns, sin valores negativos.
pub fn ticks_to_ms(ticks: i64) -> u64 {
    if ticks <= 0 {
        0
    } else {
        (ticks / 10_000) as u64
    }
}

/// Calcula duración y posición (ms) desde el timeline bruto: `end` y `start` en ticks de
/// 100 ns y `position` en las mismas unidades. La posición se limita a la duración si se conoce.
pub fn timeline_ms(start_ticks: i64, end_ticks: i64, position_ticks: i64) -> (u64, u64) {
    let duration = ticks_to_ms(end_ticks.saturating_sub(start_ticks));
    let mut position = ticks_to_ms(position_ticks);
    if duration > 0 && position > duration {
        position = duration;
    }
    (position, duration)
}

#[cfg(test)]
#[path = "../tests/unit/metadata_tests.rs"]
mod tests;

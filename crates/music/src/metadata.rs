//! Funciones puras de metadatos y estado para la sesión de medios.

use dux_contracts::media::PlaybackStatus;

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
mod tests {
    use super::*;

    #[test]
    fn separa_artista_y_titulo_cuando_falta_el_artista() {
        assert_eq!(
            parse_title_artist("Daft Punk - One More Time", "", ""),
            ("One More Time".to_string(), "Daft Punk".to_string())
        );
        assert_eq!(
            parse_title_artist("  Artista - Título - Remix ", "", ""),
            ("Título - Remix".to_string(), "Artista".to_string())
        );
        assert_eq!(
            parse_title_artist("Solo un título", "", ""),
            ("Solo un título".to_string(), String::new())
        );
    }

    #[test]
    fn respeta_artista_explicito_y_usa_album_artist_de_respaldo() {
        assert_eq!(
            parse_title_artist(" Título ", " Artista ", " Álbum Artista "),
            ("Título".to_string(), "Artista".to_string())
        );
        assert_eq!(
            parse_title_artist("Título", "", "Álbum Artista"),
            ("Título".to_string(), "Álbum Artista".to_string())
        );
        assert_eq!(
            parse_title_artist(" - ", "", ""),
            ("-".to_string(), String::new())
        );
    }

    #[test]
    fn nombre_de_app_legible() {
        assert_eq!(
            friendly_app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Microsoft.ZuneMusic"
        );
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("chrome"), "chrome");
        assert_eq!(friendly_app_name(""), "");
    }

    #[test]
    fn mapea_estados_de_reproduccion() {
        assert_eq!(playback_status_from_raw(0), PlaybackStatus::Closed);
        assert_eq!(playback_status_from_raw(1), PlaybackStatus::Stopped);
        assert_eq!(playback_status_from_raw(2), PlaybackStatus::Changing);
        assert_eq!(playback_status_from_raw(3), PlaybackStatus::Stopped);
        assert_eq!(playback_status_from_raw(4), PlaybackStatus::Playing);
        assert_eq!(playback_status_from_raw(5), PlaybackStatus::Paused);
        assert_eq!(playback_status_from_raw(99), PlaybackStatus::Closed);
    }

    #[test]
    fn convierte_timeline_a_milisegundos() {
        // 180 s de duración, 30 s de posición (1 s = 10_000_000 ticks de 100 ns).
        assert_eq!(
            timeline_ms(0, 1_800_000_000, 300_000_000),
            (30_000, 180_000)
        );
        assert_eq!(ticks_to_ms(-5), 0);
        // Posición por encima de la duración se recorta.
        assert_eq!(timeline_ms(0, 10_000_000, 50_000_000), (1_000, 1_000));
        // Sin duración conocida no se recorta.
        assert_eq!(timeline_ms(0, 0, 50_000_000), (5_000, 0));
    }
}

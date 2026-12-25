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

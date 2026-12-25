use super::*;
use std::time::Instant;

#[test]
fn quita_la_extension_exe_sin_distinguir_mayusculas() {
    assert_eq!(strip_exe("chrome.exe"), "chrome");
    assert_eq!(strip_exe("Code.EXE"), "Code");
    assert_eq!(strip_exe("sin_extension"), "sin_extension");
    assert_eq!(strip_exe(".exe"), "");
}

#[test]
fn nombres_amigables_de_aumid() {
    assert_eq!(friendly_aumid("Spotify.exe"), "Spotify");
    assert_eq!(friendly_aumid("Spotify.EXE"), "Spotify");
    assert_eq!(friendly_aumid("Chrome"), "Chrome");
    assert_eq!(
        friendly_aumid("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
        "Microsoft.ZuneMusic"
    );
    assert_eq!(friendly_aumid("  "), "");
}

#[test]
fn fondo_filtra_primer_plano_y_duplicados() {
    let found = vec![
        "Spotify.exe".to_string(),
        "chrome".to_string(),
        "SPOTIFY".to_string(),
        "  ".to_string(),
        "Discord.exe".to_string(),
        "chrome.exe".to_string(),
    ];
    let background = merge_background(Some("Chrome"), found);
    assert_eq!(
        background,
        vec!["Spotify.exe".to_string(), "Discord.exe".to_string()]
    );
    // Sin primer plano no se excluye ninguna app válida.
    assert_eq!(
        merge_background(None, vec!["Spotify".to_string(), "spotify.exe".to_string()]),
        vec!["Spotify".to_string()]
    );
    assert!(merge_background(Some("spotify"), vec!["Spotify.exe".to_string()]).is_empty());
}

#[test]
fn el_sampler_real_no_falla() {
    let started = Instant::now();
    let sample = SystemSampler.sample();
    let elapsed = started.elapsed();
    // Solo comprueba que las llamadas Win32/WASAPI/GSMTC responden en esta máquina.
    assert!(sample.idle_secs < 60 * 60 * 24 * 365);
    assert!(
        elapsed.as_millis() < 500,
        "el muestreo real tardo demasiado: {elapsed:?}"
    );
    if let Some(app) = &sample.app {
        assert!(!app.is_empty());
        assert!(!app.to_lowercase().ends_with(".exe"));
        assert!(
            !sample
                .background
                .iter()
                .any(|bg| app_key(bg) == app_key(app)),
            "el fondo no debe repetir el primer plano"
        );
    }
    for name in &sample.background {
        assert!(!name.is_empty());
        assert!(!name.to_lowercase().ends_with(".exe"));
    }
    // Segunda llamada: COM ya está inicializado y el coste debe seguir siendo bajo.
    let again = Instant::now();
    let _ = SystemSampler.sample();
    assert!(again.elapsed().as_millis() < 500);
    let _ = foreground_app();
    let _ = user_idle_seconds();
    let _ = active_audio_apps();
}

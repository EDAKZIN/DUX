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
fn superficies_del_sistema_y_carpetas() {
    for name in [
        "LockApp.exe",
        "LogonUI",
        "SearchHost.exe",
        "SearchApp",
        "StartMenuExperienceHost.EXE",
        "ShellExperienceHost",
        "TextInputHost.exe",
        "ScreenClippingHost",
        r"C:\Windows\SystemApps\Microsoft.Windows.Search\SearchHost.exe",
    ] {
        assert!(
            is_system_surface(name),
            "{name} es una superficie del sistema"
        );
    }
    for name in [
        "chrome",
        "explorer.exe",
        "applicationframehost.exe",
        "CalculatorApp.exe",
        "SystemSettings.exe",
        "Photos.exe",
        "Lock",
        "",
    ] {
        assert!(!is_system_surface(name), "{name} no es una superficie");
    }
    assert!(is_folder_class("CabinetWClass"));
    assert!(is_folder_class("ExploreWClass"));
    assert!(is_folder_class("cabinetwclass"));
    for class in [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "ApplicationFrameWindow",
        "",
    ] {
        assert!(!is_folder_class(class), "{class} no es una carpeta");
    }
}

#[test]
fn marco_uwp_se_reconoce_por_el_ejecutable() {
    assert!(is_application_frame_host(
        r"C:\Windows\System32\ApplicationFrameHost.exe"
    ));
    assert!(is_application_frame_host("applicationframehost.EXE"));
    assert!(!is_application_frame_host(
        r"C:\Program Files\WindowsApps\CalculatorApp.exe"
    ));
    assert!(!is_application_frame_host(""));
}

#[test]
fn hijo_encontrado_por_clase_devuelve_su_proceso() {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_CHILD, WS_POPUP,
    };
    // Ventana sonda propia y sin mostrar: no molesta ni es una app del usuario.
    let Ok(parent) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("dux screentime probe"),
            WS_POPUP,
            0,
            0,
            40,
            40,
            None,
            None,
            None,
            None,
        )
    }) else {
        return;
    };
    unsafe {
        if let Ok(child) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("dux core probe"),
            WS_CHILD,
            0,
            0,
            20,
            20,
            Some(parent),
            None,
            None,
            None,
        ) {
            // El hijo se localiza por su clase y su proceso es el que lo creo.
            assert_eq!(
                child_window_pid(parent, w!("STATIC")),
                Some(std::process::id())
            );
            assert_eq!(child_window_pid(parent, w!("DuxNoExisteClase")), None);
            let _ = DestroyWindow(child);
        }
        let _ = DestroyWindow(parent);
    }
}

#[test]
fn pantalla_encendida_responde() {
    // Depende de lo que se este reproduciendo en el equipo; solo se comprueba que la
    // consulta no falla.
    let _ = display_required();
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
    if let Some((name, pid)) = foreground_app() {
        assert!(!name.is_empty());
        assert_ne!(pid, std::process::id(), "DUX no debe contarse a si misma");
        assert!(
            !is_system_surface(&name),
            "el primer plano no puede ser una superficie del sistema: {name}"
        );
    }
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
    let _ = display_required();
}

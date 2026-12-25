use super::*;

/// Cabecera PNG: firma de 8 bytes.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

fn init_com() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // WIC necesita COM en el hilo; si ya estaba inicializado el resultado se ignora.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

#[test]
fn icono_de_notepad_es_un_png_valido() {
    let path = Path::new(r"C:\Windows\System32\notepad.exe");
    if !path.exists() {
        return;
    }
    init_com();
    let bytes = file_icon_png(path, 32).expect("notepad.exe debe tener icono");
    assert!(
        bytes.starts_with(PNG_SIGNATURE),
        "debe empezar con la firma PNG"
    );
    assert!(bytes.len() > 32, "PNG con contenido");
}

#[test]
fn icono_del_propio_ejecutable_es_un_png_valido() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    init_com();
    let bytes = file_icon_png(&exe, 16).expect("el ejecutable de pruebas debe tener icono");
    assert!(bytes.starts_with(PNG_SIGNATURE));
}

#[test]
fn ruta_inexistente_usa_icono_generico() {
    init_com();
    // Sin archivo real se usa el icono genérico de la extensión .exe.
    let bytes = file_icon_png(Path::new(r"C:\no-existe\dux-inexistente.exe"), 32);
    assert!(bytes.is_some_and(|png| png.starts_with(PNG_SIGNATURE)));
}

#[test]
fn ruta_vacia_no_entra_en_panico() {
    let _ = file_icon_png(Path::new(""), 32);
    let _ = file_icon_png(Path::new(r"C:\no-existe\sin-extension"), 0);
}

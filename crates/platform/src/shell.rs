//! Apertura de archivos, carpetas y URLs con el shell de Windows.

use std::path::Path;

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Abre `target` (archivo, carpeta o URL) con la aplicación asociada del sistema.
pub fn open(target: &str) -> bool {
    let wide: Vec<u16> = wide(target);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

/// Abre una carpeta (o la carpeta que contiene la ruta) en el Explorador.
pub fn open_folder(path: &Path) -> bool {
    let folder = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    open(&folder.to_string_lossy())
}

/// Argumentos de `explorer.exe` para abrir la carpeta padre con la ruta seleccionada.
fn select_arguments(target: &str) -> String {
    format!("/select,\"{}\"", target.trim())
}

/// Carpeta padre utilizable de `path`; `None` si no tiene (raíz o nombre suelto).
fn parent_folder(path: &Path) -> Option<&Path> {
    let parent = path.parent()?;
    (!parent.as_os_str().is_empty()).then_some(parent)
}

/// Ejecuta `explorer.exe` con los argumentos dados sin bloquear.
fn run_explorer(arguments: &str) -> bool {
    let file = wide("explorer.exe");
    let arguments = wide(arguments);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR(arguments.as_ptr()),
            None,
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

/// Revela `target` en el Explorador: si es un archivo existente lo deja seleccionado
/// (`explorer.exe /select,"..."`), si es una carpeta la abre y si no existe abre su
/// carpeta padre cuando existe. Devuelve si se pudo lanzar.
pub fn reveal(target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() {
        return false;
    }
    let path = Path::new(target);
    if path.is_file() {
        return run_explorer(&select_arguments(target));
    }
    if path.is_dir() {
        return open(target);
    }
    match parent_folder(path) {
        Some(parent) if parent.is_dir() => open(&parent.to_string_lossy()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argumentos_de_explorer_seleccionan_la_ruta_entre_comillas() {
        assert_eq!(
            select_arguments(r"C:\Users\Ana\Mis documentos\informe final.pdf"),
            r#"/select,"C:\Users\Ana\Mis documentos\informe final.pdf""#
        );
        assert_eq!(
            select_arguments(r"\\servidor\recurso\carpeta\app.exe"),
            r#"/select,"\\servidor\recurso\carpeta\app.exe""#
        );
        assert_eq!(
            select_arguments("  C:\\Temp\\nota.txt  "),
            r#"/select,"C:\Temp\nota.txt""#
        );
    }

    #[test]
    fn carpeta_padre_ignora_raices_y_nombres_sueltos() {
        assert_eq!(
            parent_folder(Path::new(r"C:\Users\Ana\doc.txt")),
            Some(Path::new(r"C:\Users\Ana"))
        );
        assert_eq!(parent_folder(Path::new(r"C:\")), None);
        assert_eq!(parent_folder(Path::new("doc.txt")), None);
    }

    #[test]
    fn reveal_rechaza_rutas_vacias_o_sin_padre() {
        assert!(!reveal(""));
        assert!(!reveal("   "));
        assert!(!reveal(r"C:\ruta\dux\que\no\existe\archivo.txt"));
        assert!(!reveal("archivo_sin_carpeta_dux_inexistente.txt"));
    }
}

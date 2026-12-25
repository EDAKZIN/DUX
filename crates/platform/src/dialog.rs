//! Diálogos nativos de archivos y carpetas (`IFileOpenDialog` / `IFileSaveDialog`).
//!
//! Deben llamarse desde el hilo de UI (STA). Si el usuario cancela o el diálogo falla,
//! devuelven `None` o un vector vacío.

use core::ffi::c_void;
use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
    FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
    IFileOpenDialog, IFileSaveDialog, IShellItem, SIGDN_FILESYSPATH,
};
use windows::core::{IUnknown, PCWSTR};

/// Tipo de diálogo para `pick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Open,
    Folder,
    Save,
}

/// Convierte filtros `(nombre, extensiones)` en pares `(nombre, patrón)` para el diálogo.
///
/// Las extensiones se normalizan sin punto ni comodín (`"txt"`, `".TXT"` y `"*.txt"` dan
/// `"*.txt"`); los duplicados se descartan. Una lista de extensiones vacía (o `"*"`/`"*.*"`)
/// produce `"*.*"`.
pub fn filter_specs(filters: &[(&str, &[&str])]) -> Vec<(String, String)> {
    filters
        .iter()
        .map(|(name, extensions)| {
            let mut patterns: Vec<String> = Vec::new();
            for raw in *extensions {
                let ext = raw
                    .trim()
                    .trim_start_matches(['*', '.'])
                    .trim()
                    .to_ascii_lowercase();
                let pattern = if ext.is_empty() {
                    if raw.trim().is_empty() {
                        continue;
                    }
                    "*.*".to_string()
                } else {
                    format!("*.{ext}")
                };
                if !patterns.contains(&pattern) {
                    patterns.push(pattern);
                }
            }
            if patterns.is_empty() {
                patterns.push("*.*".to_string());
            }
            (name.to_string(), patterns.join(";"))
        })
        .collect()
}

/// Abre el diálogo de un solo archivo.
pub fn open_file(owner: Option<HWND>, title: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance::<Option<&IUnknown>, IFileOpenDialog>(
            &FileOpenDialog,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        configure(
            &dialog,
            title,
            filters,
            FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST,
            None,
        );
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        item_path(&item)
    }
}

/// Abre el diálogo de varios archivos; devuelve vacío si se cancela.
pub fn open_files(owner: Option<HWND>, title: &str, filters: &[(&str, &[&str])]) -> Vec<PathBuf> {
    unsafe {
        let Ok(dialog) = CoCreateInstance::<Option<&IUnknown>, IFileOpenDialog>(
            &FileOpenDialog,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return Vec::new();
        };
        configure(
            &dialog,
            title,
            filters,
            FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT,
            None,
        );
        if dialog.Show(owner).is_err() {
            return Vec::new();
        }
        let Ok(items) = dialog.GetResults() else {
            return Vec::new();
        };
        let count = items.GetCount().unwrap_or(0);
        let mut out = Vec::with_capacity(count as usize);
        for index in 0..count {
            if let Ok(item) = items.GetItemAt(index)
                && let Some(path) = item_path(&item)
            {
                out.push(path);
            }
        }
        out
    }
}

/// Abre el diálogo de guardar archivo, con nombre inicial opcional.
pub fn save_file(
    owner: Option<HWND>,
    title: &str,
    filters: &[(&str, &[&str])],
    default_name: Option<&str>,
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance::<Option<&IUnknown>, IFileSaveDialog>(
            &FileSaveDialog,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        configure(
            &dialog,
            title,
            filters,
            FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST,
            default_name,
        );
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        item_path(&item)
    }
}

/// Abre el diálogo de elegir una carpeta.
pub fn pick_folder(owner: Option<HWND>, title: &str) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance::<Option<&IUnknown>, IFileOpenDialog>(
            &FileOpenDialog,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        configure(
            &dialog,
            title,
            &[],
            FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS | FOS_PATHMUSTEXIST,
            None,
        );
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        item_path(&item)
    }
}

/// Atajo según `FileKind` para abrir, elegir carpeta (sin filtros) o guardar.
pub fn pick(
    kind: FileKind,
    owner: Option<HWND>,
    title: &str,
    filters: &[(&str, &[&str])],
) -> Option<PathBuf> {
    match kind {
        FileKind::Open => open_file(owner, title, filters),
        FileKind::Folder => pick_folder(owner, title),
        FileKind::Save => save_file(owner, title, filters, None),
    }
}

/// Aplica título, filtros, opciones y nombre inicial; los fallos menores no abortan el diálogo.
unsafe fn configure(
    dialog: &IFileDialog,
    title: &str,
    filters: &[(&str, &[&str])],
    extra_options: windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS,
    default_name: Option<&str>,
) {
    unsafe {
        if let Ok(options) = dialog.GetOptions() {
            let _ = dialog.SetOptions(options | extra_options);
        }
        let _ = apply_filters(dialog, filters);
        if !title.is_empty() {
            let wide = wide_null(title);
            let _ = dialog.SetTitle(PCWSTR(wide.as_ptr()));
        }
        if let Some(name) = default_name.filter(|name| !name.is_empty()) {
            let wide = wide_null(name);
            let _ = dialog.SetFileName(PCWSTR(wide.as_ptr()));
        }
    }
}

/// Registra los filtros en el diálogo. Los anchos viven hasta terminar la llamada.
unsafe fn apply_filters(
    dialog: &IFileDialog,
    filters: &[(&str, &[&str])],
) -> windows::core::Result<()> {
    let specs = filter_specs(filters);
    if specs.is_empty() {
        return Ok(());
    }
    let wide: Vec<(Vec<u16>, Vec<u16>)> = specs
        .iter()
        .map(|(name, pattern)| (wide_null(name), wide_null(pattern)))
        .collect();
    let refs: Vec<COMDLG_FILTERSPEC> = wide
        .iter()
        .map(|(name, pattern)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        })
        .collect();
    unsafe { dialog.SetFileTypes(&refs) }
}

/// Ruta del sistema de archivos de un `IShellItem`, liberando la cadena COM.
unsafe fn item_path(item: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const c_void));
        path
    }
}

/// Cadena UTF-16 terminada en cero.
fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(core::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtros_normalizan_extensiones() {
        let specs = filter_specs(&[
            ("Texto", &["txt", ".MD", "*.log", "TXT", ""] as &[&str]),
            ("Todos", &[] as &[&str]),
            ("Comodín", &["*.*", "*"] as &[&str]),
        ]);
        assert_eq!(
            specs,
            vec![
                ("Texto".to_string(), "*.txt;*.md;*.log".to_string()),
                ("Todos".to_string(), "*.*".to_string()),
                ("Comodín".to_string(), "*.*".to_string()),
            ]
        );
    }

    #[test]
    fn filtros_vacios_o_sin_lista() {
        assert!(filter_specs(&[]).is_empty());
        let specs = filter_specs(&[("Solo nombre", &[""] as &[&str])]);
        assert_eq!(specs, vec![("Solo nombre".to_string(), "*.*".to_string())]);
    }

    #[test]
    fn wide_null_termina_en_cero() {
        let wide = wide_null("añ");
        assert_eq!(wide, vec![0x61, 0xF1, 0]);
    }
}

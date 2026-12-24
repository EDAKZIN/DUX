//! Icono en la bandeja del sistema y su menú contextual.

use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, RegisterWindowMessageW, SetForegroundWindow,
    TPM_BOTTOMALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
    WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_RBUTTONUP,
};
use windows::core::{HSTRING, w};

/// Mensaje que recibe la ventana dueña por eventos del icono (lparam = evento del ratón).
pub const WM_APP_TRAY: u32 = WM_APP + 2;

/// Entrada del menú contextual. `command == 0` se dibuja como separador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub command: u32,
    pub label: String,
    pub checked: bool,
}

impl MenuEntry {
    pub fn item(command: u32, label: impl Into<String>, checked: bool) -> Self {
        Self {
            command,
            label: label.into(),
            checked,
        }
    }

    pub fn separator() -> Self {
        Self {
            command: 0,
            label: String::new(),
            checked: false,
        }
    }
}

/// Icono de la bandeja del sistema. Quita el icono al destruirse.
pub struct Tray {
    hwnd: HWND,
    shown: bool,
}

impl Tray {
    /// Añade el icono a la bandeja. Debe llamarse en el hilo de UI.
    pub fn add(hwnd: HWND) -> Self {
        let mut tray = Self { hwnd, shown: false };
        tray.set_visible(true);
        tray
    }

    /// Muestra u oculta el icono (`general.show_tray_icon`).
    pub fn set_visible(&mut self, show: bool) {
        if show == self.shown {
            return;
        }
        self.shown = show;
        if show {
            self.add_icon();
        } else {
            self.remove_icon();
        }
    }

    /// Reañade el icono tras reiniciarse Explorer.
    pub fn readd(&self) {
        if self.shown {
            self.add_icon();
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }

    fn add_icon(&self) {
        unsafe {
            let mut data = self.data();
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = WM_APP_TRAY;
            data.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
            let tooltip: Vec<u16> = "DUX".encode_utf16().collect();
            data.szTip[..tooltip.len()].copy_from_slice(&tooltip);
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    fn remove_icon(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
        }
    }

    /// Muestra el menú en el cursor y devuelve el comando elegido.
    pub fn show_menu(&self, entries: &[MenuEntry]) -> Option<u32> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            for entry in entries {
                if entry.command == 0 {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                } else {
                    let flags = if entry.checked {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let _ = AppendMenuW(
                        menu,
                        flags,
                        entry.command as usize,
                        &HSTRING::from(entry.label.as_str()),
                    );
                }
            }
            let mut point = POINT::default();
            let _ = GetCursorPos(&mut point);
            // Sin esto el menú no se cierra al hacer clic fuera (comportamiento documentado).
            let _ = SetForegroundWindow(self.hwnd);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                point.x,
                point.y,
                None,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            let command = chosen.0 as u32;
            (command != 0 && entries.iter().any(|entry| entry.command == command))
                .then_some(command)
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if self.shown {
            self.remove_icon();
        }
    }
}

/// Mensaje que Windows envía al reiniciar Explorer; hay que reañadir el icono.
pub fn taskbar_created_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// `true` si el evento del icono debe abrir el menú contextual.
pub fn opens_menu(event: u32) -> bool {
    matches!(event, WM_RBUTTONUP | WM_CONTEXTMENU | WM_LBUTTONDBLCLK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_el_clic_derecho_o_doble_abre_el_menu() {
        assert!(opens_menu(WM_RBUTTONUP));
        assert!(opens_menu(WM_CONTEXTMENU));
        assert!(opens_menu(WM_LBUTTONDBLCLK));
        assert!(!opens_menu(WM_APP));
    }

    #[test]
    fn las_entradas_distinguen_item_y_separador() {
        let item = MenuEntry::item(4, "Salir", false);
        assert_eq!(item.command, 4);
        assert_eq!(item.label, "Salir");
        assert!(!item.checked);
        let separator = MenuEntry::separator();
        assert_eq!(separator.command, 0);
        assert!(!separator.checked);
    }
}

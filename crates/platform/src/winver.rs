//! Versión de Windows consultada en un único lugar.

use std::sync::OnceLock;

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

/// Primer build de Windows 11.
pub const WINDOWS_11: u32 = 22000;

/// Build real del sistema; `GetVersionEx` miente fuera de manifiesto y `RtlGetVersion` no.
pub fn build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| unsafe {
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        let _ = RtlGetVersion(&mut info);
        info.dwBuildNumber
    })
}

/// `true` en Windows 11 (build 22000 o superior).
pub fn is_win11() -> bool {
    build() >= WINDOWS_11
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_build_es_razonable() {
        assert!(build() >= 10000);
    }
}

//! Iconos de Windows: icono de la aplicación incrustado como recurso Win32 con ID 1
//! (`resources/dux.rc`) e icono de archivo convertido a PNG en memoria.

use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;

use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapEncoder, IWICBitmapFrameEncode, IWICBitmapScaler, IWICBitmapSource,
    IWICImagingFactory, IWICStream, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    SHCreateMemStream, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
    SHGetFileInfoW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadIconW,
    LoadImageW,
};
use windows::core::{Interface, PCWSTR};

/// ID del icono dentro del ejecutable (`1 ICON "dux.ico"`).
const APP_ICON_ID: usize = 1;
/// Serializa las consultas a Shell/WIC: `SHGetFileInfoW` puede fallar si varias hebras
/// lo llaman a la vez mientras se inicializa la caché de iconos del sistema.
static ICON_LOCK: Mutex<()> = Mutex::new(());

/// Icono de DUX del módulo actual; si el recurso no está, el icono genérico de Windows.
/// El HICON es compartido: no debe destruirse con `DestroyIcon`.
pub fn app_icon() -> Option<HICON> {
    unsafe {
        if let Ok(module) = GetModuleHandleW(None) {
            let icon = LoadImageW(
                Some(module.into()),
                PCWSTR(APP_ICON_ID as *const u16),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            );
            if let Ok(handle) = icon {
                return Some(HICON(handle.0));
            }
        }
        LoadIconW(None, IDI_APPLICATION).ok()
    }
}

/// Icono de archivo como PNG RGBA en memoria de `size` × `size` píxeles. Si el archivo no
/// se puede consultar, se pide por extensión (icono genérico). Requiere COM inicializado
/// en el hilo; devuelve `None` sin entrar en pánico si algo falla.
pub fn file_icon_png(path: &Path, size: u32) -> Option<Vec<u8>> {
    let _guard = ICON_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let icon = shell_icon(path)?;
    // SAFETY: `icon` es un HICON válido; se destruye justo después de convertirlo.
    let png = unsafe { icon_to_png(icon, size) };
    // SAFETY: el HICON se obtuvo con SHGetFileInfoW y ya no se usa.
    let _ = unsafe { DestroyIcon(icon) };
    png
}

/// Pide a Shell el HICON grande del archivo; si falla, usa la extensión con
/// `SHGFI_USEFILEATTRIBUTES` para obtener el icono genérico sin tocar el archivo.
fn shell_icon(path: &Path) -> Option<HICON> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let flags = SHGFI_ICON | SHGFI_LARGEICON;
    let mut info = SHFILEINFOW::default();
    // SAFETY: la ruta está terminada en cero y `info` es una estructura local válida.
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if ok != 0 && !info.hIcon.0.is_null() {
        return Some(info.hIcon);
    }

    // Respaldo por extensión: no abre el archivo y sirve aunque el acceso esté denegado.
    let name = match (
        path.file_name().and_then(|value| value.to_str()),
        path.extension().and_then(|value| value.to_str()),
    ) {
        (Some(name), Some(_)) => name.to_string(),
        (Some(name), None) => format!("{name}.exe"),
        (None, _) => "archivo.exe".to_string(),
    };
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut info = SHFILEINFOW::default();
    // SAFETY: el nombre está terminado en cero y `info` es una estructura local válida.
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            flags | SHGFI_USEFILEATTRIBUTES,
        )
    };
    (ok != 0 && !info.hIcon.0.is_null()).then_some(info.hIcon)
}

/// Convierte un HICON en PNG RGBA con WIC (el HICON no se destruye aquí).
unsafe fn icon_to_png(icon: HICON, size: u32) -> Option<Vec<u8>> {
    // SAFETY: COM debe estar inicializado en el hilo; los objetos WIC son locales.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = factory.CreateBitmapFromHICON(icon).ok()?;
        let source = scale_bitmap(&factory, &bitmap, size)?;
        let png = encode_png(&factory, &source)?;
        (!png.is_empty()).then_some(png)
    }
}

/// Fuente del icono al tamaño pedido; si el tamaño pedido es 0 o ya coincide, usa el bitmap.
unsafe fn scale_bitmap(
    factory: &IWICImagingFactory,
    bitmap: &windows::Win32::Graphics::Imaging::IWICBitmap,
    size: u32,
) -> Option<IWICBitmapSource> {
    // SAFETY: los objetos WIC son locales y válidos mientras viven las fuentes.
    unsafe {
        let (mut width, mut height) = (0u32, 0u32);
        bitmap.GetSize(&mut width, &mut height).ok()?;
        if size == 0 || (width, height) == (size, size) {
            return bitmap.cast().ok();
        }
        let scaler: IWICBitmapScaler = factory.CreateBitmapScaler().ok()?;
        if scaler
            .Initialize(bitmap, size, size, WICBitmapInterpolationModeFant)
            .is_err()
        {
            return bitmap.cast().ok();
        }
        scaler.cast().ok()
    }
}

/// Codifica una fuente WIC como PNG en un flujo de memoria (`SHCreateMemStream`).
unsafe fn encode_png(factory: &IWICImagingFactory, source: &IWICBitmapSource) -> Option<Vec<u8>> {
    // SAFETY: el flujo de memoria y el codificador son locales; los tamaños se validan.
    unsafe {
        let stream = SHCreateMemStream(None)?;
        let wic_stream: IWICStream = factory.CreateStream().ok()?;
        wic_stream.InitializeFromIStream(&stream).ok()?;
        let encoder: IWICBitmapEncoder = factory
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .ok()?;
        encoder
            .Initialize(&wic_stream, WICBitmapEncoderNoCache)
            .ok()?;

        let mut frame: Option<IWICBitmapFrameEncode> = None;
        encoder
            .CreateNewFrame(&mut frame, std::ptr::null_mut())
            .ok()?;
        let frame = frame?;
        frame.Initialize(None::<&IPropertyBag2>).ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        source.GetSize(&mut width, &mut height).ok()?;
        frame.SetSize(width, height).ok()?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format).ok()?;
        frame.WriteSource(source, std::ptr::null()).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()?;

        // El PNG ya está en el flujo: se rebobina y se copia a un Vec.
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        let length = usize::try_from(stat.cbSize).ok()?;
        if length == 0 {
            return None;
        }
        let mut bytes = vec![0u8; length];
        let mut read = 0u32;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                u32::try_from(length).ok()?,
                Some(&mut read),
            )
            .ok()
            .ok()?;
        bytes.truncate(read as usize);
        (!bytes.is_empty()).then_some(bytes)
    }
}

#[cfg(test)]
mod tests {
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
}

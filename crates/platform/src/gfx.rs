//! Dispositivo gráfico: D3D11 -> D2D1 -> DirectWrite -> Compositor de Windows.
//!
//! El dibujo va sobre una `CompositionDrawingSurface` en BGRA premultiplicado,
//! que el compositor presenta en la ventana sin parpadeo y con transparencia real.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::UI::Composition::{CompositionDrawingSurface, CompositionGraphicsDevice, Compositor};
use windows::Win32::Foundation::{E_FAIL, GENERIC_WRITE, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1CreateFactory, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
    IDXGIAdapter1, IDXGIDevice, IDXGIFactory6,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICBitmapEncoder, IWICBitmapFrameEncode,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache, WICBitmapLockRead,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorInterop,
};
use windows::core::{Error, Interface, PCWSTR, Result};

/// Dispositivo compartido por todas las superficies de la app.
pub struct Device {
    // Mantiene vivo el dispositivo D3D del que depende todo lo demás.
    _d3d: ID3D11Device,
    _d2d: ID2D1Device,
    dwrite: IDWriteFactory,
    compositor: Compositor,
    graphics: CompositionGraphicsDevice,
}

fn create_d3d() -> Result<ID3D11Device> {
    unsafe {
        let levels = [
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_0,
        ];

        // Preferir la GPU integrada para no despertar la dedicada en reposo.
        let integrated = || -> Result<ID3D11Device> {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let adapter: IDXGIAdapter1 =
                factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)?;
            let mut d3d = None;
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            d3d.ok_or_else(|| Error::from_hresult(E_FAIL))
        };
        if let Ok(d3d) = integrated() {
            return Ok(d3d);
        }

        // Sin DXGI 1.6 o sin adaptador preferente, la GPU por defecto.
        let mut d3d = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut d3d),
            None,
            None,
        )?;
        d3d.ok_or_else(|| Error::from_hresult(E_FAIL))
    }
}

impl Device {
    /// Requiere un DispatcherQueue en el hilo actual (ver `startup::ui_thread`).
    pub fn new() -> Result<Self> {
        let d3d = create_d3d()?;
        unsafe {
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let d2d: ID2D1Device = d2d_factory.CreateDevice(&dxgi)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let compositor = Compositor::new()?;
            let interop: ICompositorInterop = compositor.cast()?;
            let graphics = interop.CreateGraphicsDevice(&d2d)?;
            Ok(Self {
                _d3d: d3d,
                _d2d: d2d,
                dwrite,
                compositor,
                graphics,
            })
        }
    }

    pub fn dwrite(&self) -> &IDWriteFactory {
        &self.dwrite
    }

    pub fn compositor(&self) -> &Compositor {
        &self.compositor
    }

    /// Crea una superficie de composición del tamaño en píxeles indicado.
    pub fn create_surface(&self, width_px: u32, height_px: u32) -> Result<Surface> {
        let width_px = width_px.max(1);
        let height_px = height_px.max(1);
        let raw = self.graphics.CreateDrawingSurface(
            Size {
                Width: width_px as f32,
                Height: height_px as f32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        Ok(Surface { raw })
    }
}

/// Superficie de dibujo asociada a una ventana del compositor.
/// Para cambiar de tamaño se crea una nueva con `Device::create_surface`.
pub struct Surface {
    raw: CompositionDrawingSurface,
}

impl Surface {
    /// Superficie subyacente, para enlazarla a un `SpriteVisual`.
    pub fn raw(&self) -> &CompositionDrawingSurface {
        &self.raw
    }

    /// Abre el dibujo sobre la superficie, ejecuta `draw` y lo cierra.
    /// `draw` recibe un destino Direct2D y el desplazamiento (en píxeles) de la superficie
    /// dentro del atlas del compositor; el dibujo debe empezar en ese punto.
    pub fn draw<T, F>(&self, draw: F) -> Result<T>
    where
        F: FnOnce(&ID2D1RenderTarget, (f32, f32)) -> Result<T>,
    {
        unsafe {
            let interop: ICompositionDrawingSurfaceInterop = self.raw.cast()?;
            let mut offset = POINT::default();
            let context: ID2D1DeviceContext = interop.BeginDraw(None, &mut offset)?;
            let target: ID2D1RenderTarget = context.cast()?;
            let origin = (offset.x as f32, offset.y as f32);
            let result = draw(&target, origin);
            // EndDraw siempre, aunque el dibujo haya fallado, para no dejar la superficie a medias.
            let end = interop.EndDraw();
            match result {
                Ok(value) => end.map(|()| value),
                Err(err) => {
                    let _ = end;
                    Err(err)
                }
            }
        }
    }
}

/// Fábrica de DirectWrite independiente del dispositivo, para dibujar fuera de una ventana.
pub fn dwrite_factory() -> Result<IDWriteFactory> {
    unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
}

/// Destino Direct2D en memoria (bitmap WIC) para generar capturas PNG sin abrir ventana.
pub struct BitmapTarget {
    factory: IWICImagingFactory,
    bitmap: IWICBitmap,
    target: ID2D1RenderTarget,
    size_px: (u32, u32),
}

impl BitmapTarget {
    /// Crea un bitmap premultiplicado en BGRA del tamaño en píxeles indicado.
    pub fn new(width_px: u32, height_px: u32) -> Result<Self> {
        let width_px = width_px.max(1);
        let height_px = height_px.max(1);
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = factory.CreateBitmap(
                width_px,
                height_px,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = d2d_factory.CreateWicBitmapRenderTarget(&bitmap, &properties)?;
            Ok(Self {
                factory,
                bitmap,
                target,
                size_px: (width_px, height_px),
            })
        }
    }

    /// Abre el dibujo sobre el bitmap, ejecuta `draw` y lo cierra.
    /// A diferencia de la superficie de composición, este destino exige BeginDraw/EndDraw propios.
    pub fn draw<T, F>(&self, draw: F) -> Result<T>
    where
        F: FnOnce(&ID2D1RenderTarget) -> Result<T>,
    {
        let result = {
            unsafe { self.target.BeginDraw() };
            draw(&self.target)
        };
        let end = unsafe { self.target.EndDraw(None, None) };
        match result {
            Ok(value) => end.map(|()| value),
            Err(err) => {
                let _ = end;
                Err(err)
            }
        }
    }

    /// Copia los píxeles del bitmap como filas BGRA premultiplicado sin relleno,
    /// para comprobaciones de pintado en tests.
    pub fn pixels_bgra(&self) -> Result<(u32, u32, Vec<u8>)> {
        unsafe {
            let lock = self
                .bitmap
                .Lock(std::ptr::null(), WICBitmapLockRead.0 as u32)?;
            let (mut width, mut height) = (0u32, 0u32);
            lock.GetSize(&mut width, &mut height)?;
            let stride = lock.GetStride()? as usize;
            let mut size = 0u32;
            let mut data: *mut u8 = std::ptr::null_mut();
            lock.GetDataPointer(&mut size, &mut data)?;
            let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
            for row in 0..height as usize {
                let start = data.add(row * stride);
                pixels.extend_from_slice(std::slice::from_raw_parts(start, width as usize * 4));
            }
            Ok((width, height, pixels))
        }
    }

    /// Codifica el bitmap como PNG en `path`.
    pub fn save_png(&self, path: &Path) -> Result<()> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut format = GUID_WICPixelFormat32bppBGRA;
        unsafe {
            let stream = self.factory.CreateStream()?;
            stream.InitializeFromFilename(PCWSTR(wide.as_ptr()), GENERIC_WRITE.0)?;
            let encoder: IWICBitmapEncoder = self
                .factory
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;

            let mut frame: Option<IWICBitmapFrameEncode> = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(|| Error::from_hresult(E_FAIL))?;
            frame.Initialize(None::<&IPropertyBag2>)?;
            frame.SetSize(self.size_px.0, self.size_px.1)?;
            frame.SetPixelFormat(&mut format)?;
            frame.WriteSource(&self.bitmap, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
        }
        Ok(())
    }
}

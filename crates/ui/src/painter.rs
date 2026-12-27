//! `Painter`: dibujo mínimo sobre Direct2D + DirectWrite en DIPs.
//!
//! Todas las coordenadas son DIPs desde la esquina superior izquierda del destino;
//! la escala del monitor va en la transformación para que el texto no varíe entre fotogramas.

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_FLAT,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE,
    D2D1_LAYER_PARAMETERS, D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, ID2D1Bitmap, ID2D1Geometry, ID2D1PathGeometry,
    ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapScaler, IWICBitmapSource,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Error, Interface, PCWSTR, Result, w};

use crate::theme::Rgba;

/// Rectángulo en DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

/// Alineación horizontal del texto dentro de su rectángulo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Familia monoespaciada para código, tablas y valores numéricos.
/// Consolas existe en todas las ediciones de Windows 10/11, así que el avance es estable.
pub const MONO_FONT: &str = "Consolas";

/// Estilo de una línea de texto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Tamaño en DIPs.
    pub size: f32,
    /// Grosor DirectWrite (400 normal, 600 seminegrita, 700 negrita).
    pub weight: u16,
    pub color: Rgba,
    pub align: Align,
    /// Usa la fuente monoespaciada (`MONO_FONT`) en lugar de Segoe UI.
    pub mono: bool,
}

impl TextStyle {
    pub const fn new(size: f32, weight: u16, color: Rgba, align: Align) -> Self {
        Self {
            size,
            weight,
            color,
            align,
            mono: false,
        }
    }

    /// Igual que [`TextStyle::new`], pero con la fuente monoespaciada.
    pub const fn mono(size: f32, weight: u16, color: Rgba, align: Align) -> Self {
        Self {
            size,
            weight,
            color,
            align,
            mono: true,
        }
    }

    /// Devuelve el estilo con la fuente monoespaciada activada.
    pub const fn with_mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

/// Región clickeable registrada durante el dibujo, en DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub id: &'static str,
    pub rect: Rect,
    /// Dato asociado a la región (por ejemplo el id de una tarea).
    pub extra: u64,
}

/// Regiones de la última escena dibujada; la última registrada tiene prioridad.
#[derive(Clone, Debug, Default)]
pub struct HitMap {
    regions: Vec<Region>,
}

impl HitMap {
    pub(crate) fn new(regions: Vec<Region>) -> Self {
        Self { regions }
    }

    /// Id de la región que contiene el punto, si la hay.
    pub fn hit(&self, x: f32, y: f32) -> Option<&'static str> {
        self.hit_region(x, y).map(|region| region.id)
    }

    /// Región que contiene el punto, con su dato asociado.
    pub fn hit_region(&self, x: f32, y: f32) -> Option<Region> {
        self.regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied()
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }
}

/// Dibuja sobre un destino Direct2D y registra regiones de hit-test.
pub struct Painter<'a> {
    target: ID2D1RenderTarget,
    dwrite: &'a IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    regions: Vec<Region>,
    /// Escala base del destino (px por DIP) para limitar el tamaño de las texturas.
    scale: f32,
    /// Desplazamiento acumulado de `with_translate`, aplicado al registrar regiones.
    region_offset: (f32, f32),
}

/// Imagen ya decodificada a BGRA premultiplicado, lista para [`Painter::pixels`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePixels {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl ImagePixels {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

/// Decodifica `bytes` (PNG/JPEG/BMP/GIF) y la reduce, si hace falta, para que su lado
/// mayor no supere `max_side` píxeles. Devuelve `None` si los bytes no son una imagen.
pub fn decode_image_scaled(bytes: &[u8], max_side: u32) -> Option<ImagePixels> {
    if bytes.is_empty() || max_side == 0 {
        return None;
    }
    unsafe {
        let stream = SHCreateMemStream(Some(bytes))?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, core::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut ow, mut oh) = (0u32, 0u32);
        frame.GetSize(&mut ow, &mut oh).ok()?;
        if ow == 0 || oh == 0 {
            return None;
        }
        let frame_source: IWICBitmapSource = frame.cast().ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame_source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let converted: IWICBitmapSource = converter.cast().ok()?;
        let k = (max_side as f32 / ow.max(oh) as f32).min(1.0);
        let tw = ((ow as f32 * k).round() as u32).max(1);
        let th = ((oh as f32 * k).round() as u32).max(1);
        let source: IWICBitmapSource = if tw < ow || th < oh {
            let scaler: IWICBitmapScaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&converted, tw, th, WICBitmapInterpolationModeFant)
                .ok()?;
            scaler.cast().ok()?
        } else {
            converted
        };
        let stride = tw.checked_mul(4)?;
        let len = (stride as usize).checked_mul(th as usize)?;
        let mut pixels = vec![0u8; len];
        source
            .CopyPixels(core::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some(ImagePixels {
            width: tw,
            height: th,
            pixels,
        })
    }
}

fn d2d_color(color: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: color.0 as f32 / 255.0,
        g: color.1 as f32 / 255.0,
        b: color.2 as f32 / 255.0,
        a: color.3 as f32 / 255.0,
    }
}

/// Punto de la circunferencia a `angle_degrees` (0° = derecha, positivo horario).
pub fn arc_point(center: (f32, f32), radius: f32, angle_degrees: f32) -> (f32, f32) {
    let angle = angle_degrees.to_radians();
    (
        center.0 + radius * angle.cos(),
        center.1 + radius * angle.sin(),
    )
}

/// Cadena UTF-16 terminada en cero para nombres de fuente.
fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(core::iter::once(0)).collect()
}

impl<'a> Painter<'a> {
    /// Prepara el destino en DIPs a `scale`, con origen en `origin` (píxeles del atlas), y lo limpia.
    pub(crate) fn new(
        target: &ID2D1RenderTarget,
        dwrite: &'a IDWriteFactory,
        scale: f32,
        origin: (f32, f32),
    ) -> Result<Self> {
        unsafe {
            // La escala va en la transformación, no en el DPI, para que el texto no baile entre fotogramas.
            target.SetDpi(96.0, 96.0);
            target.SetTransform(&Matrix3x2 {
                m11: scale,
                m12: 0.0,
                m21: 0.0,
                m22: scale,
                m31: origin.0,
                m32: origin.1,
            });
            target.Clear(Some(&D2D1_COLOR_F::default()));
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Self {
                target: target.clone(),
                dwrite,
                brush,
                regions: Vec::new(),
                scale: if scale.is_finite() && scale > 0.0 {
                    scale
                } else {
                    1.0
                },
                region_offset: (0.0, 0.0),
            })
        }
    }

    /// Limpia todo el destino con un color.
    pub fn clear(&mut self, color: Rgba) {
        unsafe { self.target.Clear(Some(&d2d_color(color))) };
    }

    /// Rectángulo relleno con esquinas redondeadas.
    pub fn rounded_rect(&mut self, rect: Rect, radius: f32, color: Rgba) -> Result<()> {
        let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
        let rounded = D2D1_ROUNDED_RECT {
            rect: rect.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.brush.SetColor(&d2d_color(color));
            self.target.FillRoundedRectangle(&rounded, &self.brush);
        }
        Ok(())
    }

    /// Borde real de `width` DIP justo dentro de `rect` con esquinas redondeadas.
    pub fn round_rect_stroke(
        &mut self,
        rect: Rect,
        radius: f32,
        width: f32,
        color: Rgba,
    ) -> Result<()> {
        let width = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        if width <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return Ok(());
        }
        let half = width / 2.0;
        let inner = Rect::new(
            rect.x + half,
            rect.y + half,
            (rect.w - width).max(0.0),
            (rect.h - width).max(0.0),
        );
        if inner.w <= 0.0 || inner.h <= 0.0 {
            return Ok(());
        }
        let radius = (radius - half)
            .max(0.0)
            .min(inner.w / 2.0)
            .min(inner.h / 2.0);
        let rounded = D2D1_ROUNDED_RECT {
            rect: inner.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.brush.SetColor(&d2d_color(color));
            self.target
                .DrawRoundedRectangle(&rounded, &self.brush, width, None);
        }
        Ok(())
    }

    /// Empuja un recorte rectangular en DIPs; debe compensarse con `pop_clip`.
    pub fn push_clip(&mut self, rect: Rect) {
        let area = rect.to_d2d();
        unsafe {
            self.target
                .PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    /// Quita el último recorte empujado con `push_clip`.
    pub fn pop_clip(&mut self) {
        unsafe {
            self.target.PopAxisAlignedClip();
        }
    }

    /// Ejecuta `draw` con el sistema de coordenadas escalado por `scale` y trasladado
    /// `(dx, dy)` DIPs (`punto' = punto * scale + (dx, dy)`) y lo restaura al terminar.
    /// Pensado para vistas previas reducidas; las regiones registradas dentro no están
    /// escaladas y no deben usarse para clics.
    pub fn with_transform<T>(
        &mut self,
        scale: f32,
        dx: f32,
        dy: f32,
        draw: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let (dx, dy) = (
            if dx.is_finite() { dx } else { 0.0 },
            if dy.is_finite() { dy } else { 0.0 },
        );
        let mut previous = Matrix3x2::default();
        unsafe {
            self.target.GetTransform(&mut previous);
            let next = Matrix3x2 {
                m11: previous.m11 * scale,
                m12: previous.m12 * scale,
                m21: previous.m21 * scale,
                m22: previous.m22 * scale,
                m31: previous.m31 + dx * previous.m11,
                m32: previous.m32 + dy * previous.m22,
            };
            self.target.SetTransform(&next);
        }
        let saved = self.region_offset;
        self.region_offset = (saved.0 + dx, saved.1 + dy);
        let result = draw(self);
        self.region_offset = saved;
        unsafe {
            self.target.SetTransform(&previous);
        }
        result
    }

    /// Ejecuta `draw` con el sistema de coordenadas trasladado `(dx, dy)` DIPs y lo
    /// restaura al terminar, también si `draw` devuelve error. Las regiones registradas
    /// dentro se acumulan en coordenadas del destino raíz.
    pub fn with_translate<T>(
        &mut self,
        dx: f32,
        dy: f32,
        draw: impl FnOnce(&mut Painter<'_>) -> Result<T>,
    ) -> Result<T> {
        let (dx, dy) = (
            if dx.is_finite() { dx } else { 0.0 },
            if dy.is_finite() { dy } else { 0.0 },
        );
        let mut previous = Matrix3x2::default();
        unsafe {
            self.target.GetTransform(&mut previous);
            let mut shifted = previous;
            shifted.m31 += dx * previous.m11;
            shifted.m32 += dy * previous.m22;
            self.target.SetTransform(&shifted);
        }
        let saved = self.region_offset;
        self.region_offset = (saved.0 + dx, saved.1 + dy);
        let result = draw(self);
        self.region_offset = saved;
        unsafe {
            self.target.SetTransform(&previous);
        }
        result
    }

    /// Barras verticales redondeadas de 3 DIP (separación 2) normalizadas desde 0 o el
    /// mínimo hasta el máximo; las muestras más recientes van a la derecha.
    pub fn sparkline(&mut self, rect: Rect, values: &[f32], color: Rgba) -> Result<()> {
        if rect.w <= 0.0
            || rect.h <= 0.0
            || !rect.w.is_finite()
            || !rect.h.is_finite()
            || values.is_empty()
        {
            return Ok(());
        }
        let bar_w = 3.0_f32.min(rect.w);
        let gap = 2.0_f32.min((rect.w - bar_w).max(0.0));
        let stride = bar_w + gap;
        let max_bars = (((rect.w + gap) / stride).floor() as usize).max(1);
        let heights = sparkline_heights(values, max_bars, rect.h);
        if heights.is_empty() {
            return Ok(());
        }
        let total_w = heights.len() as f32 * stride - gap;
        let mut x = rect.x + (rect.w - total_w).max(0.0);
        let base = rect.y + rect.h;
        for height in heights {
            let h = height.clamp(0.0, rect.h);
            if h > 0.0 {
                self.rounded_rect(Rect::new(x, base - h, bar_w, h), bar_w / 2.0, color)?;
            }
            x += stride;
        }
        Ok(())
    }

    /// Línea horizontal fina con extremos redondeados, centrada verticalmente en `y`.
    pub fn hline(&mut self, x: f32, y: f32, width: f32, thickness: f32, color: Rgba) -> Result<()> {
        self.rounded_rect(
            Rect::new(x, y - thickness / 2.0, width, thickness),
            thickness / 2.0,
            color,
        )
    }

    /// Dibuja `bytes` (PNG/JPEG/BMP/GIF) escalándolos a `rect`, con recorte redondeado
    /// si `radius > 0`. Decodifica en memoria con WIC y respeta la transformación actual.
    pub fn image(&mut self, rect: Rect, radius: f32, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty()
            || rect.w <= 0.0
            || rect.h <= 0.0
            || !rect.w.is_finite()
            || !rect.h.is_finite()
        {
            return Ok(());
        }
        unsafe {
            let stream =
                SHCreateMemStream(Some(bytes)).ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let decoder = factory.CreateDecoderFromStream(
                &stream,
                core::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?;
            let (mut ow, mut oh) = (0u32, 0u32);
            frame.GetSize(&mut ow, &mut oh)?;
            let frame_source: IWICBitmapSource = frame.cast()?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                &frame_source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let mut source: IWICBitmapSource = converter.cast()?;
            // La textura se limita al tamaño en píxeles en que se dibuja: evita subir a la
            // GPU imágenes mucho mayores que su destino (portadas, miniaturas, iconos).
            if ow > 0 && oh > 0 {
                let max_w = (rect.w * self.scale).ceil().max(1.0);
                let max_h = (rect.h * self.scale).ceil().max(1.0);
                let k = (max_w / ow as f32).min(max_h / oh as f32).min(1.0);
                if k < 0.99 {
                    let tw = ((ow as f32 * k).round() as u32).max(1);
                    let th = ((oh as f32 * k).round() as u32).max(1);
                    let scaler = factory.CreateBitmapScaler()?;
                    scaler.Initialize(&source, tw, th, WICBitmapInterpolationModeFant)?;
                    source = scaler.cast()?;
                }
            }
            let bitmap = self.target.CreateBitmapFromWicBitmap(&source, None)?;
            self.draw_bitmap(&bitmap, rect, radius)
        }
    }

    /// Dibuja una imagen ya decodificada (BGRA premultiplicado; ver [`decode_image_scaled`])
    /// escalándola a `rect`, con recorte redondeado si `radius > 0`.
    pub fn pixels(&mut self, rect: Rect, radius: f32, image: &ImagePixels) -> Result<()> {
        if image.width == 0
            || image.height == 0
            || image.pixels.len() < (image.width as usize * image.height as usize * 4)
            || rect.w <= 0.0
            || rect.h <= 0.0
            || !rect.w.is_finite()
            || !rect.h.is_finite()
        {
            return Ok(());
        }
        unsafe {
            let size = D2D_SIZE_U {
                width: image.width,
                height: image.height,
            };
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let stride = image
                .width
                .checked_mul(4)
                .ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
            let bitmap = self.target.CreateBitmap(
                size,
                Some(image.pixels.as_ptr().cast()),
                stride,
                &properties,
            )?;
            self.draw_bitmap(&bitmap, rect, radius)
        }
    }

    /// Dibuja `bitmap` escalándolo a `rect`, con recorte redondeado si `radius > 0`.
    fn draw_bitmap(&mut self, bitmap: &ID2D1Bitmap, rect: Rect, radius: f32) -> Result<()> {
        unsafe {
            let dest = rect.to_d2d();
            let radius = if radius.is_finite() {
                radius.clamp(0.0, rect.w.min(rect.h) / 2.0)
            } else {
                0.0
            };
            if radius > 0.0 {
                let rounded = D2D1_ROUNDED_RECT {
                    rect: dest,
                    radiusX: radius,
                    radiusY: radius,
                };
                let d2d_factory = self.target.GetFactory()?;
                let geometry = d2d_factory.CreateRoundedRectangleGeometry(&rounded)?;
                let mask: ID2D1Geometry = geometry.cast()?;
                let layer = self.target.CreateLayer(None)?;
                let parameters = D2D1_LAYER_PARAMETERS {
                    contentBounds: dest,
                    geometricMask: core::mem::ManuallyDrop::new(Some(mask)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2 {
                        m11: 1.0,
                        m12: 0.0,
                        m21: 0.0,
                        m22: 1.0,
                        m31: 0.0,
                        m32: 0.0,
                    },
                    opacity: 1.0,
                    opacityBrush: core::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                self.target.PushLayer(&parameters, &layer);
                self.target.DrawBitmap(
                    bitmap,
                    Some(&dest),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
                self.target.PopLayer();
            } else {
                self.target.DrawBitmap(
                    bitmap,
                    Some(&dest),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        Ok(())
    }

    /// Dibuja `draw` dentro de una capa con opacidad global `0..=1` y recorte `bounds`.
    /// Con opacidad casi completa dibuja directamente, sin capa intermedia.
    pub fn with_opacity<T>(
        &mut self,
        bounds: Rect,
        opacity: f32,
        draw: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if opacity >= 0.999 || bounds.w <= 0.0 || bounds.h <= 0.0 {
            return draw(self);
        }
        let layer = unsafe { self.target.CreateLayer(None) }?;
        let parameters = D2D1_LAYER_PARAMETERS {
            contentBounds: bounds.to_d2d(),
            geometricMask: core::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2 {
                m11: 1.0,
                m12: 0.0,
                m21: 0.0,
                m22: 1.0,
                m31: 0.0,
                m32: 0.0,
            },
            opacity,
            opacityBrush: core::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { self.target.PushLayer(&parameters, &layer) };
        let result = draw(self);
        unsafe { self.target.PopLayer() };
        result
    }

    /// Dibuja un arco de circunferencia con grosor y extremos redondeados.
    ///
    /// `start_angle` y `sweep_angle` van en grados: 0° apunta a la derecha (las 3 en punto),
    /// los ángulos positivos giran en sentido horario (eje Y hacia abajo) y un barrido
    /// negativo gira en sentido antihorario. Un barrido de ±360° cierra el círculo.
    pub fn arc(
        &mut self,
        center: (f32, f32),
        radius: f32,
        start_angle: f32,
        sweep_angle: f32,
        thickness: f32,
        color: Rgba,
    ) -> Result<()> {
        if !radius.is_finite()
            || !thickness.is_finite()
            || !start_angle.is_finite()
            || !sweep_angle.is_finite()
            || radius <= 0.0
            || thickness <= 0.0
        {
            return Ok(());
        }
        let sweep = sweep_angle.clamp(-360.0, 360.0);
        if sweep.abs() < 0.05 {
            // Sin recorrido útil: un punto redondo del grosor del trazo.
            let point = arc_point(center, radius, start_angle);
            return self.dot(point, thickness, color);
        }
        let start = arc_point(center, radius, start_angle);
        let end = arc_point(center, radius, start_angle + sweep);
        let (geometry, sink) = unsafe {
            let factory = self.target.GetFactory()?;
            let geometry = factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            (geometry, sink)
        };
        let clockwise = sweep >= 0.0;
        let arc_size = if sweep.abs() > 180.0 {
            D2D1_ARC_SIZE_LARGE
        } else {
            D2D1_ARC_SIZE_SMALL
        };
        let segment = D2D1_ARC_SEGMENT {
            point: Vector2 { x: end.0, y: end.1 },
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: if clockwise {
                D2D1_SWEEP_DIRECTION_CLOCKWISE
            } else {
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
            },
            arcSize: arc_size,
        };
        unsafe {
            sink.BeginFigure(
                Vector2 {
                    x: start.0,
                    y: start.1,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddArc(&segment);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
        }
        let style = self.stroke_style(None)?;
        self.draw_geometry(&geometry, thickness, color, Some(&style))
    }

    /// Dibuja una polilínea abierta con vértices y extremos redondeados.
    /// Con menos de dos puntos dibuja un punto del grosor indicado.
    pub fn polyline(&mut self, points: &[(f32, f32)], thickness: f32, color: Rgba) -> Result<()> {
        if !thickness.is_finite() || thickness <= 0.0 || points.is_empty() {
            return Ok(());
        }
        if points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
            return Ok(());
        }
        let first = points[0];
        if points.len() == 1 {
            return self.dot(first, thickness, color);
        }
        let factory = unsafe { self.target.GetFactory() }?;
        let geometry = unsafe { factory.CreatePathGeometry()? };
        let sink = unsafe { geometry.Open()? };
        let rest: Vec<Vector2> = points[1..].iter().map(|&(x, y)| Vector2 { x, y }).collect();
        unsafe {
            sink.BeginFigure(
                Vector2 {
                    x: first.0,
                    y: first.1,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddLines(&rest);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
        }
        let style = self.stroke_style(None)?;
        self.draw_geometry(&geometry, thickness, color, Some(&style))
    }

    /// Línea discontinua entre dos puntos; `dash` y `gap` en DIPs (si no son válidos
    /// dibuja una línea sólida). Extremos redondeados.
    #[allow(clippy::too_many_arguments)]
    pub fn dashed_line(
        &mut self,
        from: (f32, f32),
        to: (f32, f32),
        thickness: f32,
        dash: f32,
        gap: f32,
        color: Rgba,
    ) -> Result<()> {
        if !thickness.is_finite() || thickness <= 0.0 {
            return Ok(());
        }
        if [from.0, from.1, to.0, to.1].iter().any(|v| !v.is_finite()) {
            return Ok(());
        }
        let factory = unsafe { self.target.GetFactory() }?;
        let geometry = unsafe { factory.CreatePathGeometry()? };
        let sink = unsafe { geometry.Open()? };
        unsafe {
            sink.BeginFigure(
                Vector2 {
                    x: from.0,
                    y: from.1,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddLine(Vector2 { x: to.0, y: to.1 });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
        }
        let custom = if dash.is_finite() && gap.is_finite() && dash > 0.0 && gap > 0.0 {
            Some([dash / thickness, gap / thickness])
        } else {
            None
        };
        let style = self.stroke_style(custom.as_ref().map(|dashes| dashes.as_slice()))?;
        self.draw_geometry(&geometry, thickness, color, Some(&style))
    }

    /// Línea horizontal discontinua centrada en `y` (guiones y huecos de 4 DIP).
    pub fn dashed_hline(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        thickness: f32,
        color: Rgba,
    ) -> Result<()> {
        if !width.is_finite() || width <= 0.0 {
            return Ok(());
        }
        self.dashed_line((x, y), (x + width, y), thickness, 4.0, 4.0, color)
    }

    /// Pincel del color indicado, reutilizando el del pintor.
    fn set_brush(&mut self, color: Rgba) {
        unsafe {
            self.brush.SetColor(&d2d_color(color));
        }
    }

    /// Punto cuadrado con esquinas redondeadas (círculo) centrado en `point`.
    fn dot(&mut self, point: (f32, f32), diameter: f32, color: Rgba) -> Result<()> {
        let half = diameter / 2.0;
        self.rounded_rect(
            Rect::new(point.0 - half, point.1 - half, diameter, diameter),
            half,
            color,
        )
    }

    /// Estilo de trazo con extremos y uniones redondeados; `dashes` opcional en múltiplos
    /// del grosor (convención de Direct2D).
    fn stroke_style(&self, dashes: Option<&[f32]>) -> Result<ID2D1StrokeStyle> {
        let factory = unsafe { self.target.GetFactory() }?;
        let dashed = dashes.is_some();
        let properties = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: if dashed {
                D2D1_CAP_STYLE_FLAT
            } else {
                D2D1_CAP_STYLE_ROUND
            },
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: if dashed {
                D2D1_DASH_STYLE_CUSTOM
            } else {
                D2D1_DASH_STYLE_SOLID
            },
            dashOffset: 0.0,
        };
        unsafe { factory.CreateStrokeStyle(&properties, dashes) }
    }

    /// Traza una geometría abierta con el color, grosor y estilo indicados.
    fn draw_geometry(
        &mut self,
        geometry: &ID2D1PathGeometry,
        thickness: f32,
        color: Rgba,
        style: Option<&ID2D1StrokeStyle>,
    ) -> Result<()> {
        self.set_brush(color);
        unsafe {
            self.target
                .DrawGeometry(geometry, &self.brush, thickness, style);
        }
        Ok(())
    }

    /// Texto de una línea, centrado verticalmente en `rect` y alineado según `style`.
    /// Con `style.mono` usa la fuente monoespaciada.
    pub fn text(&mut self, text: &str, rect: Rect, style: TextStyle) -> Result<()> {
        let font = if style.mono { MONO_FONT } else { "Segoe UI" };
        self.text_in_font(text, rect, font, style)
    }

    /// Glifo de icono de una línea con la fuente de iconos del sistema (Fluent en Windows 11,
    /// MDL2 en Windows 10), centrado en `rect` según `align`. No registra región.
    pub fn icon(
        &mut self,
        glyph: &str,
        rect: Rect,
        size: f32,
        color: Rgba,
        align: Align,
    ) -> Result<()> {
        let font = if dux_platform::winver::is_win11() {
            "Segoe Fluent Icons"
        } else {
            "Segoe MDL2 Assets"
        };
        let style = TextStyle::new(size, 400, color, align);
        self.text_in_font(glyph, rect, font, style)
    }

    /// Rellena un rectángulo redondeado con un degradado lineal vertical
    /// (posición 0 arriba, 1 abajo). Los stops se ordenan y se limitan a 0..=1.
    pub fn linear_gradient(
        &mut self,
        rect: Rect,
        radius: f32,
        stops: &[(f32, Rgba)],
    ) -> Result<()> {
        if stops.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
            return Ok(());
        }
        let mut ordered: Vec<(f32, Rgba)> = stops
            .iter()
            .map(|(position, color)| {
                let position = if position.is_finite() {
                    position.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (position, *color)
            })
            .collect();
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
        let gradient: Vec<D2D1_GRADIENT_STOP> = ordered
            .iter()
            .map(|(position, color)| D2D1_GRADIENT_STOP {
                position: *position,
                color: d2d_color(*color),
            })
            .collect();
        let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
        let rounded = D2D1_ROUNDED_RECT {
            rect: rect.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        };
        let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 {
                x: rect.x,
                y: rect.y,
            },
            endPoint: Vector2 {
                x: rect.x,
                y: rect.y + rect.h,
            },
        };
        unsafe {
            let collection = self.target.CreateGradientStopCollection(
                &gradient,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = self
                .target
                .CreateLinearGradientBrush(&properties, None, &collection)?;
            self.target.FillRoundedRectangle(&rounded, &brush);
        }
        Ok(())
    }

    /// Dibuja una línea de texto con la fuente indicada; base común de `text` e `icon`.
    fn text_in_font(&mut self, text: &str, rect: Rect, font: &str, style: TextStyle) -> Result<()> {
        let alignment = match style.align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let font_wide = wide_null(font);
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                PCWSTR(font_wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(style.weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                w!("es-ES"),
            )?;
            let _ = format.SetTextAlignment(alignment);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            self.brush.SetColor(&d2d_color(style.color));
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = rect.to_d2d();
            self.target.DrawText(
                &wide,
                &format,
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }

    /// Ancho en DIPs que ocuparía `text` en una línea, con la misma fuente que `text`.
    pub fn measure_text(&self, text: &str, size: f32, weight: u16) -> f32 {
        self.measure_text_with(text, size, weight, false)
    }

    /// Ancho en DIPs que ocuparía `text` en una línea con la fuente monoespaciada.
    /// Devuelve el ancho de avance natural (suma de avances de glifos, incluido el
    /// espaciado entre ellos), el mismo que usa DirectWrite al dibujar con `TextStyle::mono`.
    pub fn measure_text_mono(&self, text: &str, size: f32, weight: u16) -> f32 {
        self.measure_text_with(text, size, weight, true)
    }

    /// Ancho de avance de `text` en una línea con la fuente indicada (`mono` = Consolas).
    /// Para alinear columnas de ancho fijo con monoespaciada, cada carácter ASCII ocupa
    /// el mismo avance: `avance = measure_text_mono("0", size, weight)`.
    pub fn measure_text_with(&self, text: &str, size: f32, weight: u16, mono: bool) -> f32 {
        let family = if mono { MONO_FONT } else { "Segoe UI" };
        let family_wide = wide_null(family);
        unsafe {
            let Ok(format) = self.dwrite.CreateTextFormat(
                PCWSTR(family_wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("es-ES"),
            ) else {
                return 0.0;
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &format, 4096.0, 4096.0) else {
                return 0.0;
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.width
            } else {
                0.0
            }
        }
    }

    /// Registra una región de hit-test en DIPs.
    pub fn region(&mut self, id: &'static str, rect: Rect) {
        self.region_with(id, rect, 0);
    }

    /// Registra una región de hit-test con un dato asociado (en coordenadas raíz).
    pub fn region_with(&mut self, id: &'static str, rect: Rect, extra: u64) {
        let (ox, oy) = self.region_offset;
        let rect = Rect::new(rect.x + ox, rect.y + oy, rect.w, rect.h);
        self.regions.push(Region { id, rect, extra });
    }

    pub(crate) fn into_regions(self) -> Vec<Region> {
        self.regions
    }
}

/// Alturas normalizadas de la sparkline: las últimas `max_bars` muestras finitas,
/// entre el mínimo (o 0) y el máximo, con una altura mínima de 2 DIP.
fn sparkline_heights(values: &[f32], max_bars: usize, height: f32) -> Vec<f32> {
    if max_bars == 0 || height <= 0.0 || !height.is_finite() {
        return Vec::new();
    }
    let finite: Vec<f32> = values
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .collect();
    if finite.is_empty() {
        return Vec::new();
    }
    let start = finite.len().saturating_sub(max_bars);
    let slice = &finite[start..];
    let low = slice.iter().copied().fold(f32::INFINITY, f32::min).min(0.0);
    let high = slice.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let span = high - low;
    let min_bar = 2.0_f32.min(height);
    if span <= f32::EPSILON {
        return vec![min_bar; slice.len()];
    }
    slice
        .iter()
        .map(|value| {
            let norm = ((value - low) / span).clamp(0.0, 1.0);
            (norm * height).max(min_bar).min(height)
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/unit/painter_tests.rs"]
mod tests;

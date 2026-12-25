//! `Painter`: dibujo mínimo sobre Direct2D + DirectWrite en DIPs.
//!
//! Todas las coordenadas son DIPs desde la esquina superior izquierda del destino;
//! la escala del monitor va en la transformación para que el texto no varíe entre fotogramas.

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE,
    D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1Geometry,
    ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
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

/// Estilo de una línea de texto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Tamaño en DIPs.
    pub size: f32,
    /// Grosor DirectWrite (400 normal, 600 seminegrita, 700 negrita).
    pub weight: u16,
    pub color: Rgba,
    pub align: Align,
}

impl TextStyle {
    pub const fn new(size: f32, weight: u16, color: Rgba, align: Align) -> Self {
        Self {
            size,
            weight,
            color,
            align,
        }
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
    /// Desplazamiento acumulado de `with_translate`, aplicado al registrar regiones.
    region_offset: (f32, f32),
}

fn d2d_color(color: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: color.0 as f32 / 255.0,
        g: color.1 as f32 / 255.0,
        b: color.2 as f32 / 255.0,
        a: color.3 as f32 / 255.0,
    }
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
            let source: IWICBitmapSource = converter.cast()?;
            let bitmap = self.target.CreateBitmapFromWicBitmap(&source, None)?;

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
                    &bitmap,
                    Some(&dest),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
                self.target.PopLayer();
            } else {
                self.target.DrawBitmap(
                    &bitmap,
                    Some(&dest),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        Ok(())
    }

    /// Texto de una línea, centrado verticalmente en `rect` y alineado según `style`.
    pub fn text(&mut self, text: &str, rect: Rect, style: TextStyle) -> Result<()> {
        self.text_in_font(text, rect, "Segoe UI", style)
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
        unsafe {
            let Ok(format) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"),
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
mod tests {
    use super::*;

    #[test]
    fn sparkline_normaliza_entre_cero_y_maximo() {
        let heights = sparkline_heights(&[0.0, 5.0, 10.0], 10, 20.0);
        assert_eq!(heights, vec![2.0, 10.0, 20.0]);
    }

    #[test]
    fn sparkline_usa_minimo_y_maximo_y_recorta_lo_antiguo() {
        // Con valores negativos el mínimo es el mínimo real.
        let heights = sparkline_heights(&[-10.0, 0.0, 10.0], 10, 20.0);
        assert_eq!(heights, vec![2.0, 10.0, 20.0]);
        // Solo caben dos barras: se quedan las muestras más recientes.
        let heights = sparkline_heights(&[10.0, 0.0, 5.0], 2, 20.0);
        assert_eq!(heights, vec![2.0, 20.0]);
    }

    #[test]
    fn sparkline_constante_invalida_y_vacia() {
        assert!(sparkline_heights(&[], 4, 20.0).is_empty());
        assert!(sparkline_heights(&[f32::NAN, f32::INFINITY], 4, 20.0).is_empty());
        assert!(sparkline_heights(&[1.0], 0, 20.0).is_empty());
        // Un valor constante positivo se normaliza contra 0 (barra llena).
        assert_eq!(sparkline_heights(&[3.0, 3.0], 4, 20.0), vec![20.0, 20.0]);
        // Todo ceros no divide por cero: altura mínima.
        assert_eq!(sparkline_heights(&[0.0, 0.0], 4, 20.0), vec![2.0, 2.0]);
        // Altura menor que 2 DIP: nunca se sale del rectángulo.
        assert_eq!(sparkline_heights(&[0.0, 1.0], 4, 1.0), vec![1.0, 1.0]);
    }

    /// PNG 4×4 rojo generado con GDI+ (firma, IHDR, IDAT y IEND).
    const PNG_ROJO: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 6,
        0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 1, 115, 82, 71, 66, 0, 174, 206, 28, 233, 0, 0, 0, 4,
        103, 65, 77, 65, 0, 0, 177, 143, 11, 252, 97, 5, 0, 0, 0, 9, 112, 72, 89, 115, 0, 0, 14,
        195, 0, 0, 14, 195, 1, 199, 111, 168, 100, 0, 0, 0, 18, 73, 68, 65, 84, 24, 87, 99, 184,
        163, 97, 243, 31, 25, 51, 144, 46, 0, 0, 194, 120, 35, 241, 162, 64, 185, 43, 0, 0, 0, 0,
        73, 69, 78, 68, 174, 66, 96, 130,
    ];

    #[test]
    fn image_decodifica_png_y_falla_sin_romper() {
        use dux_platform::gfx::{BitmapTarget, dwrite_factory};
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // WIC necesita COM en el hilo; si ya estaba inicializado el resultado se ignora.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let Ok(target) = BitmapTarget::new(48, 48) else {
            return;
        };
        let Ok(dwrite) = dwrite_factory() else {
            return;
        };
        let valida = target.draw(|rt| {
            crate::paint_target(rt, &dwrite, 1.0, |painter| {
                painter.image(Rect::new(4.0, 4.0, 40.0, 40.0), 8.0, PNG_ROJO)
            })
        });
        assert!(valida.is_ok(), "PNG valido: {valida:?}");
        let invalida = target.draw(|rt| {
            crate::paint_target(rt, &dwrite, 1.0, |painter| {
                painter.image(Rect::new(4.0, 4.0, 40.0, 40.0), 0.0, &[1, 2, 3, 4])
            })
        });
        assert!(invalida.is_err(), "bytes invalidos: {invalida:?}");
    }

    #[test]
    fn rect_contiene_solo_su_interior() {
        let rect = Rect::new(10.0, 20.0, 30.0, 40.0);
        assert!(rect.contains(10.0, 20.0));
        assert!(rect.contains(39.9, 59.9));
        assert!(!rect.contains(40.0, 30.0));
        assert!(!rect.contains(15.0, 60.0));
    }
}

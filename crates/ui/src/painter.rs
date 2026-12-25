//! `Painter`: dibujo mínimo sobre Direct2D + DirectWrite en DIPs.
//!
//! Todas las coordenadas son DIPs desde la esquina superior izquierda del destino;
//! la escala del monitor va en la transformación para que el texto no varíe entre fotogramas.

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
};
use windows::core::{PCWSTR, Result, w};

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

    /// Línea horizontal fina con extremos redondeados, centrada verticalmente en `y`.
    pub fn hline(&mut self, x: f32, y: f32, width: f32, thickness: f32, color: Rgba) -> Result<()> {
        self.rounded_rect(
            Rect::new(x, y - thickness / 2.0, width, thickness),
            thickness / 2.0,
            color,
        )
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

    /// Registra una región de hit-test con un dato asociado.
    pub fn region_with(&mut self, id: &'static str, rect: Rect, extra: u64) {
        self.regions.push(Region { id, rect, extra });
    }

    pub(crate) fn into_regions(self) -> Vec<Region> {
        self.regions
    }
}

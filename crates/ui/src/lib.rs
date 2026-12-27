//! Componentes de interfaz de DUX: dibujo, tema, widgets y regiones de interacción.

pub mod form;
pub mod input;
pub mod kit;
pub mod list;
pub mod motion;
pub mod painter;
pub mod pill;
pub mod theme;
pub mod widgets;

pub use painter::{
    Align, HitMap, ImagePixels, Painter, Rect, Region, TextStyle, decode_image_scaled,
};
pub use theme::{Rgba, Theme, accents};
pub use widgets::{glass_card, icon_badge, sheen};

use dux_platform::gfx::Surface;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
pub use windows::core::{Error, Result};

/// Dibuja sobre la superficie de la plataforma en DIPs y devuelve las regiones registradas.
pub fn paint<F>(surface: &Surface, dwrite: &IDWriteFactory, scale: f32, draw: F) -> Result<HitMap>
where
    F: FnOnce(&mut Painter<'_>) -> Result<()>,
{
    // La superficie puede vivir dentro de un atlas del compositor; `origin` es su esquina.
    surface.draw(|target, origin| paint_at(target, dwrite, scale, origin, draw))
}

/// Igual que `paint`, sobre cualquier destino Direct2D (por ejemplo, un bitmap para capturas).
pub fn paint_target<F>(
    target: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    scale: f32,
    draw: F,
) -> Result<HitMap>
where
    F: FnOnce(&mut Painter<'_>) -> Result<()>,
{
    paint_at(target, dwrite, scale, (0.0, 0.0), draw)
}

fn paint_at<F>(
    target: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    scale: f32,
    origin: (f32, f32),
    draw: F,
) -> Result<HitMap>
where
    F: FnOnce(&mut Painter<'_>) -> Result<()>,
{
    let mut painter = Painter::new(target, dwrite, scale, origin)?;
    draw(&mut painter)?;
    Ok(HitMap::new(painter.into_regions()))
}

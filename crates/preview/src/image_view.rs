//! Modo imagen: visor con zoom y desplazamiento, y recorte con relación de aspecto.

use std::io::Cursor;

use dux_core::format::human_bytes;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::{Rgba, Theme, widgets};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, RgbaImage};

use crate::common::{self, draw_button, draw_icon_button, fit_text, tr, tr_args};
use crate::{PreviewRequest, PreviewValues};

pub const IMAGE_VIEWPORT: &str = "preview.image.viewport";
pub const IMAGE_MODE_VIEW: &str = "preview.image.mode.view";
pub const IMAGE_MODE_CROP: &str = "preview.image.mode.crop";
pub const IMAGE_ZOOM_IN: &str = "preview.image.zoom_in";
pub const IMAGE_ZOOM_OUT: &str = "preview.image.zoom_out";
pub const IMAGE_FIT: &str = "preview.image.fit";
pub const IMAGE_RATIO: &str = "preview.image.ratio";
pub const IMAGE_STEP: &str = "preview.image.step";
pub const IMAGE_CENTER: &str = "preview.image.center";
pub const IMAGE_RESET: &str = "preview.image.reset";

/// Lado máximo de la miniatura RGBA que se sube al pintor.
pub const MAX_THUMB_SIDE: u32 = 1400;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 16.0;
const ZOOM_BUTTON_STEP: f32 = 1.25;
const SIDE_W: f32 = 272.0;

/// Rectángulo de recorte en píxeles originales de la imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl CropRect {
    pub fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_values(values: &PreviewValues) -> Option<Self> {
        match values {
            PreviewValues::ImageCrop {
                x,
                y,
                width,
                height,
            } => Some(Self::new(*x, *y, *width, *height)),
            _ => None,
        }
    }

    pub fn to_values(self) -> PreviewValues {
        PreviewValues::ImageCrop {
            x: self.x,
            y: self.y,
            width: self.w,
            height: self.h,
        }
    }
}

/// Los 8 tiradores del rectángulo de recorte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle8 {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

/// Campos numéricos editables con los botones ±.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropField {
    X,
    Y,
    Width,
    Height,
}

impl CropField {
    pub fn index(self) -> u64 {
        match self {
            CropField::X => 0,
            CropField::Y => 1,
            CropField::Width => 2,
            CropField::Height => 3,
        }
    }
}

/// Relaciones de aspecto predefinidas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RatioPreset {
    Free,
    Square,
    R4x3,
    R16x9,
    Original,
}

impl RatioPreset {
    pub const ALL: [RatioPreset; 5] = [
        RatioPreset::Free,
        RatioPreset::Square,
        RatioPreset::R4x3,
        RatioPreset::R16x9,
        RatioPreset::Original,
    ];

    pub fn index(self) -> u64 {
        match self {
            RatioPreset::Free => 0,
            RatioPreset::Square => 1,
            RatioPreset::R4x3 => 2,
            RatioPreset::R16x9 => 3,
            RatioPreset::Original => 4,
        }
    }

    pub fn from_index(index: u64) -> Option<Self> {
        Self::ALL.get(index as usize).copied()
    }

    pub fn label(self) -> String {
        match self {
            RatioPreset::Free => tr("preview.image.ratio.free", "Libre"),
            RatioPreset::Square => "1:1".to_string(),
            RatioPreset::R4x3 => "4:3".to_string(),
            RatioPreset::R16x9 => "16:9".to_string(),
            RatioPreset::Original => tr("preview.image.ratio.original", "Original"),
        }
    }

    /// Relación ancho/alto; `None` = libre.
    pub fn ratio(self, img_w: u32, img_h: u32) -> Option<f32> {
        match self {
            RatioPreset::Free => None,
            RatioPreset::Square => Some(1.0),
            RatioPreset::R4x3 => Some(4.0 / 3.0),
            RatioPreset::R16x9 => Some(16.0 / 9.0),
            RatioPreset::Original => (img_w > 0 && img_h > 0).then(|| img_w as f32 / img_h as f32),
        }
    }
}

/// Lado mínimo de un recorte: 8 px o el lado de la imagen si es más pequeña.
pub fn min_crop_side(img_w: u32, img_h: u32) -> u32 {
    8.min(img_w).min(img_h).max(1)
}

/// Recorta el rectángulo a los límites de la imagen; `None` si no queda área visible.
pub fn clamp_crop(rect: CropRect, img_w: u32, img_h: u32) -> Option<CropRect> {
    if img_w == 0 || img_h == 0 || rect.w == 0 || rect.h == 0 {
        return None;
    }
    if rect.x >= img_w || rect.y >= img_h {
        return None;
    }
    let right = rect.x.saturating_add(rect.w).min(img_w);
    let bottom = rect.y.saturating_add(rect.h).min(img_h);
    if right <= rect.x || bottom <= rect.y {
        return None;
    }
    Some(CropRect::new(
        rect.x,
        rect.y,
        right - rect.x,
        bottom - rect.y,
    ))
}

/// Recorte inicial por defecto: 80 % central de la imagen.
pub fn default_crop(img_w: u32, img_h: u32) -> CropRect {
    let img_w = img_w.max(1);
    let img_h = img_h.max(1);
    let w = ((img_w as f32 * 0.8).round() as u32).clamp(1, img_w);
    let h = ((img_h as f32 * 0.8).round() as u32).clamp(1, img_h);
    CropRect::new((img_w - w) / 2, (img_h - h) / 2, w, h)
}

/// Rectángulo centrado de tamaño `w × h` dentro de la imagen.
pub fn center_crop(w: u32, h: u32, img_w: u32, img_h: u32) -> CropRect {
    let img_w = img_w.max(1);
    let img_h = img_h.max(1);
    let w = w.clamp(1, img_w);
    let h = h.clamp(1, img_h);
    CropRect::new((img_w - w) / 2, (img_h - h) / 2, w, h)
}

/// Mayor rectángulo con la relación `ratio` centrado en `center` que cabe en la imagen.
pub fn ratio_rect_centered(img_w: u32, img_h: u32, center: (f32, f32), ratio: f32) -> CropRect {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    if !(ratio.is_finite() && ratio > 0.0) {
        return center_crop(img_w, img_h, img_w, img_h);
    }
    let cx = if center.0.is_finite() {
        center.0.clamp(0.0, iw)
    } else {
        iw / 2.0
    };
    let cy = if center.1.is_finite() {
        center.1.clamp(0.0, ih)
    } else {
        ih / 2.0
    };
    // Mayor rect con esa relación que cabe en la imagen completa.
    let (mut w, mut h) = if iw / ih >= ratio {
        (ih * ratio, ih)
    } else {
        (iw, iw / ratio)
    };
    // Limitado por la distancia entre el centro pedido y los bordes.
    let room_w = 2.0 * cx.min(iw - cx);
    let room_h = 2.0 * cy.min(ih - cy);
    w = w.min(room_w);
    h = h.min(room_h);
    if w.max(h) <= 0.0 {
        return center_crop(1, 1, img_w, img_h);
    }
    if w / h > ratio {
        w = h * ratio;
    } else {
        h = w / ratio;
    }
    let w = (w.floor() as u32).clamp(1, img_w);
    let h = (h.floor() as u32).clamp(1, img_h);
    let x = (cx - w as f32 / 2.0).round().clamp(0.0, (img_w - w) as f32) as u32;
    let y = (cy - h as f32 / 2.0).round().clamp(0.0, (img_h - h) as f32) as u32;
    CropRect::new(x, y, w, h)
}

/// Ajusta el recorte actual a una relación manteniendo su centro.
pub fn apply_ratio(crop: CropRect, img_w: u32, img_h: u32, ratio: f32) -> CropRect {
    let center = (
        crop.x as f32 + crop.w as f32 / 2.0,
        crop.y as f32 + crop.h as f32 / 2.0,
    );
    ratio_rect_centered(img_w, img_h, center, ratio)
}

/// Desplaza el recorte `(dx, dy)` píxeles sin salirse de la imagen.
pub fn move_crop(crop: CropRect, dx: i64, dy: i64, img_w: u32, img_h: u32) -> CropRect {
    let w = crop.w.clamp(1, img_w.max(1));
    let h = crop.h.clamp(1, img_h.max(1));
    let max_x = img_w.saturating_sub(w) as i64;
    let max_y = img_h.saturating_sub(h) as i64;
    let x = (crop.x as i64 + dx).clamp(0, max_x.max(0)) as u32;
    let y = (crop.y as i64 + dy).clamp(0, max_y.max(0)) as u32;
    CropRect::new(x, y, w, h)
}

/// Aplica un paso `delta` a uno de los campos numéricos del recorte.
/// Con relación fija, ancho y alto se mantienen proporcionales y el origen no cambia.
pub fn step_crop(
    crop: CropRect,
    field: CropField,
    delta: i64,
    img_w: u32,
    img_h: u32,
    ratio: Option<f32>,
) -> CropRect {
    let img_w = img_w.max(1);
    let img_h = img_h.max(1);
    let min_side = min_crop_side(img_w, img_h) as i64;
    let ratio = ratio.filter(|r| r.is_finite() && *r > 0.0);
    match field {
        CropField::X => {
            let max = img_w.saturating_sub(crop.w) as i64;
            let x = (crop.x as i64 + delta).clamp(0, max.max(0)) as u32;
            CropRect::new(x, crop.y, crop.w, crop.h)
        }
        CropField::Y => {
            let max = img_h.saturating_sub(crop.h) as i64;
            let y = (crop.y as i64 + delta).clamp(0, max.max(0)) as u32;
            CropRect::new(crop.x, y, crop.w, crop.h)
        }
        CropField::Width => {
            let max_w = img_w.saturating_sub(crop.x).max(1);
            let max_h = img_h.saturating_sub(crop.y).max(1);
            if let Some(r) = ratio {
                let by_height = (max_h as f32 * r).floor().max(1.0) as u32;
                let limit = max_w.min(by_height).max(1);
                let lo = (min_side as u32).min(limit) as i64;
                let w = (crop.w as i64 + delta).clamp(lo, limit as i64) as u32;
                let h = ((w as f32 / r).round() as u32).clamp(1, max_h);
                CropRect::new(crop.x, crop.y, w, h)
            } else {
                let lo = (min_side as u32).min(max_w) as i64;
                let w = (crop.w as i64 + delta).clamp(lo, max_w as i64) as u32;
                CropRect::new(crop.x, crop.y, w, crop.h)
            }
        }
        CropField::Height => {
            let max_w = img_w.saturating_sub(crop.x).max(1);
            let max_h = img_h.saturating_sub(crop.y).max(1);
            if let Some(r) = ratio {
                let by_width = (max_w as f32 / r).floor().max(1.0) as u32;
                let limit = max_h.min(by_width).max(1);
                let lo = (min_side as u32).min(limit) as i64;
                let h = (crop.h as i64 + delta).clamp(lo, limit as i64) as u32;
                let w = ((h as f32 * r).round() as u32).clamp(1, max_w);
                CropRect::new(crop.x, crop.y, w, h)
            } else {
                let lo = (min_side as u32).min(max_h) as i64;
                let h = (crop.h as i64 + delta).clamp(lo, max_h as i64) as u32;
                CropRect::new(crop.x, crop.y, crop.w, h)
            }
        }
    }
}

/// Redimensiona el recorte arrastrando un tirador desde `start`. `pointer` va en píxeles
/// originales (puede salirse de la imagen; se limita). Con `ratio` fija se conserva la
/// proporción: en esquinas se ancla la esquina opuesta y en los bordes el eje perpendicular
/// mantiene su centro.
pub fn resize_crop(
    start: CropRect,
    handle: Handle8,
    pointer: (f32, f32),
    img_w: u32,
    img_h: u32,
    ratio: Option<f32>,
) -> CropRect {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let left = start.x as f32;
    let top = start.y as f32;
    let right = (start.x + start.w) as f32;
    let bottom = (start.y + start.h) as f32;
    let min_side = min_crop_side(img_w.max(1), img_h.max(1)) as f32;
    let min_w = min_side.min(start.w.max(1) as f32).max(1.0);
    let min_h = min_side.min(start.h.max(1) as f32).max(1.0);
    let px = if pointer.0.is_finite() {
        pointer.0
    } else {
        left
    };
    let py = if pointer.1.is_finite() {
        pointer.1
    } else {
        top
    };
    let moves_w = matches!(handle, Handle8::W | Handle8::NW | Handle8::SW);
    let moves_e = matches!(handle, Handle8::E | Handle8::NE | Handle8::SE);
    let moves_n = matches!(handle, Handle8::N | Handle8::NE | Handle8::NW);
    let moves_s = matches!(handle, Handle8::S | Handle8::SE | Handle8::SW);
    let ratio = ratio.filter(|r| r.is_finite() && *r > 0.0);

    let Some(r) = ratio else {
        let mut nl = left;
        let mut nr = right;
        let mut nt = top;
        let mut nb = bottom;
        if moves_w {
            nl = px.clamp(0.0, (right - min_w).max(0.0));
        }
        if moves_e {
            nr = px.clamp(left + min_w, iw);
        }
        if moves_n {
            nt = py.clamp(0.0, (bottom - min_h).max(0.0));
        }
        if moves_s {
            nb = py.clamp(top + min_h, ih);
        }
        let x = nl.round().clamp(0.0, iw - 1.0) as i64;
        let y = nt.round().clamp(0.0, ih - 1.0) as i64;
        let r_i = nr.round().clamp((x + 1) as f32, iw) as i64;
        let b_i = nb.round().clamp((y + 1) as f32, ih) as i64;
        let w = (r_i - x).clamp(1, iw as i64 - x) as u32;
        let h = (b_i - y).clamp(1, ih as i64 - y) as u32;
        return CropRect::new(x as u32, y as u32, w, h);
    };

    // Relación fija: el mínimo debe cumplir w >= min_w y h = w / r >= min_h.
    let min_w_ratio = min_w.max(min_h * r);
    let corner = (moves_w || moves_e) && (moves_n || moves_s);
    if corner {
        let (anchor_x, dir_x, avail_w) = if moves_e {
            (left, 1.0_f32, iw - left)
        } else {
            (right, -1.0_f32, right)
        };
        let (anchor_y, dir_y, avail_h) = if moves_s {
            (top, 1.0_f32, ih - top)
        } else {
            (bottom, -1.0_f32, bottom)
        };
        let dx = ((px - anchor_x) * dir_x).max(0.0);
        let dy = ((py - anchor_y) * dir_y).max(0.0);
        let desired = dx.max(dy * r);
        let max_w = avail_w.min(avail_h * r).max(1.0);
        let w = desired.max(min_w_ratio.min(max_w)).min(max_w).max(1.0);
        let max_w_int = (max_w.floor() as i64).max(1);
        let max_h_int = (avail_h.floor() as i64).max(1);
        let mut w_int = (w.round() as i64).clamp(1, max_w_int);
        let mut h_int = ((w_int as f32 / r).round() as i64).clamp(1, max_h_int);
        if (w_int as f32 / r).round() as i64 > max_h_int {
            w_int = ((max_h_int as f32 * r).round() as i64).clamp(1, max_w_int);
        }
        w_int = w_int.clamp(1, img_w.max(1) as i64);
        h_int = h_int.clamp(1, img_h.max(1) as i64);
        let ax = anchor_x.round() as i64;
        let ay = anchor_y.round() as i64;
        let x = if dir_x > 0.0 { ax } else { ax - w_int };
        let y = if dir_y > 0.0 { ay } else { ay - h_int };
        let x = x.clamp(0, (img_w as i64 - w_int).max(0));
        let y = y.clamp(0, (img_h as i64 - h_int).max(0));
        return CropRect::new(x as u32, y as u32, w_int as u32, h_int as u32);
    }
    if moves_w || moves_e {
        // Tiradores horizontales (E/O): el ancho manda y el alto se centra.
        let (anchor_x, dir_x, avail_w) = if moves_e {
            (left, 1.0_f32, iw - left)
        } else {
            (right, -1.0_f32, right)
        };
        let dx = ((px - anchor_x) * dir_x).max(0.0);
        let max_w = avail_w.min(ih * r).max(1.0);
        let w = dx.max(min_w_ratio.min(max_w)).min(max_w).max(1.0);
        let max_w_int = (max_w.floor() as i64).max(1);
        let w_int = (w.round() as i64).clamp(1, max_w_int);
        let h_int = ((w_int as f32 / r).round() as i64).clamp(1, img_h.max(1) as i64);
        let x = if dir_x > 0.0 {
            anchor_x.round() as i64
        } else {
            anchor_x.round() as i64 - w_int
        };
        let x = x.clamp(0, (img_w as i64 - w_int).max(0));
        let cy = (top + bottom) / 2.0;
        let y = (cy - h_int as f32 / 2.0)
            .round()
            .clamp(0.0, (img_h as i64 - h_int).max(0) as f32) as i64;
        return CropRect::new(x as u32, y as u32, w_int as u32, h_int as u32);
    }
    // Tiradores verticales (N/S): el alto manda y el ancho se centra.
    let (anchor_y, dir_y, avail_h) = if moves_s {
        (top, 1.0_f32, ih - top)
    } else {
        (bottom, -1.0_f32, bottom)
    };
    let dy = ((py - anchor_y) * dir_y).max(0.0);
    let max_h = avail_h.min(iw / r).max(1.0);
    let min_h_ratio = (min_w_ratio / r).min(max_h);
    let h = dy.max(min_h_ratio).min(max_h).max(1.0);
    let max_h_int = (max_h.floor() as i64).max(1);
    let h_int = (h.round() as i64).clamp(1, max_h_int);
    let w_int = ((h_int as f32 * r).round() as i64).clamp(1, img_w.max(1) as i64);
    let y = if dir_y > 0.0 {
        anchor_y.round() as i64
    } else {
        anchor_y.round() as i64 - h_int
    };
    let y = y.clamp(0, (img_h as i64 - h_int).max(0));
    let cx = (left + right) / 2.0;
    let x = (cx - w_int as f32 / 2.0)
        .round()
        .clamp(0.0, (img_w as i64 - w_int).max(0) as f32) as i64;
    CropRect::new(x as u32, y as u32, w_int as u32, h_int as u32)
}

/// Posición en pantalla de los 8 tiradores: (tirador, centro, es esquina).
pub fn handle_positions(rect: Rect) -> [(Handle8, (f32, f32), bool); 8] {
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    [
        (Handle8::NW, (x, y), true),
        (Handle8::NE, (x + w, y), true),
        (Handle8::SW, (x, y + h), true),
        (Handle8::SE, (x + w, y + h), true),
        (Handle8::N, (x + w / 2.0, y), false),
        (Handle8::S, (x + w / 2.0, y + h), false),
        (Handle8::W, (x, y + h / 2.0), false),
        (Handle8::E, (x + w, y + h / 2.0), false),
    ]
}

/// Tirador bajo el punto `(x, y)` en DIPs, si lo hay (esquinas con radio 12, bordes con 9).
pub fn hit_handle(rect: Rect, x: f32, y: f32) -> Option<Handle8> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let mut best: Option<(Handle8, f32)> = None;
    for (handle, (hx, hy), corner) in handle_positions(rect) {
        let dx = x - hx;
        let dy = y - hy;
        let distance = (dx * dx + dy * dy).sqrt();
        let radius = if corner { 12.0 } else { 9.0 };
        let along = if corner {
            true
        } else {
            match handle {
                Handle8::N | Handle8::S => x >= rect.x - 2.0 && x <= rect.x + rect.w + 2.0,
                Handle8::W | Handle8::E => y >= rect.y - 2.0 && y <= rect.y + rect.h + 2.0,
                _ => true,
            }
        };
        if along
            && distance <= radius
            && best.is_none_or(|(_, best_distance)| distance < best_distance)
        {
            best = Some((handle, distance));
        }
    }
    best.map(|(handle, _)| handle)
}

/// Texto de relación reducido por el máximo común divisor ("16:9", "4:3", "1:1").
pub fn aspect_text(w: u32, h: u32) -> String {
    if w == 0 || h == 0 {
        return "—".to_string();
    }
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a.max(1)
    }
    let g = gcd(w, h);
    format!("{}:{}", w / g, h / g)
}

/// Posición de la imagen en pantalla.
#[derive(Clone, Copy, Debug)]
pub struct ImageLayout {
    /// Zona útil del visor (interior con margen).
    pub view: Rect,
    /// Rectángulo recortado del visor (el dibujo se recorta aquí).
    pub clip: Rect,
    /// DIPs por píxel original.
    pub scale: f32,
    /// Esquina superior izquierda de la imagen en pantalla.
    pub origin: (f32, f32),
}

/// Calcula la colocación de la imagen y devuelve también el zoom y el pan ya limitados.
pub fn place_image(
    viewport: Rect,
    orig_w: u32,
    orig_h: u32,
    zoom: f32,
    pan: (f32, f32),
) -> (ImageLayout, f32, (f32, f32)) {
    let view = Rect::new(
        viewport.x + 8.0,
        viewport.y + 8.0,
        (viewport.w - 16.0).max(1.0),
        (viewport.h - 16.0).max(1.0),
    );
    let iw = orig_w.max(1) as f32;
    let ih = orig_h.max(1) as f32;
    let fit = (view.w / iw).min(view.h / ih).max(0.0001);
    let zoom = if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    };
    let scale = fit * zoom;
    let disp = (iw * scale, ih * scale);
    let max_x = if disp.0 > view.w {
        (disp.0 - view.w) / 2.0
    } else {
        (view.w - disp.0) / 2.0
    };
    let max_y = if disp.1 > view.h {
        (disp.1 - view.h) / 2.0
    } else {
        (view.h - disp.1) / 2.0
    };
    let pan = (
        if pan.0.is_finite() {
            pan.0.clamp(-max_x, max_x)
        } else {
            0.0
        },
        if pan.1.is_finite() {
            pan.1.clamp(-max_y, max_y)
        } else {
            0.0
        },
    );
    let origin = (
        view.x + (view.w - disp.0) / 2.0 + pan.0,
        view.y + (view.h - disp.1) / 2.0 + pan.1,
    );
    (
        ImageLayout {
            view,
            clip: viewport,
            scale,
            origin,
        },
        zoom,
        pan,
    )
}

/// Convierte un punto de pantalla a píxeles originales de la imagen.
pub fn screen_to_image(x: f32, y: f32, layout: &ImageLayout) -> (f32, f32) {
    let scale = layout.scale.max(0.0001);
    ((x - layout.origin.0) / scale, (y - layout.origin.1) / scale)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Pan {
        last: (f32, f32),
    },
    Move {
        start: CropRect,
        start_pointer: (f32, f32),
    },
    Handle {
        handle: Handle8,
        start: CropRect,
    },
}

/// Estado del modo imagen.
pub(crate) struct ImageState {
    orig_w: u32,
    orig_h: u32,
    thumb_png: Vec<u8>,
    crop_applicable: bool,
    crop_mode: bool,
    baseline: Option<CropRect>,
    crop: CropRect,
    ratio: RatioPreset,
    zoom: f32,
    pan: (f32, f32),
    drag: Option<Drag>,
    hover_handle: Option<Handle8>,
    hover_move: bool,
    layout: Option<ImageLayout>,
}

fn format_label(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::WebP => "WebP",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Gif => "GIF",
        _ => "Imagen",
    }
}

fn image_error(path: &std::path::Path, detail: impl std::fmt::Display) -> String {
    tr_args(
        "preview.error.image_load",
        "No se pudo cargar la imagen «{name}»: {detail}",
        &[
            ("name", &common::file_name(path)),
            ("detail", &detail.to_string()),
        ],
    )
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(cursor.into_inner())
}

fn decode_image_rgba(path: &std::path::Path) -> Result<(RgbaImage, ImageFormat), String> {
    let reader = image::ImageReader::open(path)
        .map_err(|error| image_error(path, error))?
        .with_guessed_format()
        .map_err(|error| image_error(path, error))?;
    let format = reader.format().ok_or_else(|| {
        image_error(
            path,
            tr("preview.error.image_format", "formato no reconocido"),
        )
    })?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|error| image_error(path, error))?;
    // La orientación EXIF se lee del decodificador (JPEG, TIFF y WebP) y se aplica después.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut decoded =
        DynamicImage::from_decoder(decoder).map_err(|error| image_error(path, error))?;
    decoded.apply_orientation(orientation);
    Ok((decoded.to_rgba8(), format))
}

/// Dimensiones originales de una imagen (ya con la orientación EXIF aplicada) leyendo
/// solo la cabecera, sin decodificarla entera. `None` si no se puede leer.
pub fn image_dimensions(path: &std::path::Path) -> Option<(u32, u32)> {
    let reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (w, h) = decoder.dimensions();
    let swapped = matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let (w, h) = if swapped { (h, w) } else { (w, h) };
    (w > 0 && h > 0).then_some((w, h))
}

impl ImageState {
    pub fn load(request: &PreviewRequest) -> Result<(Self, String), String> {
        let path = &request.path;
        let file_size = common::readable_file_size(path)?;
        let (rgba, format) = decode_image_rgba(path)?;
        let (orig_w, orig_h) = rgba.dimensions();
        if orig_w == 0 || orig_h == 0 {
            return Err(image_error(
                path,
                tr("preview.error.image_empty", "la imagen está vacía"),
            ));
        }
        // Miniatura para dibujar: lado máximo de 1400 px para no frenar el pintado.
        let thumb = if orig_w > MAX_THUMB_SIDE || orig_h > MAX_THUMB_SIDE {
            let scale = MAX_THUMB_SIDE as f32 / orig_w.max(orig_h) as f32;
            let tw = ((orig_w as f32 * scale).round() as u32).max(1);
            let th = ((orig_h as f32 * scale).round() as u32).max(1);
            image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle)
        } else {
            rgba
        };
        let thumb_png = encode_png(&thumb).map_err(|error| image_error(path, error))?;
        let (crop_applicable, baseline, crop) = match CropRect::from_values(&request.initial) {
            Some(initial) => {
                let base = clamp_crop(initial, orig_w, orig_h)
                    .unwrap_or_else(|| default_crop(orig_w, orig_h));
                (true, Some(base), base)
            }
            None => (false, None, default_crop(orig_w, orig_h)),
        };
        let subtitle = format!(
            "{} · {} · {} × {} px · {}",
            common::file_name(path),
            format_label(format),
            orig_w,
            orig_h,
            human_bytes(file_size),
        );
        let state = Self {
            orig_w,
            orig_h,
            thumb_png,
            crop_applicable,
            crop_mode: false,
            baseline,
            crop,
            ratio: RatioPreset::Free,
            zoom: 1.0,
            pan: (0.0, 0.0),
            drag: None,
            hover_handle: None,
            hover_move: false,
            layout: None,
        };
        Ok((state, subtitle))
    }

    #[cfg(test)]
    pub(crate) fn crop(&self) -> CropRect {
        self.crop
    }

    #[cfg(test)]
    pub(crate) fn crop_mode(&self) -> bool {
        self.crop_mode
    }

    #[cfg(test)]
    pub(crate) fn ratio(&self) -> RatioPreset {
        self.ratio
    }

    #[cfg(test)]
    pub(crate) fn zoom(&self) -> f32 {
        self.zoom
    }

    #[cfg(test)]
    pub(crate) fn layout(&self) -> Option<ImageLayout> {
        self.layout
    }

    #[cfg(test)]
    pub(crate) fn crop_screen_rect(&self) -> Option<Rect> {
        let layout = self.layout?;
        Some(self.crop_screen(&layout))
    }

    pub fn apply_state(&self) -> Option<bool> {
        match self.baseline {
            Some(base) if self.crop_applicable => Some(self.crop != base),
            _ => None,
        }
    }

    pub fn apply(&self) -> Option<PreviewValues> {
        if self.apply_state() == Some(true) {
            Some(self.crop.to_values())
        } else {
            None
        }
    }

    pub fn status(&self) -> (String, bool) {
        if !self.crop_applicable {
            return (
                tr(
                    "preview.image.view_hint_short",
                    "Rueda: zoom · Arrastrar: mover",
                ),
                false,
            );
        }
        if !self.crop_mode {
            return (
                tr(
                    "preview.image.crop_hint",
                    "Pasa a «Recortar» para ajustar el área.",
                ),
                false,
            );
        }
        let ratio = aspect_text(self.crop.w, self.crop.h);
        (
            tr_args(
                "preview.image.crop_status",
                "Recorte {w} × {h} px · Relación {ratio}",
                &[
                    ("w", &self.crop.w.to_string()),
                    ("h", &self.crop.h.to_string()),
                    ("ratio", &ratio),
                ],
            ),
            false,
        )
    }

    fn crop_screen(&self, layout: &ImageLayout) -> Rect {
        Rect::new(
            layout.origin.0 + self.crop.x as f32 * layout.scale,
            layout.origin.1 + self.crop.y as f32 * layout.scale,
            self.crop.w as f32 * layout.scale,
            self.crop.h as f32 * layout.scale,
        )
    }

    fn step_size(&self) -> i64 {
        if self.orig_w.min(self.orig_h) >= 200 {
            10
        } else {
            1
        }
    }

    fn zoom_at(&mut self, factor: f32, pointer: Option<(f32, f32)>) -> bool {
        let target = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (target - self.zoom).abs() < 1e-4 {
            return false;
        }
        let Some(layout) = self.layout else {
            self.zoom = target;
            self.pan = (0.0, 0.0);
            return true;
        };
        let p = match pointer {
            Some((x, y)) if layout.clip.contains(x, y) => (x, y),
            _ => (
                layout.view.x + layout.view.w / 2.0,
                layout.view.y + layout.view.h / 2.0,
            ),
        };
        let old_scale = layout.scale.max(0.0001);
        let img_pt = (
            (p.0 - layout.origin.0) / old_scale,
            (p.1 - layout.origin.1) / old_scale,
        );
        let fit = old_scale / self.zoom.max(0.0001);
        let new_scale = fit * target;
        let view = layout.view;
        let disp = (
            self.orig_w as f32 * new_scale,
            self.orig_h as f32 * new_scale,
        );
        let base = (
            view.x + (view.w - disp.0) / 2.0,
            view.y + (view.h - disp.1) / 2.0,
        );
        let new_origin = (p.0 - img_pt.0 * new_scale, p.1 - img_pt.1 * new_scale);
        let max_x = if disp.0 > view.w {
            (disp.0 - view.w) / 2.0
        } else {
            (view.w - disp.0) / 2.0
        };
        let max_y = if disp.1 > view.h {
            (disp.1 - view.h) / 2.0
        } else {
            (view.h - disp.1) / 2.0
        };
        let px = new_origin.0 - base.0;
        let py = new_origin.1 - base.1;
        self.zoom = target;
        self.pan = (
            if px.is_finite() {
                px.clamp(-max_x, max_x)
            } else {
                0.0
            },
            if py.is_finite() {
                py.clamp(-max_y, max_y)
            } else {
                0.0
            },
        );
        true
    }

    pub fn click(&mut self, id: &'static str, extra: u64, x: f32, y: f32) -> bool {
        match id {
            IMAGE_MODE_VIEW => {
                if !self.crop_mode {
                    return false;
                }
                self.crop_mode = false;
                self.zoom = 1.0;
                self.pan = (0.0, 0.0);
                self.drag = None;
                self.clear_crop_hover();
                true
            }
            IMAGE_MODE_CROP => {
                if !self.crop_applicable || self.crop_mode {
                    return false;
                }
                self.crop_mode = true;
                self.zoom = 1.0;
                self.pan = (0.0, 0.0);
                self.drag = None;
                self.clear_crop_hover();
                true
            }
            IMAGE_ZOOM_IN => self.zoom_at(ZOOM_BUTTON_STEP, None),
            IMAGE_ZOOM_OUT => self.zoom_at(1.0 / ZOOM_BUTTON_STEP, None),
            IMAGE_FIT => {
                let changed = (self.zoom - 1.0).abs() > 1e-4 || self.pan != (0.0, 0.0);
                self.zoom = 1.0;
                self.pan = (0.0, 0.0);
                changed
            }
            IMAGE_RATIO => {
                let Some(preset) = RatioPreset::from_index(extra) else {
                    return false;
                };
                if self.ratio == preset {
                    return false;
                }
                self.ratio = preset;
                if let Some(ratio) = preset.ratio(self.orig_w, self.orig_h) {
                    self.crop = apply_ratio(self.crop, self.orig_w, self.orig_h, ratio);
                }
                true
            }
            IMAGE_STEP => {
                let field = match extra / 2 {
                    0 => CropField::X,
                    1 => CropField::Y,
                    2 => CropField::Width,
                    _ => CropField::Height,
                };
                let step = self.step_size();
                let delta = if extra % 2 == 1 { step } else { -step };
                let ratio = self.ratio.ratio(self.orig_w, self.orig_h);
                let next = step_crop(self.crop, field, delta, self.orig_w, self.orig_h, ratio);
                if next == self.crop {
                    false
                } else {
                    self.crop = next;
                    true
                }
            }
            IMAGE_CENTER => {
                let next = center_crop(self.crop.w, self.crop.h, self.orig_w, self.orig_h);
                if next == self.crop {
                    false
                } else {
                    self.crop = next;
                    true
                }
            }
            IMAGE_RESET => {
                let target = self
                    .baseline
                    .unwrap_or_else(|| default_crop(self.orig_w, self.orig_h));
                let changed = self.crop != target || self.ratio != RatioPreset::Free;
                self.crop = target;
                self.ratio = RatioPreset::Free;
                changed
            }
            IMAGE_VIEWPORT => self.pointer_down(x, y),
            _ => false,
        }
    }

    fn clear_crop_hover(&mut self) -> bool {
        let changed = self.hover_handle.is_some() || self.hover_move;
        self.hover_handle = None;
        self.hover_move = false;
        changed
    }

    /// Actualiza el resaltado de tiradores y del interior del recorte (sin arrastre).
    fn update_crop_hover(&mut self, x: f32, y: f32) -> bool {
        let (handle, moving) = if self.crop_mode
            && let Some(layout) = self.layout
            && layout.clip.contains(x, y)
        {
            let crop_screen = self.crop_screen(&layout);
            if let Some(handle) = hit_handle(crop_screen, x, y) {
                (Some(handle), false)
            } else {
                (None, crop_screen.contains(x, y))
            }
        } else {
            (None, false)
        };
        let changed = self.hover_handle != handle || self.hover_move != moving;
        self.hover_handle = handle;
        self.hover_move = moving;
        changed
    }

    fn pointer_down(&mut self, x: f32, y: f32) -> bool {
        let Some(layout) = self.layout else {
            return false;
        };
        if !layout.clip.contains(x, y) {
            return false;
        }
        if self.crop_mode {
            let crop_screen = self.crop_screen(&layout);
            if let Some(handle) = hit_handle(crop_screen, x, y) {
                self.drag = Some(Drag::Handle {
                    handle,
                    start: self.crop,
                });
                self.hover_handle = Some(handle);
                self.hover_move = false;
                return true;
            }
            if crop_screen.contains(x, y) {
                self.drag = Some(Drag::Move {
                    start: self.crop,
                    start_pointer: screen_to_image(x, y, &layout),
                });
                self.hover_handle = None;
                self.hover_move = true;
                return true;
            }
            self.hover_handle = None;
            self.hover_move = false;
        }
        self.drag = Some(Drag::Pan { last: (x, y) });
        true
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, held: bool) -> bool {
        if !held {
            let ended = self.drag.take().is_some();
            let hovered = if self.crop_mode {
                self.update_crop_hover(x, y)
            } else {
                self.clear_crop_hover()
            };
            return ended || hovered;
        }
        let Some(drag) = self.drag else {
            return false;
        };
        let Some(layout) = self.layout else {
            return false;
        };
        match drag {
            Drag::Pan { last } => {
                let dx = x - last.0;
                let dy = y - last.1;
                self.drag = Some(Drag::Pan { last: (x, y) });
                if dx == 0.0 && dy == 0.0 {
                    return false;
                }
                self.pan = (self.pan.0 + dx, self.pan.1 + dy);
                // Limitar el desplazamiento con la escala actual para que no se dispare.
                let disp = (
                    self.orig_w as f32 * layout.scale,
                    self.orig_h as f32 * layout.scale,
                );
                let view = layout.view;
                let max_x = if disp.0 > view.w {
                    (disp.0 - view.w) / 2.0
                } else {
                    (view.w - disp.0) / 2.0
                };
                let max_y = if disp.1 > view.h {
                    (disp.1 - view.h) / 2.0
                } else {
                    (view.h - disp.1) / 2.0
                };
                self.pan = (
                    if self.pan.0.is_finite() {
                        self.pan.0.clamp(-max_x, max_x)
                    } else {
                        0.0
                    },
                    if self.pan.1.is_finite() {
                        self.pan.1.clamp(-max_y, max_y)
                    } else {
                        0.0
                    },
                );
                true
            }
            Drag::Move {
                start,
                start_pointer,
            } => {
                let (ix, iy) = screen_to_image(x, y, &layout);
                let dx = (ix - start_pointer.0).round() as i64;
                let dy = (iy - start_pointer.1).round() as i64;
                let next = move_crop(start, dx, dy, self.orig_w, self.orig_h);
                if next == self.crop {
                    false
                } else {
                    self.crop = next;
                    true
                }
            }
            Drag::Handle { handle, start } => {
                let (ix, iy) = screen_to_image(x, y, &layout);
                let ratio = self.ratio.ratio(self.orig_w, self.orig_h);
                let next = resize_crop(start, handle, (ix, iy), self.orig_w, self.orig_h, ratio);
                if next == self.crop {
                    false
                } else {
                    self.crop = next;
                    true
                }
            }
        }
    }

    pub fn end_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub fn wheel(&mut self, delta: i32, pointer: (f32, f32)) -> bool {
        if delta == 0 {
            return false;
        }
        let notches = (delta as f32 / 120.0).clamp(-6.0, 6.0);
        let factor = 1.2_f32.powf(notches);
        self.zoom_at(factor, Some(pointer))
    }

    pub fn key(&mut self, _vk: u32, _shift: bool) -> bool {
        false
    }

    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        body: Rect,
        hover: Option<(&'static str, u64)>,
    ) -> dux_ui::Result<()> {
        let bx = body.x + 16.0;
        let bw = (body.w - 32.0).max(0.0);
        if bw < 120.0 || body.h < 100.0 {
            self.layout = None;
            return Ok(());
        }
        let toolbar = Rect::new(bx, body.y + 12.0, bw, 34.0);
        let mut x = toolbar.x;
        if self.crop_applicable {
            let labels = [
                tr("preview.image.mode.view", "Ver"),
                tr("preview.image.mode.crop", "Recortar"),
            ];
            let seg_w = 168.0_f32.min((bw * 0.35).max(96.0));
            widgets::segmented(
                painter,
                theme,
                IMAGE_MODE_VIEW,
                &[IMAGE_MODE_VIEW, IMAGE_MODE_CROP],
                Rect::new(x, toolbar.y, seg_w, toolbar.h),
                &[labels[0].as_str(), labels[1].as_str()],
                usize::from(self.crop_mode),
            )?;
            x += seg_w + 14.0;
        }
        // Controles de zoom: [−] [porcentaje] [+] [Ajustar]
        let btn = 32.0;
        let pct_w = 58.0;
        let fit_label = tr("preview.image.fit", "Ajustar");
        let fit_w = painter.measure_text(&fit_label, 12.5, 600) + 24.0;
        let info_w = 150.0_f32.min(bw * 0.28);
        let right_limit = (bx + bw - info_w - 10.0).max(bx);
        let zoom_full = btn + 6.0 + pct_w + 6.0 + btn + 8.0 + fit_w;
        let available = (right_limit - x).max(0.0);
        if available >= btn {
            let out_rect = Rect::new(x, toolbar.y + 1.0, btn, 32.0);
            draw_icon_button(
                painter,
                theme,
                IMAGE_ZOOM_OUT,
                0,
                out_rect,
                "\u{E738}",
                hover == Some((IMAGE_ZOOM_OUT, 0)),
            )?;
            x += btn + 6.0;
        }
        if available >= btn + 6.0 + pct_w {
            let pct = format!("{} %", (self.zoom * 100.0).round() as i32);
            painter.text(
                &pct,
                Rect::new(x, toolbar.y, pct_w, toolbar.h),
                TextStyle::new(11.5, 600, theme.text, Align::Center).with_mono(),
            )?;
            x += pct_w + 6.0;
        }
        if available >= btn + 6.0 + pct_w + 6.0 + btn {
            draw_icon_button(
                painter,
                theme,
                IMAGE_ZOOM_IN,
                0,
                Rect::new(x, toolbar.y + 1.0, btn, 32.0),
                "\u{E710}",
                hover == Some((IMAGE_ZOOM_IN, 0)),
            )?;
            x += btn + 8.0;
        }
        if available >= zoom_full {
            draw_button(
                painter,
                theme,
                IMAGE_FIT,
                0,
                Rect::new(x, toolbar.y + 2.0, fit_w, 30.0),
                &fit_label,
                false,
                true,
                hover == Some((IMAGE_FIT, 0)),
            )?;
        }
        let info = format!("{} × {} px", self.orig_w, self.orig_h);
        if info_w > 20.0 && bx + bw - info_w > toolbar.x + 40.0 {
            painter.text(
                &fit_text(painter, &info, info_w, 11.5, 500),
                Rect::new(bx + bw - info_w, toolbar.y, info_w, toolbar.h),
                TextStyle::new(11.5, 500, theme.muted, Align::Right),
            )?;
        }

        let content_y = toolbar.y + toolbar.h + 12.0;
        let content_h = (body.y + body.h - 12.0 - content_y).max(0.0);
        if content_h < 24.0 || bw < 40.0 {
            self.layout = None;
            return Ok(());
        }
        let side_w = if self.crop_mode { SIDE_W.min(bw) } else { 0.0 };
        let view_w = (bw - if self.crop_mode { side_w + 14.0 } else { 0.0 }).max(0.0);
        let viewport = Rect::new(bx, content_y, view_w, content_h);
        let side = self
            .crop_mode
            .then(|| Rect::new(bx + view_w + 14.0, content_y, side_w, content_h));

        self.layout = None;
        if viewport.w > 20.0 && viewport.h > 20.0 {
            painter.rounded_rect(viewport, 14.0, theme.track)?;
            let (layout, zoom, pan) =
                place_image(viewport, self.orig_w, self.orig_h, self.zoom, self.pan);
            self.zoom = zoom;
            self.pan = pan;
            self.layout = Some(layout);
            let clip = Rect::new(
                viewport.x + 1.0,
                viewport.y + 1.0,
                (viewport.w - 2.0).max(0.0),
                (viewport.h - 2.0).max(0.0),
            );
            painter.push_clip(clip);
            let disp = Rect::new(
                layout.origin.0,
                layout.origin.1,
                self.orig_w as f32 * layout.scale,
                self.orig_h as f32 * layout.scale,
            );
            painter.image(disp, 0.0, &self.thumb_png)?;
            if self.crop_mode {
                self.draw_crop_overlay(painter, theme, &layout, clip)?;
            }
            painter.pop_clip();
            painter.region(IMAGE_VIEWPORT, viewport);
        }

        if let Some(side) = side {
            self.draw_side_panel(painter, theme, side, hover)?;
        }
        Ok(())
    }

    fn draw_crop_overlay(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        layout: &ImageLayout,
        clip: Rect,
    ) -> dux_ui::Result<()> {
        let cs = self.crop_screen(layout);
        let scrim = Rgba(8, 9, 12, 132);
        let top_h = (cs.y - clip.y).max(0.0);
        if top_h > 0.0 {
            painter.rounded_rect(Rect::new(clip.x, clip.y, clip.w, top_h), 0.0, scrim)?;
        }
        let bottom_y = cs.y + cs.h;
        let bottom_h = (clip.y + clip.h - bottom_y).max(0.0);
        if bottom_h > 0.0 {
            painter.rounded_rect(Rect::new(clip.x, bottom_y, clip.w, bottom_h), 0.0, scrim)?;
        }
        let mid_y = cs.y.max(clip.y);
        let mid_h = ((cs.y + cs.h).min(clip.y + clip.h) - mid_y).max(0.0);
        if mid_h > 0.0 {
            let left_w = (cs.x - clip.x).max(0.0);
            if left_w > 0.0 {
                painter.rounded_rect(Rect::new(clip.x, mid_y, left_w, mid_h), 0.0, scrim)?;
            }
            let right_x = cs.x + cs.w;
            let right_w = (clip.x + clip.w - right_x).max(0.0);
            if right_w > 0.0 {
                painter.rounded_rect(Rect::new(right_x, mid_y, right_w, mid_h), 0.0, scrim)?;
            }
        }
        // Marco: halo oscuro para contraste + línea de acento y esquinas suaves.
        let radius = 3.0;
        painter.round_rect_stroke(cs, radius, 4.0, Rgba(0, 0, 0, 130))?;
        painter.round_rect_stroke(
            cs,
            radius,
            if self.hover_move { 2.5 } else { 2.0 },
            theme.load,
        )?;
        if cs.w > 60.0 && cs.h > 60.0 {
            let thirds = Rgba(255, 255, 255, 70);
            for i in 1..=2 {
                let fx = cs.x + cs.w * i as f32 / 3.0;
                painter.rounded_rect(Rect::new(fx - 0.5, cs.y, 1.0, cs.h), 0.0, thirds)?;
                let fy = cs.y + cs.h * i as f32 / 3.0;
                painter.rounded_rect(Rect::new(cs.x, fy - 0.5, cs.w, 1.0), 0.0, thirds)?;
            }
        }
        // Tiradores: esquinas cuadradas y bordes en píldora; el activo o bajo el puntero se
        // rellena con el color de acento.
        let active = match self.drag {
            Some(Drag::Handle { handle, .. }) => Some(handle),
            _ => None,
        };
        for (handle, (hx, hy), corner) in handle_positions(cs) {
            let dragging = active == Some(handle);
            let hovered = self.hover_handle == Some(handle) && !dragging;
            let (w, h) = if corner {
                (12.0, 12.0)
            } else {
                match handle {
                    Handle8::N | Handle8::S => (22.0, 6.0),
                    _ => (6.0, 22.0),
                }
            };
            let grow = if hovered { 2.0 } else { 0.0 };
            let rect = Rect::new(
                hx - (w + grow) / 2.0,
                hy - (h + grow) / 2.0,
                w + grow,
                h + grow,
            );
            let rad = if corner { 3.0 } else { 2.5 };
            let halo = Rect::new(rect.x - 1.5, rect.y - 1.5, rect.w + 3.0, rect.h + 3.0);
            painter.rounded_rect(
                halo,
                rad + 1.5,
                Rgba(0, 0, 0, if dragging { 170 } else { 120 }),
            )?;
            let (fill, stroke) = if dragging || hovered {
                (theme.load, theme.load.readable_ink())
            } else {
                (Rgba(255, 255, 255, 246), theme.load)
            };
            painter.rounded_rect(rect, rad, fill)?;
            painter.round_rect_stroke(rect, rad, 1.5, stroke)?;
        }
        // Etiqueta flotante con el tamaño resultante (se actualiza al arrastrar).
        let max_w = (clip.w - 12.0).max(40.0);
        let label = fit_text(
            painter,
            &format!("{} × {} px", self.crop.w, self.crop.h),
            max_w - 16.0,
            11.0,
            700,
        );
        let pill_w = (painter.measure_text(&label, 11.0, 700) + 16.0).clamp(28.0, max_w);
        let above = cs.y - 26.0 >= clip.y + 2.0;
        let pill_y = if above {
            cs.y - 26.0
        } else {
            (cs.y + 4.0).clamp(clip.y + 2.0, (clip.y + clip.h - 22.0).max(clip.y + 2.0))
        };
        let pill_x = cs.x.clamp(
            clip.x + 4.0,
            (clip.x + clip.w - pill_w - 4.0).max(clip.x + 4.0),
        );
        let pill = Rect::new(pill_x, pill_y, pill_w, 20.0);
        let halo = if theme.is_light {
            Rgba(255, 255, 255, 190)
        } else {
            Rgba(0, 0, 0, 145)
        };
        painter.rounded_rect(
            Rect::new(pill.x - 1.0, pill.y - 1.0, pill.w + 2.0, pill.h + 2.0),
            11.0,
            halo,
        )?;
        painter.rounded_rect(pill, 10.0, theme.accent)?;
        painter.text(
            &label,
            pill,
            TextStyle::new(11.0, 700, theme.on_accent, Align::Center),
        )?;
        Ok(())
    }

    fn draw_side_panel(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        side: Rect,
        hover: Option<(&'static str, u64)>,
    ) -> dux_ui::Result<()> {
        if side.w < 8.0 || side.h < 8.0 {
            return Ok(());
        }
        painter.push_clip(side);
        let sx = side.x;
        let sw = side.w;
        let compact = side.h < 400.0;
        let mut y = side.y;
        let section_gap = if compact { 4.0 } else { 8.0 };
        painter.text(
            &tr("preview.image.crop_title", "Recorte").to_uppercase(),
            Rect::new(sx, y, sw, 14.0),
            TextStyle::new(10.5, 700, theme.muted, Align::Left),
        )?;
        y += 14.0 + section_gap;
        painter.text(
            &tr("preview.image.aspect", "Relación").to_uppercase(),
            Rect::new(sx, y, sw, 12.0),
            TextStyle::new(10.5, 700, theme.muted, Align::Left),
        )?;
        y += 12.0 + if compact { 2.0 } else { 6.0 };
        let gap = 6.0;
        let chip_w = ((sw - gap * 2.0) / 3.0).max(20.0);
        let chip_h = if compact { 24.0 } else { 28.0 };
        for (index, preset) in RatioPreset::ALL.iter().enumerate() {
            let row = index / 3;
            let col = index % 3;
            let rect = Rect::new(
                sx + col as f32 * (chip_w + gap),
                y + row as f32 * (chip_h + 4.0),
                chip_w,
                chip_h,
            );
            draw_chip(
                painter,
                theme,
                IMAGE_RATIO,
                preset.index(),
                rect,
                &preset.label(),
                self.ratio == *preset,
                hover == Some((IMAGE_RATIO, preset.index())),
            )?;
        }
        y += chip_h * 2.0 + 4.0 + section_gap;
        painter.text(
            &tr("preview.image.measures", "Medidas").to_uppercase(),
            Rect::new(sx, y, sw, 12.0),
            TextStyle::new(10.5, 700, theme.muted, Align::Left),
        )?;
        y += 12.0 + if compact { 2.0 } else { 6.0 };
        let fields = [
            (CropField::X, tr("preview.image.x", "X"), self.crop.x),
            (CropField::Y, tr("preview.image.y", "Y"), self.crop.y),
            (
                CropField::Width,
                tr("preview.image.width", "Ancho"),
                self.crop.w,
            ),
            (
                CropField::Height,
                tr("preview.image.height", "Alto"),
                self.crop.h,
            ),
        ];
        // Botones ± de 28×28 (24×24 en modo compacto), a 8 DIP o más del campo numérico.
        let step_btn = if compact { 24.0 } else { 28.0 };
        let row_h = if compact { 26.0 } else { 34.0 };
        let gap_btn = 6.0;
        let gap_field = 8.0;
        for (index, (field, label, value)) in fields.iter().enumerate() {
            let ry = y + index as f32 * row_h;
            let btn_y = ry + (row_h - step_btn) / 2.0;
            painter.text(
                label,
                Rect::new(sx, ry, 44.0, row_h),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
            let plus = Rect::new(sx + sw - step_btn, btn_y, step_btn, step_btn);
            let minus = Rect::new(plus.x - gap_btn - step_btn, btn_y, step_btn, step_btn);
            let value_rect = Rect::new(
                sx + 44.0,
                btn_y,
                (minus.x - gap_field - (sx + 44.0)).max(0.0),
                step_btn,
            );
            if value_rect.w > 10.0 {
                painter.rounded_rect(value_rect, 8.0, theme.track)?;
                painter.text(
                    &value.to_string(),
                    value_rect,
                    TextStyle::new(12.5, 600, theme.text, Align::Center).with_mono(),
                )?;
            }
            let base = field.index() * 2;
            draw_icon_button(
                painter,
                theme,
                IMAGE_STEP,
                base,
                minus,
                "\u{E738}",
                hover == Some((IMAGE_STEP, base)),
            )?;
            draw_icon_button(
                painter,
                theme,
                IMAGE_STEP,
                base + 1,
                plus,
                "\u{E710}",
                hover == Some((IMAGE_STEP, base + 1)),
            )?;
        }
        y += row_h * 4.0 + if compact { 2.0 } else { 8.0 };
        let half_w = ((sw - 8.0) / 2.0).max(20.0);
        let action_h = if compact { 26.0 } else { 32.0 };
        let center_label = tr("preview.image.center", "Centrar");
        let reset_label = tr("preview.image.reset", "Restablecer");
        draw_button(
            painter,
            theme,
            IMAGE_CENTER,
            0,
            Rect::new(sx, y, half_w, action_h),
            &center_label,
            false,
            true,
            hover == Some((IMAGE_CENTER, 0)),
        )?;
        draw_button(
            painter,
            theme,
            IMAGE_RESET,
            0,
            Rect::new(sx + half_w + 8.0, y, half_w, action_h),
            &reset_label,
            false,
            true,
            hover == Some((IMAGE_RESET, 0)),
        )?;
        y += action_h + if compact { 4.0 } else { 10.0 };
        painter.text(
            &tr("preview.image.result", "Resultado").to_uppercase(),
            Rect::new(sx, y, sw, 12.0),
            TextStyle::new(10.5, 700, theme.muted, Align::Left),
        )?;
        y += 12.0 + if compact { 0.0 } else { 4.0 };
        let dims_size = if compact { 15.0 } else { 17.0 };
        let dims_h = if compact { 20.0 } else { 26.0 };
        painter.text(
            &format!("{} × {} px", self.crop.w, self.crop.h),
            Rect::new(sx, y, sw, dims_h),
            TextStyle::new(dims_size, 700, theme.text, Align::Left),
        )?;
        y += dims_h;
        let ratio_text = tr_args(
            "preview.image.ratio_value",
            "Relación {ratio}",
            &[("ratio", &aspect_text(self.crop.w, self.crop.h))],
        );
        painter.text(
            &ratio_text,
            Rect::new(sx, y, sw, 16.0),
            TextStyle::new(11.5, 500, theme.muted, Align::Left),
        )?;
        y += 16.0;
        if y + 14.0 <= side.y + side.h + 0.5 {
            let origin_text = tr_args(
                "preview.image.origin",
                "Origen ({x}, {y})",
                &[
                    ("x", &self.crop.x.to_string()),
                    ("y", &self.crop.y.to_string()),
                ],
            );
            painter.text(
                &fit_text(painter, &origin_text, sw, 11.5, 500),
                Rect::new(sx, y, sw, 14.0),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
        }
        painter.pop_clip();
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_chip(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    extra: u64,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
) -> dux_ui::Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let (fill, color, weight) = if selected {
        (theme.accent, theme.on_accent, 600)
    } else if hovered {
        (theme.glass_hover, theme.text, 500)
    } else {
        (theme.glass_strong, theme.text, 500)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !selected {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
    let text = fit_text(painter, label, rect.w - 10.0, 11.5, weight);
    painter.text(
        &text,
        rect,
        TextStyle::new(11.5, weight, color, Align::Center),
    )?;
    painter.region_with(id, rect, extra);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/image_tests.rs"]
mod tests;

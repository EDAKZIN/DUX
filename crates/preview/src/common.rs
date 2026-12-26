//! Utilidades compartidas por los modos de vista previa: textos, formatos y controles.

use std::path::Path;

use dux_core::i18n;
use dux_ui::Theme;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};

/// Margen horizontal de la ventana.
pub const PAD_X: f32 = 16.0;
/// Alto de la cabecera.
pub const HEADER_H: f32 = 64.0;
/// Alto del pie con las acciones.
pub const FOOTER_H: f32 = 64.0;
/// Radio de la tarjeta principal.
pub const CARD_RADIUS: f32 = 16.0;

/// Traduce `key`; si aún no está en los locales, usa el texto de respaldo en español.
pub fn tr(key: &str, fallback: &str) -> String {
    let value = i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Como [`tr`], sustituyendo marcadores `{nombre}` de la plantilla por los valores dados.
pub fn tr_args(key: &str, fallback: &str, args: &[(&str, &str)]) -> String {
    let mut text = tr(key, fallback);
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Deja el detalle técnico de un error en el log; al usuario solo se le muestra un aviso corto.
pub fn log_detail(context: &str, detail: &str) {
    dux_core::logging::warn(&format!("vista previa: {context}: {detail}"));
}

/// Nombre visible de un archivo (o la ruta completa si no tiene nombre).
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Comprueba que la ruta sea un archivo legible y devuelve su tamaño en bytes.
pub fn readable_file_size(path: &Path) -> Result<u64, String> {
    let name = file_name(path);
    let meta = std::fs::metadata(path).map_err(|error| {
        tr_args(
            "preview.error.file_read",
            "No se pudo leer el archivo «{name}»: {detail}",
            &[("name", &name), ("detail", &error.to_string())],
        )
    })?;
    if !meta.is_file() {
        return Err(tr_args(
            "preview.error.not_a_file",
            "La ruta «{name}» no es un archivo.",
            &[("name", &name)],
        ));
    }
    Ok(meta.len())
}

/// Formatea milisegundos como `HH:MM:SS.mmm`.
pub fn format_time_ms(ms: u64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms / 60_000) % 60;
    let seconds = (ms / 1000) % 60;
    let millis = ms % 1000;
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

/// Recorta `text` con puntos suspensivos si supera `max_width` según `measure_text`.
pub fn fit_text(
    painter: &Painter<'_>,
    text: &str,
    max_width: f32,
    size: f32,
    weight: u16,
) -> String {
    if max_width <= 0.0 || !max_width.is_finite() {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    if painter.measure_text("…", size, weight) > max_width {
        return String::new();
    }
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text(&candidate, size, weight) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut result: String = chars[..lo].iter().collect();
    result.push('…');
    result
}

/// Tarjeta principal de la ventana: relleno `card`, radio 16 y borde de 1 DIP.
pub fn draw_card(painter: &mut Painter<'_>, theme: &Theme, rect: Rect) -> dux_ui::Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = CARD_RADIUS.min(rect.w / 2.0).min(rect.h / 2.0);
    painter.rounded_rect(rect, radius, theme.card)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)
}

/// Botón pill. Si está deshabilitado no registra región y se pinta atenuado.
#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    extra: u64,
    rect: Rect,
    label: &str,
    primary: bool,
    enabled: bool,
    hovered: bool,
) -> dux_ui::Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    if !enabled {
        painter.rounded_rect(rect, radius, theme.glass)?;
        painter.text(
            label,
            rect,
            TextStyle::new(12.5, 600, theme.muted_faint, Align::Center),
        )?;
        return Ok(());
    }
    let (fill, color) = if primary {
        (theme.accent, theme.on_accent)
    } else if hovered {
        (theme.glass_hover, theme.text)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !primary {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
    painter.text(label, rect, TextStyle::new(12.5, 600, color, Align::Center))?;
    painter.region_with(id, rect, extra);
    Ok(())
}

/// Botón pill con un glifo a la izquierda de la etiqueta (p. ej. Reproducir/Detener).
#[allow(clippy::too_many_arguments)]
pub fn draw_button_icon(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    extra: u64,
    rect: Rect,
    glyph: &str,
    label: &str,
    primary: bool,
    enabled: bool,
    hovered: bool,
) -> dux_ui::Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = rect.h / 2.0;
    let icon_size = 13.0;
    let gap = 6.0;
    let text_w = painter.measure_text(label, 12.5, 600);
    let start = rect.x + ((rect.w - icon_size - gap - text_w) / 2.0).max(6.0);
    let icon_rect = Rect::new(start, rect.y, icon_size, rect.h);
    let label_rect = Rect::new(start + icon_size + gap, rect.y, text_w + 4.0, rect.h);
    if !enabled {
        painter.rounded_rect(rect, radius, theme.glass)?;
        painter.icon(
            glyph,
            icon_rect,
            icon_size,
            theme.muted_faint,
            Align::Center,
        )?;
        painter.text(
            label,
            label_rect,
            TextStyle::new(12.5, 600, theme.muted_faint, Align::Left),
        )?;
        return Ok(());
    }
    let (fill, color) = if primary {
        (theme.accent, theme.on_accent)
    } else if hovered {
        (theme.glass_hover, theme.text)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !primary {
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
    painter.icon(glyph, icon_rect, icon_size, color, Align::Center)?;
    painter.text(
        label,
        label_rect,
        TextStyle::new(12.5, 600, color, Align::Left),
    )?;
    painter.region_with(id, rect, extra);
    Ok(())
}

/// Botón cuadrado redondeado con un glifo de icono; registra su región con `extra`.
#[allow(clippy::too_many_arguments)]
pub fn draw_icon_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    extra: u64,
    rect: Rect,
    glyph: &str,
    hovered: bool,
) -> dux_ui::Result<()> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    let radius = (rect.h * 0.3).clamp(4.0, 9.0);
    let fill = if hovered {
        theme.glass_hover
    } else {
        theme.glass_strong
    };
    painter.rounded_rect(rect, radius, fill)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    let size = (rect.h * 0.42).clamp(10.0, 15.0);
    painter.icon(glyph, rect, size, theme.text, Align::Center)?;
    painter.region_with(id, rect, extra);
    Ok(())
}

/// Barra de desplazamiento vertical fina en la franja `area` (8 DIP de ancho).
pub fn draw_scrollbar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    area: Rect,
    scroll: f32,
    max_scroll: f32,
    content_h: f32,
) -> dux_ui::Result<()> {
    if max_scroll <= 0.0 || area.h <= 8.0 || content_h <= 0.0 || !scroll.is_finite() {
        return Ok(());
    }
    let track_x = area.x + (area.w - 4.0) / 2.0;
    painter.rounded_rect(
        Rect::new(track_x, area.y, 4.0, area.h),
        2.0,
        theme.glass_strong,
    )?;
    let thumb_h = (area.h * area.h / content_h).clamp(24.0, area.h);
    let travel = (area.h - thumb_h).max(0.0);
    let thumb_y = area.y + travel * (scroll / max_scroll).clamp(0.0, 1.0);
    painter.rounded_rect(
        Rect::new(track_x, thumb_y, 4.0, thumb_h),
        2.0,
        theme.muted_faint,
    )?;
    Ok(())
}

/// Estado físico del botón izquierdo del ratón (el `MouseMove` de `Panel` no lo incluye).
pub fn left_button_down() -> bool {
    // `GetAsyncKeyState` devuelve el bit alto activo mientras la tecla está pulsada.
    (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0
}

#[cfg(test)]
#[path = "../tests/unit/common_tests.rs"]
mod tests;

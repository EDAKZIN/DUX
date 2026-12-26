//! Superposición de presentación tipo Afterburner: píldora translúcida horizontal con los
//! valores visibles en una línea y los colores del tema activo (oscura o clara). Se dibuja
//! desde (0, 0) y devuelve el ancho usado.

use dux_contracts::metrics::{MetricKind, MetricSample};
use dux_ui::Result;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::theme::{Rgba, Theme};

use crate::palette::metric_color;
use crate::{
    OVERLAY_OPACITY_DEFAULT, OVERLAY_OPACITY_MAX, OVERLAY_OPACITY_MIN, PerformanceSettings,
    default_unit, format_mb_per_s, trim_number,
};

/// Alto fijo de cada fila de la píldora en DIPs.
pub const OVERLAY_HEIGHT: f32 = 34.0;
/// Ancho máximo de una fila de la píldora en DIPs; si las métricas no caben, el HUD se
/// reparte en filas adicionales apiladas.
pub const OVERLAY_MAX_WIDTH: f32 = 980.0;
/// Separación vertical entre filas de la píldora cuando hay más de una.
pub const OVERLAY_ROW_GAP: f32 = 4.0;
/// Relleno lateral de la píldora.
pub const OVERLAY_PAD_X: f32 = 14.0;
/// Separación a cada lado del separador vertical entre métricas.
const SEP_GAP: f32 = 8.0;
/// Ancho mínimo estimado cuando no hay campos que mostrar ("Sin datos").
const NODATA_ESTIMATE: f32 = 76.0;

const LABEL_SIZE: f32 = 10.0;
const LABEL_WEIGHT: u16 = 700;
const VALUE_SIZE: f32 = 12.5;
const VALUE_WEIGHT: u16 = 600;
/// Unidades a 11 DIP: `%`, `°C`, `W` o `MB/s` se leen sin esfuerzo junto al valor (12,5).
const UNIT_SIZE: f32 = 11.0;
const UNIT_WEIGHT: u16 = 600;

/// Paleta del HUD para un tema: fondo, bordes, textos y tinte de las etiquetas por métrica.
struct OverlayPalette {
    /// Fondo de la píldora con la opacidad interna al 88 % (valor por defecto).
    pill_bg: Rgba,
    /// Borde interior de 1 DIP.
    border: Rgba,
    /// Separadores verticales entre métricas.
    sep: Rgba,
    /// Valor principal.
    value: Rgba,
    /// Unidades (atenuadas respecto al valor).
    unit: Rgba,
    /// Texto de "Sin datos".
    nodata: Rgba,
    /// Etiqueta neutra opcional (interruptor "Etiquetas blancas").
    label_white: Rgba,
    /// Alfa de la etiqueta de color de cada métrica.
    label_alpha: u8,
    /// Porcentaje (0..=100) que oscurece el color de la métrica para la etiqueta.
    label_ink: u8,
    /// Sombra/contorno del texto cuando la píldora no pinta fondo.
    text_shadow: Rgba,
    /// Verdadero en tema claro: usa las variantes claras de la paleta de métricas.
    is_light: bool,
}

/// HUD oscuro (aspecto clásico): píldora negra translúcida con valores claros.
const DARK_PALETTE: OverlayPalette = OverlayPalette {
    pill_bg: Rgba(10, 10, 12, 224),
    border: Rgba(255, 255, 255, 26),
    sep: Rgba(255, 255, 255, 31),
    value: Rgba(245, 246, 248, 255),
    unit: Rgba(255, 255, 255, 140),
    nodata: Rgba(255, 255, 255, 140),
    label_white: Rgba(245, 246, 248, 230),
    label_alpha: 190,
    label_ink: 100,
    text_shadow: Rgba(0, 0, 0, 150),
    is_light: false,
};

/// HUD claro: píldora clara translúcida con tinta oscura y etiquetas por métrica legibles.
const LIGHT_PALETTE: OverlayPalette = OverlayPalette {
    pill_bg: Rgba(250, 250, 252, 236),
    border: Rgba(0, 0, 0, 34),
    sep: Rgba(0, 0, 0, 40),
    value: Rgba(20, 20, 25, 255),
    unit: Rgba(84, 90, 102, 255),
    nodata: Rgba(84, 90, 102, 255),
    label_white: Rgba(20, 20, 25, 235),
    label_alpha: 255,
    label_ink: 64,
    text_shadow: Rgba(255, 255, 255, 170),
    is_light: true,
};

/// Paleta del HUD según el tema activo.
fn overlay_palette(theme: &Theme) -> &'static OverlayPalette {
    if theme.is_light {
        &LIGHT_PALETTE
    } else {
        &DARK_PALETTE
    }
}

/// Campo visible de la píldora: `(etiqueta, color, valor, unidad)`.
pub type OverlayField = (&'static str, Rgba, String, &'static str);

fn tr(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Etiqueta corta de la superposición para cada métrica.
pub fn overlay_label(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::CpuUsage
        | MetricKind::CpuTemperature
        | MetricKind::CpuPower
        | MetricKind::CpuFrequency => "CPU",
        MetricKind::GpuUsage | MetricKind::GpuTemperature | MetricKind::GpuPower => "GPU",
        MetricKind::GpuFan => "FAN",
        MetricKind::GpuClock => "GPUCLK",
        MetricKind::Fps => "FPS",
        MetricKind::RamUsage => "RAM",
        MetricKind::VramUsage => "VRAM",
        MetricKind::SwapUsage => "SWAP",
        MetricKind::DiskUsage => "DISK",
        MetricKind::DiskRead => "DISKR",
        MetricKind::DiskWrite => "DISKW",
        MetricKind::NetDown => "NET↓",
        MetricKind::NetUp => "NET↑",
        MetricKind::Ping => "PING",
        MetricKind::ProcessCount => "PROC",
        MetricKind::Battery => "BAT",
        MetricKind::Uptime => "UPTIME",
    }
}

/// Separa valor y unidad para pintarlos con estilos distintos. Los FPS, los procesos y el
/// uptime no llevan unidad; la frecuencia va en MHz, el ping en ms y la red y el disco en MB/s.
fn short_value(kind: MetricKind, value: f32, unit: &'static str) -> (String, &'static str) {
    if kind == MetricKind::Uptime {
        return (crate::format_uptime_short(value), "");
    }
    match unit {
        "FPS" | "fps" => (format!("{:.0}", value.max(0.0)), ""),
        "ms" => {
            if value < 1.0 {
                ("<1".to_string(), "ms")
            } else {
                (format!("{:.0}", value), "ms")
            }
        }
        "MHz" => (format!("{:.0}", value.max(0.0)), "MHz"),
        "MB/s" => (format_mb_per_s(value), "MB/s"),
        "" => (format!("{:.0}", value.max(0.0)), ""),
        "%" | "°C" | "W" | "GB" | "MB" => (trim_number(value, 1), unit),
        other => (trim_number(value, 1), other),
    }
}

/// Alfa (0..255) del fondo de la píldora para un porcentaje de opacidad interna, acotado a
/// 0..=100. Es creciente: 0 (transparencia 100 %) → 0 (sin fondo), 12 → 31, 50 → 128,
/// 88 → 224 y 100 (transparencia 0 %) → 255 (negro sólido).
pub fn overlay_bg_alpha(opacity: u8) -> u8 {
    let percent = opacity.clamp(OVERLAY_OPACITY_MIN, OVERLAY_OPACITY_MAX) as f32;
    (percent * 255.0 / 100.0).round().clamp(0.0, 255.0) as u8
}

/// Verdadero si con esa opacidad interna se pinta fondo/borde en la píldora. Con
/// transparencia 100 % (opacidad 0) no se pinta cápsula: solo etiquetas y valores.
pub fn draws_pill_background(opacity: u8) -> bool {
    overlay_bg_alpha(opacity) > 0
}

/// Alfa de un trazo base atenuado en proporción a la opacidad respecto al 88 % por defecto.
/// También creciente: a más opacidad, borde y separador más visibles (sin pasar de 255);
/// con opacidad 0 ambos quedan en 0.
fn scaled_alpha(base: u8, opacity: u8) -> u8 {
    let percent = opacity.clamp(OVERLAY_OPACITY_MIN, OVERLAY_OPACITY_MAX) as f32;
    ((base as f32) * percent / OVERLAY_OPACITY_DEFAULT as f32)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// Color de la etiqueta de una métrica: en oscuro el color base atenuado; en claro la
/// variante clara oscurecida al 64 % (varias variantes claras de `palette` están pensadas
/// para rellenos y no llegan a 3:1 como texto sobre fondos casi blancos).
fn label_color(kind: MetricKind, palette: &OverlayPalette) -> Rgba {
    let base = metric_color(kind, palette.is_light);
    let scale =
        |channel: u8| -> u8 { (channel as u16 * palette.label_ink as u16 / 100).min(255) as u8 };
    Rgba(
        scale(base.0),
        scale(base.1),
        scale(base.2),
        palette.label_alpha,
    )
}

/// Campos visibles de la píldora en el orden de `overlay_visible` con la paleta indicada:
/// solo métricas visibles en el panel y activas en la superposición, con valor finito. Las
/// ausentes se omiten. Lógica pura.
fn overlay_fields_with(
    samples: &[MetricSample],
    settings: &PerformanceSettings,
    palette: &OverlayPalette,
) -> Vec<OverlayField> {
    let mut fields = Vec::new();
    for (position, &kind) in settings.overlay_visible.iter().enumerate() {
        // Una lista construida a mano podría traer duplicados: manda la primera aparición.
        if settings.overlay_visible[..position].contains(&kind) {
            continue;
        }
        if !settings.is_visible(kind) || !settings.is_overlay_visible(kind) {
            continue;
        }
        let Some(sample) = samples.iter().find(|sample| sample.kind == kind) else {
            continue;
        };
        let Some(value) = sample.value.filter(|value| value.is_finite()) else {
            continue;
        };
        let unit = if sample.unit.is_empty() {
            default_unit(kind)
        } else {
            sample.unit
        };
        let (value_text, unit_text) = short_value(kind, value, unit);
        let color = if settings.overlay_labels_white {
            palette.label_white
        } else {
            label_color(kind, palette)
        };
        fields.push((overlay_label(kind), color, value_text, unit_text));
    }
    fields
}

/// Campos visibles de la píldora en el orden de `overlay_visible` usando la paleta oscura.
/// Es la base de medidas y de la vista previa de orden; [`draw_overlay`] aplica la paleta
/// del tema activo con [`overlay_fields_with`].
pub fn overlay_fields(
    samples: &[MetricSample],
    settings: &PerformanceSettings,
) -> Vec<OverlayField> {
    overlay_fields_with(samples, settings, &DARK_PALETTE)
}

/// Ancho aproximado por carácter de las etiquetas (10 DIP, negrita) según la fuente real.
fn label_char_width(c: char) -> f32 {
    match c {
        'C' => 6.9,
        'P' => 6.4,
        'U' => 7.0,
        'G' => 7.4,
        'F' => 5.6,
        'S' => 5.7,
        'R' => 7.1,
        'A' => 6.8,
        'M' => 9.6,
        'V' => 6.6,
        'W' => 9.8,
        'D' => 7.1,
        'I' => 2.9,
        'K' => 6.6,
        'N' => 7.4,
        'E' => 6.0,
        'T' => 6.1,
        'B' => 6.6,
        'O' => 7.4,
        'H' => 7.3,
        'L' => 5.2,
        '↓' | '↑' => 5.0,
        ' ' => 3.0,
        _ => 6.6,
    }
}

/// Ancho aproximado por carácter de los valores (12,5 DIP, seminegrita): dígitos, signos,
/// decimales y el formato compacto del uptime (`3h20m`).
fn value_char_width(c: char) -> f32 {
    match c {
        '1' => 5.2,
        '.' | ',' => 3.5,
        'm' => 11.8,
        'h' => 6.5,
        'd' => 6.7,
        'M' => 9.6,
        'B' => 7.0,
        '/' => 4.4,
        's' => 5.1,
        '<' => 5.6,
        'W' => 9.8,
        _ => 6.8,
    }
}

/// Ancho aproximado por carácter de las unidades (11 DIP, seminegrita): `%`, `°C`, `W`, `MHz`,
/// `MB/s` y `ms`. Son las medidas a 10 DIP (~10 % más estrechas) escaladas al 110 %.
fn unit_char_width(c: char) -> f32 {
    match c {
        '%' => 9.24,
        '°' => 3.96,
        'C' => 7.04,
        'W' => 10.34,
        'M' => 10.12,
        'H' => 7.48,
        'z' => 5.28,
        'B' => 7.15,
        '/' => 4.62,
        's' => 5.28,
        'm' => 10.12,
        _ => 6.6,
    }
}

/// Ancho estimado ceñido de un campo (etiqueta + separación + valor + unidad) para dimensionar
/// la ventana del HUD; el dibujo real usa la medida de la fuente.
fn field_estimated_width(field: &OverlayField) -> f32 {
    let (label, _, value, unit) = field;
    let mut width: f32 = label.chars().map(label_char_width).sum();
    width += 4.0;
    width += value.chars().map(value_char_width).sum::<f32>();
    if !unit.is_empty() {
        width += 2.0;
        width += unit.chars().map(unit_char_width).sum::<f32>();
    }
    width
}

/// Ancho estimado de una fila de píldora con holgura (incluye relleno y separadores).
fn estimated_row_width(fields: &[OverlayField], row: &[usize]) -> f32 {
    if row.is_empty() {
        return NODATA_ESTIMATE;
    }
    let mut total =
        OVERLAY_PAD_X * 2.0 + (row.len().saturating_sub(1)) as f32 * (SEP_GAP * 2.0 + 1.0);
    for &index in row {
        if let Some(field) = fields.get(index) {
            total += field_estimated_width(field);
        }
    }
    total
}

/// Ancho estimado de todos los campos en una sola fila (holgura para el último valor).
#[cfg(test)]
fn estimated_width(fields: &[OverlayField]) -> f32 {
    if fields.is_empty() {
        return NODATA_ESTIMATE;
    }
    let mut total =
        OVERLAY_PAD_X * 2.0 + (fields.len().saturating_sub(1)) as f32 * (SEP_GAP * 2.0 + 1.0);
    for field in fields {
        total += field_estimated_width(field);
    }
    total
}

/// Reparte los campos en filas en su orden, sin superar `max_width` según el ancho estimado.
/// Una métrica más ancha que `max_width` ocupa su propia fila (nunca se corta) y sin campos
/// devuelve una fila vacía para la píldora "Sin datos". Lógica pura.
pub fn layout_overlay_rows(fields: &[OverlayField], max_width: f32) -> Vec<Vec<usize>> {
    if fields.is_empty() {
        return vec![Vec::new()];
    }
    let max_width = if max_width.is_finite() && max_width > 0.0 {
        max_width
    } else {
        OVERLAY_MAX_WIDTH
    };
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_w = 0.0_f32;
    for (index, field) in fields.iter().enumerate() {
        let field_w = field_estimated_width(field);
        let single = OVERLAY_PAD_X * 2.0 + field_w;
        let with_next = if current.is_empty() {
            single
        } else {
            current_w + SEP_GAP * 2.0 + 1.0 + field_w
        };
        if !current.is_empty() && with_next > max_width {
            rows.push(std::mem::take(&mut current));
            current_w = single;
        } else {
            current_w = with_next;
        }
        current.push(index);
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

/// Tamaño de la píldora para dimensionar la ventana antes de pintar: ancho máximo estimado
/// de las filas (con holgura) y alto según el número de filas: `filas * 34 + gaps` (una
/// fila mide 34 DIP; dos filas, 72). El reparto usa [`layout_overlay_rows`] con
/// [`OVERLAY_MAX_WIDTH`].
pub fn overlay_size(samples: &[MetricSample], settings: &PerformanceSettings) -> (f32, f32) {
    let fields = overlay_fields(samples, settings);
    let rows = layout_overlay_rows(&fields, OVERLAY_MAX_WIDTH);
    let width = rows
        .iter()
        .map(|row| estimated_row_width(&fields, row))
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let count = rows.len().max(1) as f32;
    let height = count * OVERLAY_HEIGHT + (count - 1.0).max(0.0) * OVERLAY_ROW_GAP;
    (width, height)
}

/// Dibuja `text` centrado verticalmente en `rect`; con `shadow` pinta además un contorno
/// fino del color dado (para cuando la píldora no pinta fondo y el texto va sobre el escritorio).
fn overlay_text(
    painter: &mut Painter<'_>,
    text: &str,
    rect: Rect,
    style: TextStyle,
    shadow: Option<Rgba>,
) -> Result<()> {
    if let Some(shadow_color) = shadow {
        for (dx, dy) in [(-0.9, 0.0), (0.9, 0.0), (0.0, -0.9), (0.0, 0.9)] {
            painter.text(
                text,
                Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h),
                TextStyle::new(style.size, style.weight, shadow_color, style.align),
            )?;
        }
    }
    painter.text(text, rect, style)
}

/// Dibuja la píldora desde (0, 0) con la paleta del tema (`theme.is_light`) y devuelve el
/// ancho real medido de las filas en DIPs. Cada fila es su propia píldora redondeada (fondo,
/// borde y separadores según `overlay_opacity`; etiquetas en su color o neutras según
/// `overlay_labels_white`); las filas se apilan con [`OVERLAY_ROW_GAP`] y los separadores
/// solo van dentro de cada fila. Sin campos dibuja una sola píldora "Sin datos" de alto
/// [`OVERLAY_HEIGHT`]. El ancho se mide con la fuente real (no con la estimación de
/// [`overlay_size`]); la app puede reajustar la ventana al ancho devuelto si la estimación
/// quedara corta.
pub fn draw_overlay(
    painter: &mut Painter<'_>,
    theme: &Theme,
    samples: &[MetricSample],
    settings: &PerformanceSettings,
) -> Result<f32> {
    let palette = overlay_palette(theme);
    let fields = overlay_fields_with(samples, settings, palette);
    let rows = layout_overlay_rows(&fields, OVERLAY_MAX_WIDTH);
    let nodata = tr("performance.overlay.nodata", "Sin datos");
    let opacity = settings.overlay_opacity;
    let bg_alpha = overlay_bg_alpha(opacity);
    let shadow = (!draws_pill_background(opacity)).then_some(palette.text_shadow);
    let radius = OVERLAY_HEIGHT / 2.0;
    let sep_alpha = scaled_alpha(palette.sep.3, opacity);
    let mut max_width = 1.0_f32;

    for (row_index, row) in rows.iter().enumerate() {
        let y = row_index as f32 * (OVERLAY_HEIGHT + OVERLAY_ROW_GAP);
        let width = if fields.is_empty() {
            let total = OVERLAY_PAD_X * 2.0 + painter.measure_text(&nodata, 11.0, 600);
            total.max(1.0)
        } else {
            // Medir el ancho real de esta fila con la fuente real.
            let mut total = OVERLAY_PAD_X * 2.0;
            for (position, &index) in row.iter().enumerate() {
                let Some((label, _, value, unit)) = fields.get(index) else {
                    continue;
                };
                if position > 0 {
                    total += SEP_GAP * 2.0 + 1.0;
                }
                total += painter.measure_text(label, LABEL_SIZE, LABEL_WEIGHT) + 4.0;
                total += painter.measure_text(value, VALUE_SIZE, VALUE_WEIGHT);
                if !unit.is_empty() {
                    total += 2.0 + painter.measure_text(unit, UNIT_SIZE, UNIT_WEIGHT);
                }
            }
            total.max(1.0)
        };
        max_width = max_width.max(width);
        let pill = Rect::new(0.0, y, width, OVERLAY_HEIGHT);
        // Con transparencia total (opacidad 0) no se pinta ni fondo, ni borde, ni separadores.
        if bg_alpha > 0 {
            let border = palette
                .border
                .with_alpha(scaled_alpha(palette.border.3, opacity));
            painter.rounded_rect(pill, radius, border)?;
            let inner = Rect::new(1.0, y + 1.0, (width - 2.0).max(0.0), OVERLAY_HEIGHT - 2.0);
            painter.rounded_rect(inner, radius - 1.0, palette.pill_bg.with_alpha(bg_alpha))?;
        }
        if fields.is_empty() {
            // Sin métricas con dato: una sola píldora con "Sin datos" centrado.
            overlay_text(
                painter,
                &nodata,
                Rect::new(0.0, y, width, OVERLAY_HEIGHT),
                TextStyle::new(11.0, 600, palette.nodata, Align::Center),
                shadow,
            )?;
            continue;
        }
        let mut x = OVERLAY_PAD_X;
        let full_h = OVERLAY_HEIGHT;
        for (position, &index) in row.iter().enumerate() {
            let Some((label, color, value, unit)) = fields.get(index) else {
                continue;
            };
            if position > 0 {
                let sep_x = x + SEP_GAP;
                if sep_alpha > 0 {
                    painter.rounded_rect(
                        Rect::new(sep_x, y + (OVERLAY_HEIGHT - 14.0) / 2.0, 1.0, 14.0),
                        0.5,
                        palette.sep.with_alpha(sep_alpha),
                    )?;
                }
                x = sep_x + 1.0 + SEP_GAP;
            }
            let label_w = painter.measure_text(label, LABEL_SIZE, LABEL_WEIGHT);
            overlay_text(
                painter,
                label,
                Rect::new(x, y, label_w + 2.0, full_h),
                TextStyle::new(LABEL_SIZE, LABEL_WEIGHT, *color, Align::Left),
                shadow,
            )?;
            x += label_w + 4.0;
            let value_w = painter.measure_text(value, VALUE_SIZE, VALUE_WEIGHT);
            overlay_text(
                painter,
                value,
                Rect::new(x, y, value_w + 2.0, full_h),
                TextStyle::new(VALUE_SIZE, VALUE_WEIGHT, palette.value, Align::Left),
                shadow,
            )?;
            x += value_w;
            if !unit.is_empty() {
                x += 2.0;
                let unit_w = painter.measure_text(unit, UNIT_SIZE, UNIT_WEIGHT);
                overlay_text(
                    painter,
                    unit,
                    Rect::new(x, y, unit_w + 2.0, full_h),
                    TextStyle::new(UNIT_SIZE, UNIT_WEIGHT, palette.unit, Align::Left),
                    shadow,
                )?;
                x += unit_w;
            }
        }
    }
    Ok(max_width)
}

#[cfg(test)]
#[path = "../tests/unit/overlay_tests.rs"]
mod tests;

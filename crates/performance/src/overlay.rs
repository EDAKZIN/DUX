//! Superposición de presentación tipo Afterburner: píldora negra horizontal con los
//! valores visibles en una línea. Se dibuja desde (0, 0) y devuelve el ancho usado.

use dux_contracts::metrics::{MetricKind, MetricSample};
use dux_ui::Result;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::theme::{Rgba, Theme};

use crate::palette::metric_color;
use crate::{
    METRIC_ORDER, OVERLAY_OPACITY_DEFAULT, OVERLAY_OPACITY_MAX, OVERLAY_OPACITY_MIN,
    PerformanceSettings, default_unit, format_mb_per_s, trim_number,
};

/// Alto fijo de la píldora en DIPs.
pub const OVERLAY_HEIGHT: f32 = 34.0;
/// Relleno lateral de la píldora.
pub const OVERLAY_PAD_X: f32 = 14.0;
/// Separación a cada lado del separador vertical entre métricas.
const SEP_GAP: f32 = 8.0;
/// Ancho mínimo cuando no hay datos que mostrar.
const NODATA_ESTIMATE: f32 = 96.0;

const LABEL_SIZE: f32 = 10.0;
const LABEL_WEIGHT: u16 = 700;
const VALUE_SIZE: f32 = 12.5;
const VALUE_WEIGHT: u16 = 600;
const UNIT_SIZE: f32 = 10.0;
const UNIT_WEIGHT: u16 = 600;

/// Fondo negro de la píldora (#0A0A0C al 88 %); siempre oscuro, también en tema claro.
const PILL_BG: Rgba = Rgba(10, 10, 12, 224);
/// Borde interior blanco al 10 %.
const PILL_BORDER: Rgba = Rgba(255, 255, 255, 26);
/// Separadores blancos al 12 %.
const PILL_SEP: Rgba = Rgba(255, 255, 255, 31);
/// Valor principal blanco.
const VALUE_COLOR: Rgba = Rgba(245, 246, 248, 255);
/// Unidad en gris claro.
const UNIT_COLOR: Rgba = Rgba(255, 255, 255, 140);
/// Texto de "Sin datos".
const NODATA_COLOR: Rgba = Rgba(255, 255, 255, 140);
/// Alfa de la etiqueta de color de cada métrica.
const LABEL_ALPHA: u8 = 190;
/// Etiqueta blanca opcional: `theme.text` oscuro al 90 % (la píldora siempre es oscura).
const LABEL_WHITE: Rgba = VALUE_COLOR.with_alpha(230);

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

/// Campos visibles de la píldora en orden canónico: solo métricas visibles en el panel y
/// activas en la superposición, con valor finito. Las ausentes se omiten. Lógica pura.
pub fn overlay_fields(
    samples: &[MetricSample],
    settings: &PerformanceSettings,
) -> Vec<OverlayField> {
    let mut fields = Vec::new();
    for kind in METRIC_ORDER {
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
        // El fondo de la píldora siempre es oscuro: paleta oscura y etiqueta blanca opcional.
        let color = if settings.overlay_labels_white {
            LABEL_WHITE
        } else {
            metric_color(kind, false).with_alpha(LABEL_ALPHA)
        };
        fields.push((overlay_label(kind), color, value_text, unit_text));
    }
    fields
}

/// Ancho estimado de los campos visibles con holgura para que no se recorte el último valor.
fn estimated_width(fields: &[OverlayField]) -> f32 {
    if fields.is_empty() {
        return NODATA_ESTIMATE;
    }
    let mut total =
        OVERLAY_PAD_X * 2.0 + (fields.len().saturating_sub(1)) as f32 * (SEP_GAP * 2.0 + 1.0);
    for (label, _, value, unit) in fields {
        total += label.chars().count() as f32 * 7.8 + 4.0;
        total += value.chars().count() as f32 * 7.6;
        if !unit.is_empty() {
            total += 2.0 + unit.chars().count() as f32 * 7.0;
        }
    }
    total
}

/// Tamaño de la píldora para dimensionar la ventana antes de pintar: ancho estimado
/// con holgura según las etiquetas y valores de los campos visibles. El alto es siempre
/// [`OVERLAY_HEIGHT`].
pub fn overlay_size(samples: &[MetricSample], settings: &PerformanceSettings) -> (f32, f32) {
    let fields = overlay_fields(samples, settings);
    (estimated_width(&fields).max(1.0), OVERLAY_HEIGHT)
}

/// Sombra fina de texto (contorno oscuro) para cuando la píldora no pinta fondo: mantiene
/// legibles etiquetas y valores claros sobre fondos claros sin dibujar la cápsula.
const TEXT_SHADOW: Rgba = Rgba(0, 0, 0, 150);

fn overlay_text(
    painter: &mut Painter<'_>,
    text: &str,
    rect: Rect,
    style: TextStyle,
    shadow: bool,
) -> Result<()> {
    if shadow {
        for (dx, dy) in [(-0.9, 0.0), (0.9, 0.0), (0.0, -0.9), (0.0, 0.9)] {
            painter.text(
                text,
                Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h),
                TextStyle::new(style.size, style.weight, TEXT_SHADOW, style.align),
            )?;
        }
    }
    painter.text(text, rect, style)
}

/// Dibuja la píldora desde (0, 0) y devuelve el ancho real medido en DIPs. El fondo, borde y
/// separadores siguen `overlay_opacity` (0 = sin fondo ni líneas, solo textos); las etiquetas
/// usan el color de cada métrica o blanco según `overlay_labels_white`; los valores son siempre
/// blancos.
pub fn draw_overlay(
    painter: &mut Painter<'_>,
    _theme: &Theme,
    samples: &[MetricSample],
    settings: &PerformanceSettings,
) -> Result<f32> {
    let fields = overlay_fields(samples, settings);
    let nodata = tr("performance.overlay.nodata", "Sin datos");
    let opacity = settings.overlay_opacity;
    let bg_alpha = overlay_bg_alpha(opacity);
    let shadow = !draws_pill_background(opacity);

    // Primera pasada: medir el ancho total con la fuente real.
    let mut total = OVERLAY_PAD_X * 2.0;
    if fields.is_empty() {
        total += painter.measure_text(&nodata, 11.0, 600);
    } else {
        for (index, (label, _, value, unit)) in fields.iter().enumerate() {
            if index > 0 {
                total += SEP_GAP * 2.0 + 1.0;
            }
            total += painter.measure_text(label, LABEL_SIZE, LABEL_WEIGHT) + 4.0;
            total += painter.measure_text(value, VALUE_SIZE, VALUE_WEIGHT);
            if !unit.is_empty() {
                total += 2.0 + painter.measure_text(unit, UNIT_SIZE, UNIT_WEIGHT);
            }
        }
    }
    let width = total.max(estimated_width(&fields)).max(1.0);
    let radius = OVERLAY_HEIGHT / 2.0;
    let pill = Rect::new(0.0, 0.0, width, OVERLAY_HEIGHT);
    // Con transparencia total (opacidad 0) no se pinta ni fondo, ni borde, ni separadores.
    if bg_alpha > 0 {
        let border = PILL_BORDER.with_alpha(scaled_alpha(PILL_BORDER.3, opacity));
        painter.rounded_rect(pill, radius, border)?;
        let inner = Rect::new(1.0, 1.0, (width - 2.0).max(0.0), OVERLAY_HEIGHT - 2.0);
        painter.rounded_rect(inner, radius - 1.0, PILL_BG.with_alpha(bg_alpha))?;
    }
    let sep_alpha = scaled_alpha(PILL_SEP.3, opacity);

    if fields.is_empty() {
        // Sin métricas con dato: la píldora queda con "Sin datos" centrado.
        overlay_text(
            painter,
            &nodata,
            Rect::new(0.0, 0.0, width, OVERLAY_HEIGHT),
            TextStyle::new(11.0, 600, NODATA_COLOR, Align::Center),
            shadow,
        )?;
        return Ok(width);
    }

    let mut x = OVERLAY_PAD_X;
    let text_y = 0.0;
    let full_h = OVERLAY_HEIGHT;
    for (index, (label, color, value, unit)) in fields.iter().enumerate() {
        if index > 0 {
            let sep_x = x + SEP_GAP;
            if sep_alpha > 0 {
                painter.rounded_rect(
                    Rect::new(sep_x, (OVERLAY_HEIGHT - 14.0) / 2.0, 1.0, 14.0),
                    0.5,
                    PILL_SEP.with_alpha(sep_alpha),
                )?;
            }
            x = sep_x + 1.0 + SEP_GAP;
        }
        let label_w = painter.measure_text(label, LABEL_SIZE, LABEL_WEIGHT);
        overlay_text(
            painter,
            label,
            Rect::new(x, text_y, label_w + 2.0, full_h),
            TextStyle::new(LABEL_SIZE, LABEL_WEIGHT, *color, Align::Left),
            shadow,
        )?;
        x += label_w + 4.0;
        let value_w = painter.measure_text(value, VALUE_SIZE, VALUE_WEIGHT);
        overlay_text(
            painter,
            value,
            Rect::new(x, text_y, value_w + 2.0, full_h),
            TextStyle::new(VALUE_SIZE, VALUE_WEIGHT, VALUE_COLOR, Align::Left),
            shadow,
        )?;
        x += value_w;
        if !unit.is_empty() {
            x += 2.0;
            let unit_w = painter.measure_text(unit, UNIT_SIZE, UNIT_WEIGHT);
            overlay_text(
                painter,
                unit,
                Rect::new(x, text_y, unit_w + 2.0, full_h),
                TextStyle::new(UNIT_SIZE, UNIT_WEIGHT, UNIT_COLOR, Align::Left),
                shadow,
            )?;
            x += unit_w;
        }
    }
    Ok(width)
}

#[cfg(test)]
#[path = "../tests/unit/overlay_tests.rs"]
mod tests;

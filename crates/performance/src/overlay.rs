//! Superposición de presentación tipo Afterburner: píldora negra horizontal con los
//! valores visibles en una línea. Se dibuja desde (0, 0) y devuelve el ancho usado.

use dux_contracts::metrics::{MetricKind, MetricSample};
use dux_ui::Result;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::theme::{Rgba, Theme};

use crate::palette::metric_color;
use crate::{METRIC_ORDER, PerformanceSettings, default_unit, trim_number};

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
        MetricKind::CpuUsage | MetricKind::CpuTemperature | MetricKind::CpuPower => "CPU",
        MetricKind::GpuUsage | MetricKind::GpuTemperature | MetricKind::GpuPower => "GPU",
        MetricKind::Fps => "FPS",
        MetricKind::RamUsage => "RAM",
        MetricKind::VramUsage => "VRAM",
    }
}

/// Separa valor y unidad para pintarlos con estilos distintos. Los FPS no llevan
/// unidad porque la etiqueta ya los indica.
fn short_value(value: f32, unit: &'static str) -> (String, &'static str) {
    match unit {
        "FPS" | "fps" => (format!("{:.0}", value.max(0.0)), ""),
        "%" | "°C" | "W" | "GB" | "MB" => (trim_number(value, 1), unit),
        other => (trim_number(value, 1), other),
    }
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
        let (value_text, unit_text) = short_value(value, unit);
        // El fondo de la píldora siempre es oscuro: usa la paleta oscura y el alfa de etiqueta.
        fields.push((
            overlay_label(kind),
            metric_color(kind, false).with_alpha(LABEL_ALPHA),
            value_text,
            unit_text,
        ));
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

/// Dibuja la píldora desde (0, 0) y devuelve el ancho real medido en DIPs.
pub fn draw_overlay(
    painter: &mut Painter<'_>,
    _theme: &Theme,
    samples: &[MetricSample],
    settings: &PerformanceSettings,
) -> Result<f32> {
    let fields = overlay_fields(samples, settings);
    let nodata = tr("performance.overlay.nodata", "Sin datos");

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
    painter.rounded_rect(pill, radius, PILL_BORDER)?;
    let inner = Rect::new(1.0, 1.0, (width - 2.0).max(0.0), OVERLAY_HEIGHT - 2.0);
    painter.rounded_rect(inner, radius - 1.0, PILL_BG)?;

    if fields.is_empty() {
        // Sin métricas con dato: la píldora queda con "Sin datos" centrado.
        painter.text(
            &nodata,
            Rect::new(0.0, 0.0, width, OVERLAY_HEIGHT),
            TextStyle::new(11.0, 600, NODATA_COLOR, Align::Center),
        )?;
        return Ok(width);
    }

    let mut x = OVERLAY_PAD_X;
    let text_y = 0.0;
    let full_h = OVERLAY_HEIGHT;
    for (index, (label, color, value, unit)) in fields.iter().enumerate() {
        if index > 0 {
            let sep_x = x + SEP_GAP;
            painter.rounded_rect(
                Rect::new(sep_x, (OVERLAY_HEIGHT - 14.0) / 2.0, 1.0, 14.0),
                0.5,
                PILL_SEP,
            )?;
            x = sep_x + 1.0 + SEP_GAP;
        }
        let label_w = painter.measure_text(label, LABEL_SIZE, LABEL_WEIGHT);
        painter.text(
            label,
            Rect::new(x, text_y, label_w + 2.0, full_h),
            TextStyle::new(LABEL_SIZE, LABEL_WEIGHT, *color, Align::Left),
        )?;
        x += label_w + 4.0;
        let value_w = painter.measure_text(value, VALUE_SIZE, VALUE_WEIGHT);
        painter.text(
            value,
            Rect::new(x, text_y, value_w + 2.0, full_h),
            TextStyle::new(VALUE_SIZE, VALUE_WEIGHT, VALUE_COLOR, Align::Left),
        )?;
        x += value_w;
        if !unit.is_empty() {
            x += 2.0;
            let unit_w = painter.measure_text(unit, UNIT_SIZE, UNIT_WEIGHT);
            painter.text(
                unit,
                Rect::new(x, text_y, unit_w + 2.0, full_h),
                TextStyle::new(UNIT_SIZE, UNIT_WEIGHT, UNIT_COLOR, Align::Left),
            )?;
            x += unit_w;
        }
    }
    Ok(width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_contracts::metrics::MetricKind;

    fn base_samples() -> Vec<MetricSample> {
        vec![
            MetricSample::new(MetricKind::CpuUsage, Some(23.4), "%"),
            MetricSample::new(MetricKind::CpuTemperature, None, "°C"),
            MetricSample::new(MetricKind::CpuPower, None, "W"),
            MetricSample::new(MetricKind::GpuUsage, Some(41.0), "%"),
            MetricSample::new(MetricKind::GpuTemperature, None, "°C"),
            MetricSample::new(MetricKind::GpuPower, None, "W"),
            MetricSample::new(MetricKind::Fps, None, "FPS"),
            MetricSample::new(MetricKind::RamUsage, Some(45.6), "%"),
            MetricSample::new(MetricKind::VramUsage, Some(17.0), "%"),
        ]
    }

    #[test]
    fn campos_visibles_omiten_ausentes_y_respetan_visibilidad() {
        let settings = PerformanceSettings::default();
        let fields = overlay_fields(&base_samples(), &settings);
        let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
        assert_eq!(labels, vec!["CPU", "GPU", "RAM", "VRAM"]);
        assert_eq!(fields[0].2, "23.4");
        assert_eq!(fields[0].3, "%");
        assert_eq!(fields[0].1.3, LABEL_ALPHA);
        assert_eq!(
            fields[0].1,
            metric_color(MetricKind::CpuUsage, false).with_alpha(LABEL_ALPHA)
        );
        assert_eq!(fields[2].2, "45.6");

        let mut solo_ram = settings.clone();
        solo_ram.visible = vec![MetricKind::RamUsage];
        let fields = overlay_fields(&base_samples(), &solo_ram);
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].0, "RAM");

        let mut nada = settings;
        nada.visible.clear();
        assert!(overlay_fields(&base_samples(), &nada).is_empty());

        // Un valor no finito se trata como ausente.
        let samples = vec![MetricSample::new(MetricKind::CpuUsage, Some(f32::NAN), "%")];
        assert!(overlay_fields(&samples, &PerformanceSettings::default()).is_empty());
    }

    #[test]
    fn campos_con_temperatura_potencia_y_fps() {
        let samples = vec![
            MetricSample::new(MetricKind::CpuUsage, Some(23.0), "%"),
            MetricSample::new(MetricKind::CpuTemperature, Some(75.0), "°C"),
            MetricSample::new(MetricKind::CpuPower, Some(41.0), "W"),
            MetricSample::new(MetricKind::GpuUsage, Some(41.0), "%"),
            MetricSample::new(MetricKind::GpuTemperature, Some(58.0), "°C"),
            MetricSample::new(MetricKind::GpuPower, Some(117.0), "W"),
            MetricSample::new(MetricKind::Fps, Some(62.4), "FPS"),
            MetricSample::new(MetricKind::RamUsage, Some(45.0), "%"),
            MetricSample::new(MetricKind::VramUsage, Some(17.0), "%"),
        ];
        let fields = overlay_fields(&samples, &PerformanceSettings::default());
        let rendered: Vec<String> = fields
            .iter()
            .map(|(label, _, value, unit)| {
                if unit.is_empty() {
                    format!("{label} {value}")
                } else {
                    format!("{label} {value}{unit}")
                }
            })
            .collect();
        assert_eq!(
            rendered,
            vec![
                "CPU 23%",
                "CPU 75°C",
                "CPU 41W",
                "GPU 41%",
                "GPU 58°C",
                "GPU 117W",
                "FPS 62",
                "RAM 45%",
                "VRAM 17%",
            ]
        );
    }

    #[test]
    fn overlay_visible_filtra_los_campos() {
        let mut settings = PerformanceSettings::default();
        settings.set_overlay_visible(vec![MetricKind::RamUsage, MetricKind::VramUsage]);
        let fields = overlay_fields(&base_samples(), &settings);
        let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
        assert_eq!(labels, vec!["RAM", "VRAM"]);

        // Lista vacia en la superposicion: no hay campos aunque el panel tenga metricas.
        settings.overlay_visible.clear();
        assert!(overlay_fields(&base_samples(), &settings).is_empty());

        // Tambien exige que la metrica siga visible en el panel.
        let mut settings = PerformanceSettings {
            visible: vec![MetricKind::CpuUsage, MetricKind::GpuUsage],
            ..PerformanceSettings::default()
        };
        settings.set_overlay_visible(vec![MetricKind::GpuUsage, MetricKind::RamUsage]);
        let fields = overlay_fields(&base_samples(), &settings);
        let labels: Vec<&str> = fields.iter().map(|field| field.0).collect();
        assert_eq!(labels, vec!["GPU"]);
    }

    #[test]
    fn tamano_estimado_por_campos() {
        let settings = PerformanceSettings::default();
        let samples = base_samples();
        let campos = overlay_fields(&samples, &settings);
        assert_eq!(campos.len(), 4);
        let (width, height) = overlay_size(&samples, &settings);
        assert_eq!(width, estimated_width(&campos));
        assert!((300.0..=360.0).contains(&width), "ancho {width}");
        assert_eq!(height, OVERLAY_HEIGHT);
        let sin_datos: Vec<MetricSample> = samples
            .iter()
            .map(|sample| MetricSample::new(sample.kind, None, sample.unit))
            .collect();
        let (width, height) = overlay_size(&sin_datos, &settings);
        assert_eq!(width, 96.0);
        assert_eq!(height, 34.0);
    }
}

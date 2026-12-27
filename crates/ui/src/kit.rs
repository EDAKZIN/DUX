//! Kit de componentes de solo pintado para vistas de resultado de DUX.
//!
//! Todos los componentes son funciones sin estado (el scroll, el hover y las regiones de
//! clic los gestiona el panel que los usa) y aceptan un `rect` en DIPs. Los colores salen
//! del tema: superficies monocromas y acento pastel solo para datos y estados.
//! Las funciones de layout puras (`gauge_sweep`, `column_widths`, `column_x`,
//! `line_number_gutter`, `clamp_scroll`, `file_glyph`, `parse_unified_diff`,
//! `diff_stats`, `code_lines`...) se pueden usar sin pintor.

use windows::core::Result;

use crate::painter::{Align, Painter, Rect, TextStyle, arc_point};
use crate::theme::{Rgba, Theme};

/// Ancho reservado a la derecha de las listas y tablas para la barra de scroll.
const SCROLLBAR_GUTTER: f32 = 8.0;
const THUMB_WIDTH: f32 = 4.0;
const THUMB_MIN: f32 = 24.0;

// ---------------------------------------------------------------------------
// Helpers internos de medida, recorte y scroll
// ---------------------------------------------------------------------------

fn measure(painter: &Painter<'_>, text: &str, size: f32, weight: u16, mono: bool) -> f32 {
    if mono {
        painter.measure_text_mono(text, size, weight)
    } else {
        painter.measure_text(text, size, weight)
    }
}

/// Recorta `text` con `…` al final para que quepa en `max_width`.
fn fit_start(
    painter: &Painter<'_>,
    text: &str,
    size: f32,
    weight: u16,
    mono: bool,
    max_width: f32,
) -> String {
    if max_width <= 0.0 || !max_width.is_finite() {
        return String::new();
    }
    if measure(painter, text, size, weight, mono) <= max_width {
        return text.to_string();
    }
    if measure(painter, "…", size, weight, mono) > max_width {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if measure(painter, &candidate, size, weight, mono) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted: String = chars[..low].iter().collect();
    fitted.push('…');
    fitted
}

/// Recorta `text` conservando el final y anteponiendo `…` (rutas y nombres de archivo).
fn fit_end(
    painter: &Painter<'_>,
    text: &str,
    size: f32,
    weight: u16,
    mono: bool,
    max_width: f32,
) -> String {
    if max_width <= 0.0 || !max_width.is_finite() {
        return String::new();
    }
    if measure(painter, text, size, weight, mono) <= max_width {
        return text.to_string();
    }
    if measure(painter, "…", size, weight, mono) > max_width {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate = String::from("…");
        candidate.extend(&chars[chars.len() - mid..]);
        if measure(painter, &candidate, size, weight, mono) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted = String::from("…");
    if low > 0 {
        fitted.extend(&chars[chars.len() - low..]);
    }
    fitted
}

/// Parte `text` en líneas de hasta `max_width`, como mucho `max_lines` (la última se
/// recorta con `…`). Respeta saltos `\n`, parte palabras largas por caracteres y
/// devuelve vacío si el texto no tiene contenido.
fn wrap_text(
    painter: &Painter<'_>,
    text: &str,
    size: f32,
    weight: u16,
    mono: bool,
    max_width: f32,
    max_lines: usize,
) -> Vec<String> {
    if max_lines == 0 || !max_width.is_finite() || max_width <= 0.0 || text.trim().is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            if !current.is_empty() {
                let candidate = format!("{current} {word}");
                if measure(painter, &candidate, size, weight, mono) <= max_width {
                    current = candidate;
                    continue;
                }
                lines.push(std::mem::take(&mut current));
            }
            if measure(painter, word, size, weight, mono) <= max_width {
                current = word.to_string();
            } else {
                let mut chunk = String::new();
                for ch in word.chars() {
                    let mut candidate = chunk.clone();
                    candidate.push(ch);
                    if !chunk.is_empty()
                        && measure(painter, &candidate, size, weight, mono) > max_width
                    {
                        lines.push(std::mem::take(&mut chunk));
                    }
                    chunk.push(ch);
                }
                current = chunk;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            let mut with_ellipsis = std::mem::take(last);
            with_ellipsis.push('…');
            *last = fit_start(painter, &with_ellipsis, size, weight, mono, max_width);
        }
    }
    lines
}

/// Limita `scroll` a `0..=(content_h - viewport_h)`; valores no finitos dan 0.
pub fn clamp_scroll(scroll: f32, content_h: f32, viewport_h: f32) -> f32 {
    if !content_h.is_finite() || !viewport_h.is_finite() || content_h <= 0.0 || viewport_h <= 0.0 {
        return 0.0;
    }
    let max = (content_h - viewport_h).max(0.0);
    if scroll.is_finite() {
        scroll.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Primera y última fila (sin incluir) que tocan un viewport de `viewport_h` con `scroll`.
fn visible_rows_range(scroll: f32, row_h: f32, viewport_h: f32, count: usize) -> (usize, usize) {
    if row_h <= 0.0
        || !row_h.is_finite()
        || viewport_h <= 0.0
        || !viewport_h.is_finite()
        || count == 0
    {
        return (0, 0);
    }
    let scroll = if scroll.is_finite() {
        scroll.max(0.0)
    } else {
        0.0
    };
    let first = ((scroll / row_h).floor() as usize).min(count);
    let last = (((scroll + viewport_h) / row_h).ceil() as usize).min(count);
    (first, last.max(first))
}

/// Barra de scroll fina en el borde derecho de `rect` si `content_h` supera su alto.
/// Los componentes ya reservan `SCROLLBAR_GUTTER` a la derecha; `rect` es el área total.
fn draw_scrollbar(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    content_h: f32,
    scroll: f32,
) -> Result<()> {
    if rect.h <= 0.0 || !content_h.is_finite() || content_h <= rect.h {
        return Ok(());
    }
    let track = rect.h;
    let thumb = (track * track / content_h).clamp(THUMB_MIN.min(track), track);
    let max = content_h - rect.h;
    let position = if max > 0.0 {
        (scroll / max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let y = rect.y + (track - thumb) * position;
    painter.rounded_rect(
        Rect::new(rect.x + rect.w - THUMB_WIDTH - 2.0, y, THUMB_WIDTH, thumb),
        THUMB_WIDTH / 2.0,
        theme.muted.with_alpha(110),
    )
}

// ---------------------------------------------------------------------------
// StatCard
// ---------------------------------------------------------------------------

/// Tarjeta KPI: etiqueta en mayúsculas, valor héroe con unidad opcional y detalle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatCard<'a> {
    /// Etiqueta en mayúsculas sobre el valor (10.5 DIP/600, atenuada).
    pub label: &'a str,
    /// Valor principal (héroe 28 DIP/700; 19-21 DIP/700 en la variante compacta).
    pub value: &'a str,
    /// Unidad opcional a la derecha del valor, alineada a su línea base.
    pub unit: Option<&'a str>,
    /// Detalle opcional bajo el valor (10.5 DIP, atenuado).
    pub detail: Option<&'a str>,
    /// Punto de color opcional delante de la etiqueta.
    pub dot: Option<Rgba>,
    /// Sin fondo ni borde, para incrustar en otra tarjeta.
    pub plain: bool,
    /// Variante compacta para rejillas de 2 a 4 columnas.
    pub compact: bool,
}

impl<'a> StatCard<'a> {
    /// Tarjeta con etiqueta y valor; el resto de campos quedan vacíos.
    pub fn new(label: &'a str, value: &'a str) -> Self {
        Self {
            label,
            value,
            unit: None,
            detail: None,
            dot: None,
            plain: false,
            compact: false,
        }
    }
}

/// Pinta una tarjeta KPI en `rect` (fondo `theme.card`, radio 14 o 12 si es compacta).
/// La etiqueta va arriba en mayúsculas (10.5/600 atenuada); el valor, con la unidad
/// pequeña en su línea base; y el detalle, abajo. El valor se ajusta al alto disponible.
pub fn stat_card(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    card: &StatCard<'_>,
) -> Result<()> {
    if rect.w <= 4.0 || rect.h <= 4.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let radius = if card.compact { 12.0 } else { 14.0 };
    if !card.plain {
        painter.rounded_rect(rect, radius, theme.card)?;
        painter.round_rect_stroke(rect, radius, 1.0, theme.border)?;
    }
    let pad_x = if card.compact { 11.0 } else { 14.0 };
    let pad_y = if card.compact { 9.0 } else { 12.0 };
    let inner = Rect::new(
        rect.x + pad_x,
        rect.y + pad_y,
        (rect.w - pad_x * 2.0).max(0.0),
        (rect.h - pad_y * 2.0).max(0.0),
    );
    if inner.w <= 0.0 || inner.h <= 0.0 {
        return Ok(());
    }

    let label_size = 10.5;
    let label_h = 13.0_f32.min(inner.h);
    let unit_size = if card.compact { 11.0 } else { 12.5 };
    let detail_size = 10.5;
    let detail_h = if card.detail.is_some() { 13.0 } else { 0.0 };
    let gap_value = 2.0;
    let gap_detail = if detail_h > 0.0 { 1.0 } else { 0.0 };
    // El valor ocupa lo que dejan libre la etiqueta y el detalle.
    let value_space = (inner.h - label_h - gap_value - gap_detail - detail_h).max(0.0);
    let preferred: f32 = if card.compact {
        if rect.h < 62.0 { 19.0 } else { 21.0 }
    } else if rect.h < 80.0 {
        24.0
    } else {
        28.0
    };
    let value_size = preferred.min((value_space / 1.18).floor()).max(10.0);
    let value_h = (value_size * 1.18).ceil().min(value_space.max(1.0));

    // Etiqueta con punto de color opcional.
    let mut label_x = inner.x;
    if let Some(dot) = card.dot {
        let diameter = if card.compact { 6.0 } else { 7.0 };
        painter.rounded_rect(
            Rect::new(
                label_x,
                inner.y + (label_h - diameter) * 0.5,
                diameter,
                diameter,
            ),
            diameter / 2.0,
            dot,
        )?;
        label_x += diameter + 6.0;
    }
    let label_w = (inner.x + inner.w - label_x).max(0.0);
    let label_text = fit_start(
        painter,
        &card.label.to_uppercase(),
        label_size,
        600,
        false,
        label_w,
    );
    painter.text(
        &label_text,
        Rect::new(label_x, inner.y, label_w, label_h),
        TextStyle::new(label_size, 600, theme.muted, Align::Left),
    )?;

    // Valor y unidad en la misma línea base; el detalle queda pegado abajo.
    let value_top = inner.y + label_h + gap_value;
    let detail_top = inner.y + inner.h - detail_h;
    let unit_text = card.unit.unwrap_or("");
    let unit_gap = 5.0;
    let unit_full_w = if unit_text.is_empty() {
        0.0
    } else {
        measure(painter, unit_text, unit_size, 500, false)
    };
    let unit_max = (inner.w * 0.42).max(0.0);
    let unit_w = unit_full_w.min(unit_max);
    let value_max = (inner.w - if unit_w > 0.0 { unit_w + unit_gap } else { 0.0 }).max(0.0);
    let value_text = fit_start(painter, card.value, value_size, 700, false, value_max);
    let value_w = measure(painter, &value_text, value_size, 700, false).min(value_max);
    painter.text(
        &value_text,
        Rect::new(inner.x, value_top, value_max, value_h),
        TextStyle::new(value_size, 700, theme.text, Align::Left),
    )?;
    if !unit_text.is_empty() && unit_max > 8.0 {
        let unit_x = inner.x + value_w + unit_gap;
        let unit_avail = (inner.x + inner.w - unit_x).max(0.0);
        let unit_fitted = fit_start(painter, unit_text, unit_size, 500, false, unit_avail);
        let baseline = value_top + value_h * 0.5 + value_size * 0.34;
        let unit_y = baseline - unit_size * 0.34 - value_h * 0.5;
        painter.text(
            &unit_fitted,
            Rect::new(unit_x, unit_y, unit_avail, value_h),
            TextStyle::new(unit_size, 500, theme.muted, Align::Left),
        )?;
    }

    if let Some(detail) = card.detail
        && detail_h > 0.0
        && detail_top >= value_top + value_h + gap_detail - 0.01
    {
        let detail_text = fit_start(painter, detail, detail_size, 400, false, inner.w);
        painter.text(
            &detail_text,
            Rect::new(inner.x, detail_top, inner.w, detail_h),
            TextStyle::new(detail_size, 400, theme.muted, Align::Left),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// MeterGauge
// ---------------------------------------------------------------------------

/// Ángulo inicial del medidor: 160° (abajo a la izquierda, 0° = derecha, positivo horario).
const GAUGE_START: f32 = 160.0;
/// Recorrido total del medidor en grados (220°: deja una abertura inferior de 140°).
const GAUGE_SWEEP: f32 = 220.0;

/// Medidor semicircular de 220° con pista, arco de valor, marcas mín/máx y valor central.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeterGauge<'a> {
    pub value: f32,
    pub min: f32,
    pub max: f32,
    /// Unidad junto al valor central (p. ej. "%", "Mbps").
    pub unit: &'a str,
    /// Etiqueta breve bajo el valor (p. ej. "Bajada").
    pub label: &'a str,
    /// Pie opcional en la base del medidor.
    pub caption: Option<&'a str>,
    /// Color del arco de valor (pastel para datos).
    pub color: Rgba,
}

/// Fracción 0..=1 de `value` dentro de `min..=max` (limitada; 0 si los límites no son válidos).
pub fn gauge_sweep(value: f32, min: f32, max: f32) -> f32 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() {
        return 0.0;
    }
    let span = max - min;
    if span <= 0.0 {
        return 0.0;
    }
    ((value - min) / span).clamp(0.0, 1.0)
}

/// Texto compacto para el valor de un medidor: entero si |v| >= 100, un decimal si
/// |v| >= 10 y hasta dos decimales por debajo, sin ceros sobrantes. No finito da "—".
pub fn gauge_value_text(value: f32) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    let abs = value.abs();
    if abs >= 100.0 {
        let text = format!("{value:.0}");
        return if text == "-0" { "0".to_string() } else { text };
    }
    let text = if abs >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    };
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Pinta un medidor semicircular (arco de 220°). No pinta fondo de tarjeta: el panel
/// decide si lo coloca sobre `theme.card` o directamente sobre la ventana.
pub fn meter_gauge(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    gauge: &MeterGauge<'_>,
) -> Result<()> {
    if rect.w < 24.0 || rect.h < 24.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let thickness = (rect.w * 0.075).clamp(7.0, 12.0);
    let pad = 8.0_f32.min(rect.w * 0.06);
    let caption_h = if gauge.caption.is_some() { 13.0 } else { 0.0 };
    let reserved_caption = if caption_h > 0.0 {
        caption_h + 4.0
    } else {
        0.0
    };
    // Alto ocupado por las marcas mín/máx bajo los extremos del arco.
    let marks_h = 14.0;
    let radius_w = ((rect.w - pad * 2.0 - thickness) / 2.0).max(0.0);
    let radius_h = ((rect.h - pad - thickness - marks_h - reserved_caption) / 1.342).max(0.0);
    let radius = radius_w.min(radius_h);
    if radius < 8.0 {
        return Ok(());
    }
    let block_h = pad + thickness + 1.342 * radius + marks_h + reserved_caption;
    let top = rect.y + ((rect.h - block_h) * 0.5).max(0.0);
    let center = (rect.x + rect.w / 2.0, top + pad + thickness / 2.0 + radius);

    // Pista y arco de valor.
    painter.arc(
        center,
        radius,
        GAUGE_START,
        GAUGE_SWEEP,
        thickness,
        theme.track.with_alpha(170),
    )?;
    let fraction = gauge_sweep(gauge.value, gauge.min, gauge.max);
    if fraction > 0.0 {
        painter.arc(
            center,
            radius,
            GAUGE_START,
            GAUGE_SWEEP * fraction,
            thickness,
            gauge.color,
        )?;
    }

    // Marcas mín y máx bajo los extremos del arco.
    let start = arc_point(center, radius, GAUGE_START);
    let end = arc_point(center, radius, GAUGE_START + GAUGE_SWEEP);
    let mark_size = 9.5;
    let mark_w = 38.0_f32.min(rect.w * 0.3);
    let mark_y = start.1.max(end.1) + thickness / 2.0 + 2.0;
    let mark_style = TextStyle::new(mark_size, 500, theme.muted_faint, Align::Center);
    let min_x = (start.0 - mark_w / 2.0).clamp(rect.x, (rect.x + rect.w - mark_w).max(rect.x));
    let max_x = (end.0 - mark_w / 2.0).clamp(rect.x, (rect.x + rect.w - mark_w).max(rect.x));
    let min_text = fit_start(
        painter,
        &gauge_value_text(gauge.min),
        mark_size,
        500,
        false,
        mark_w,
    );
    let max_text = fit_start(
        painter,
        &gauge_value_text(gauge.max),
        mark_size,
        500,
        false,
        mark_w,
    );
    painter.text(
        &min_text,
        Rect::new(min_x, mark_y, mark_w, 12.0),
        mark_style,
    )?;
    painter.text(
        &max_text,
        Rect::new(max_x, mark_y, mark_w, 12.0),
        mark_style,
    )?;

    // Valor central con unidad.
    let value_size = (rect.w * 0.125).clamp(20.0, 27.0);
    let unit_size = if rect.w < 150.0 { 10.5 } else { 12.0 };
    let value_cy = center.1 - radius * 0.26;
    let unit_text = gauge.unit;
    let unit_w = if unit_text.is_empty() {
        0.0
    } else {
        measure(painter, unit_text, unit_size, 500, false)
    };
    let unit_gap = if unit_w > 0.0 { 4.0 } else { 0.0 };
    let value_max = (rect.w - pad * 2.0 - unit_w - unit_gap).max(0.0);
    let value_text = fit_start(
        painter,
        &gauge_value_text(gauge.value),
        value_size,
        700,
        false,
        value_max,
    );
    let value_w = measure(painter, &value_text, value_size, 700, false).min(value_max);
    let value_h = value_size + 8.0;
    let total_w = value_w + unit_gap + unit_w;
    let value_x = center.0 - total_w / 2.0;
    painter.text(
        &value_text,
        Rect::new(value_x, value_cy - value_h / 2.0, value_w + 1.0, value_h),
        TextStyle::new(value_size, 700, theme.text, Align::Left),
    )?;
    if !unit_text.is_empty() {
        let unit_x = value_x + value_w + unit_gap;
        let unit_max = (rect.x + rect.w - pad - unit_x).max(0.0);
        let unit_fitted = fit_start(painter, unit_text, unit_size, 500, false, unit_max);
        painter.text(
            &unit_fitted,
            Rect::new(
                unit_x,
                value_cy - value_h / 2.0 + value_size * 0.22,
                unit_max,
                value_h,
            ),
            TextStyle::new(unit_size, 500, theme.muted, Align::Left),
        )?;
    }

    // Etiqueta breve dentro de la abertura del arco.
    if !gauge.label.is_empty() {
        let label_size = if rect.w < 150.0 { 10.5 } else { 11.5 };
        let label_max = 2.0 * ((radius - thickness / 2.0).max(0.0) * 0.82);
        let label_text = fit_start(painter, gauge.label, label_size, 500, false, label_max);
        painter.text(
            &label_text,
            Rect::new(
                center.0 - label_max / 2.0,
                value_cy + value_size * 0.5 + 3.0,
                label_max,
                15.0,
            ),
            TextStyle::new(label_size, 500, theme.muted, Align::Center),
        )?;
    }

    // Pie en la base del medidor.
    if let Some(caption) = gauge.caption.as_ref().filter(|text| !text.is_empty()) {
        let caption_w = (rect.w - pad * 2.0).max(0.0);
        let caption_text = fit_start(painter, caption, 10.5, 400, false, caption_w);
        painter.text(
            &caption_text,
            Rect::new(
                rect.x + pad,
                top + block_h - caption_h,
                caption_w,
                caption_h,
            ),
            TextStyle::new(10.5, 400, theme.muted_faint, Align::Center),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BarList
// ---------------------------------------------------------------------------

/// Fila de una lista de barras proporcionales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarRow<'a> {
    pub label: &'a str,
    pub value: &'a str,
    /// Fracción 0..=1 del ancho de la barra.
    pub frac: f32,
    /// Color del relleno de la barra.
    pub color: Rgba,
}

/// Resultado del layout de [`draw_bar_list`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BarListLayout {
    /// Alto total del contenido (`filas * row_h`).
    pub content_h: f32,
    /// Filas dibujadas (que tocan el viewport).
    pub visible_rows: usize,
    /// Scroll aplicado tras limitarlo al contenido.
    pub scroll: f32,
}

/// Pinta filas estilo panel: etiqueta a la izquierda, valor monoespaciado y porcentaje
/// a la derecha, y barra proporcional fina debajo. Recorta con `rect` y aplica `scroll`
/// vertical; el alto de cada fila lo fija `row_h`.
pub fn draw_bar_list(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    rows: &[BarRow<'_>],
    row_h: f32,
    scroll: f32,
) -> Result<BarListLayout> {
    let content_h = if row_h.is_finite() && row_h > 0.0 {
        rows.len() as f32 * row_h
    } else {
        0.0
    };
    if rect.w <= 0.0
        || rect.h <= 0.0
        || !rect.w.is_finite()
        || !rect.h.is_finite()
        || content_h <= 0.0
    {
        return Ok(BarListLayout {
            content_h,
            visible_rows: 0,
            scroll: clamp_scroll(scroll, content_h, rect.h),
        });
    }
    let scroll = clamp_scroll(scroll, content_h, rect.h);
    let row_w = (rect.w - SCROLLBAR_GUTTER).max(0.0);
    let bar_h = (row_h * 0.13).clamp(4.0, 6.0);
    let bar_y_offset = (row_h - bar_h - 6.0).max(0.0);
    let text_h = 18.0_f32.min((bar_y_offset - 2.0).max(12.0));
    let (first, last) = visible_rows_range(scroll, row_h, rect.h, rows.len());
    let mut visible_rows = 0;
    painter.push_clip(rect);
    for (index, row) in rows.iter().enumerate().take(last).skip(first) {
        let top = rect.y - scroll + index as f32 * row_h;
        let text_y = top + ((bar_y_offset - text_h) * 0.5).max(0.0);
        let frac = if row.frac.is_finite() {
            row.frac.clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Porcentaje derivado de la fracción; el valor original queda a su izquierda.
        let percent_raw = format!("{} %", (frac * 100.0).round() as i32);
        let percent_w = measure(painter, &percent_raw, 10.5, 600, false).min(row_w * 0.25);
        let value_max = (row_w * 0.36).max(0.0);
        let value_text = fit_start(painter, row.value, 11.5, 600, true, value_max);
        let value_w = measure(painter, &value_text, 11.5, 600, true).min(value_max);
        let right_w = value_w
            + if percent_w > 0.0 {
                8.0 + percent_w
            } else {
                0.0
            };
        let label_max = (row_w - right_w - 12.0).max(0.0);
        let label_text = fit_start(painter, row.label, 12.5, 500, false, label_max);
        painter.text(
            &label_text,
            Rect::new(rect.x, text_y, label_max, text_h),
            TextStyle::new(12.5, 500, theme.text, Align::Left),
        )?;
        let value_x = rect.x + row_w - right_w;
        painter.text(
            &value_text,
            Rect::new(value_x, text_y, value_w.max(1.0), text_h),
            TextStyle::mono(11.5, 600, theme.text, Align::Right),
        )?;
        if percent_w > 0.0 {
            let percent_text = fit_start(painter, &percent_raw, 10.5, 600, false, percent_w);
            painter.text(
                &percent_text,
                Rect::new(rect.x + row_w - percent_w, text_y, percent_w, text_h),
                TextStyle::new(10.5, 600, theme.muted, Align::Right),
            )?;
        }
        let track = Rect::new(rect.x, top + bar_y_offset, row_w, bar_h);
        painter.rounded_rect(track, bar_h / 2.0, theme.track.with_alpha(170))?;
        if frac > 0.0 {
            let width = (track.w * frac).max(bar_h).min(track.w);
            painter.rounded_rect(
                Rect::new(track.x, track.y, width, bar_h),
                bar_h / 2.0,
                row.color,
            )?;
        }
        visible_rows += 1;
    }
    painter.pop_clip();
    draw_scrollbar(painter, theme, rect, content_h, scroll)?;
    Ok(BarListLayout {
        content_h,
        visible_rows,
        scroll,
    })
}

// ---------------------------------------------------------------------------
// KeyValue
// ---------------------------------------------------------------------------

/// Par clave/valor de un grupo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyValueRow<'a> {
    pub key: &'a str,
    pub value: &'a str,
    /// Pinta el valor con la fuente monoespaciada.
    pub mono: bool,
}

/// Grupo de pares con rótulo en mayúsculas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyValueGroup<'a> {
    pub title: &'a str,
    pub rows: &'a [KeyValueRow<'a>],
}

/// Resultado del layout de [`draw_key_values`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyValueLayout {
    /// Alto total del contenido (grupos, filas y separadores).
    pub content_h: f32,
}

const KV_KEY_FRAC: f32 = 0.40;
const KV_KEY_MAX: f32 = 200.0;
const KV_TITLE_H: f32 = 18.0;
const KV_LINE_H: f32 = 17.5;
const KV_GROUP_GAP: f32 = 14.0;
const KV_ROW_PAD_TOP: f32 = 4.0;
const KV_ROW_PAD_BOTTOM: f32 = 6.0;
const KV_PAD_X: f32 = 12.0;
const KV_PAD_Y: f32 = 7.0;
const KV_KEY_GAP: f32 = 12.0;

/// Anchos `(clave, valor)` en DIPs para un ancho total `width`: la clave ocupa el 40 %
/// (máximo 200 DIP) y el valor el resto, descontando 10 DIP de separación y la barra.
pub fn key_value_columns(width: f32) -> (f32, f32) {
    let width = if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    };
    let row_w = (width - SCROLLBAR_GUTTER).max(0.0);
    let key_w = (row_w * KV_KEY_FRAC).min(KV_KEY_MAX).min(row_w);
    let value_w = (row_w - key_w - 10.0).max(0.0);
    (key_w, value_w)
}

enum KvItem<'a> {
    Title {
        text: String,
        y: f32,
    },
    Row {
        key: &'a str,
        lines: Vec<String>,
        mono: bool,
        y: f32,
        h: f32,
    },
}

/// Pinta grupos de pares clave/valor dentro de una tarjeta `theme.card` con scroll
/// vertical: cabeceras de grupo en mayúsculas con marcador y línea, filas de dos
/// columnas (la clave se ajusta al texto más largo, con tope del 40 %) separadas por
/// líneas finas, y valores de hasta dos líneas. La columna de valores usa monoespaciada
/// cuando la fila lo pide.
pub fn draw_key_values(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    groups: &[KeyValueGroup<'_>],
    scroll: f32,
) -> Result<KeyValueLayout> {
    if rect.w <= 0.0
        || rect.h <= 0.0
        || !rect.w.is_finite()
        || !rect.h.is_finite()
        || groups.is_empty()
    {
        return Ok(KeyValueLayout::default());
    }
    let row_w = (rect.w - KV_PAD_X * 2.0 - SCROLLBAR_GUTTER).max(0.0);
    let (max_key_w, _) = key_value_columns(rect.w);
    let max_key_w = max_key_w.min(row_w * 0.45).max(0.0);
    if row_w <= 0.0 || max_key_w <= 0.0 {
        return Ok(KeyValueLayout::default());
    }
    // La columna de claves se ajusta al texto real de este resultado (sin desperdiciar
    // ancho) con un mínimo legible y el tope de `key_value_columns`.
    let mut measured_key = 0.0_f32;
    for group in groups {
        for row in group.rows {
            measured_key = measured_key.max(measure(painter, row.key, 11.5, 500, false));
        }
    }
    let min_key_w = 48.0_f32.min(max_key_w);
    let key_w = (measured_key + 14.0).clamp(min_key_w, max_key_w);
    let value_w = (row_w - key_w - KV_KEY_GAP).max(0.0);
    if value_w <= 0.0 {
        return Ok(KeyValueLayout::default());
    }
    let content_x = rect.x + KV_PAD_X;
    let value_x = content_x + key_w + KV_KEY_GAP;

    // Primera pasada: medir y construir la lista de elementos con su posición vertical.
    let mut items: Vec<KvItem<'_>> = Vec::new();
    let mut y = 0.0_f32;
    for (group_index, group) in groups.iter().enumerate() {
        if group.rows.is_empty() && group.title.is_empty() {
            continue;
        }
        if group_index > 0 && !items.is_empty() {
            y += KV_GROUP_GAP;
        }
        if !group.title.is_empty() {
            items.push(KvItem::Title {
                text: group.title.to_uppercase(),
                y,
            });
            y += KV_TITLE_H;
        }
        for row in group.rows {
            let lines = if row.value.is_empty() {
                Vec::new()
            } else {
                wrap_text(painter, row.value, 12.5, 400, row.mono, value_w, 2)
            };
            let line_count = lines.len().max(1);
            let h = KV_ROW_PAD_TOP + KV_ROW_PAD_BOTTOM + line_count as f32 * KV_LINE_H;
            items.push(KvItem::Row {
                key: row.key,
                lines,
                mono: row.mono,
                y,
                h,
            });
            y += h;
        }
    }
    let content_h = if items.is_empty() {
        0.0
    } else {
        y + KV_PAD_Y * 2.0
    };
    if content_h <= 0.0 {
        return Ok(KeyValueLayout::default());
    }
    let scroll = clamp_scroll(scroll, content_h, rect.h);
    let card_h = content_h.min(rect.h);
    if card_h <= 2.0 || rect.w <= 2.0 {
        return Ok(KeyValueLayout { content_h });
    }
    // Tarjeta contenedora: altura justa al contenido si cabe; si hay scroll, llena `rect`.
    let card = Rect::new(rect.x, rect.y, rect.w, card_h);
    painter.rounded_rect(card, 12.0, theme.card)?;
    painter.round_rect_stroke(card, 12.0, 1.0, theme.border)?;

    let clip = Rect::new(
        rect.x + 1.0,
        rect.y + 1.0,
        (rect.w - 2.0).max(0.0),
        (card_h - 2.0).max(0.0),
    );
    painter.push_clip(clip);
    for item in &items {
        match item {
            KvItem::Title { text, y } => {
                let top = rect.y + KV_PAD_Y + *y - scroll;
                if top + KV_TITLE_H < clip.y || top > clip.y + clip.h {
                    continue;
                }
                // Marcador, rótulo en mayúsculas y línea tenue hasta el borde.
                painter.rounded_rect(
                    Rect::new(content_x, top + (KV_TITLE_H - 5.0) * 0.5, 5.0, 5.0),
                    2.5,
                    theme.muted_faint,
                )?;
                let title_x = content_x + 11.0;
                let title_avail = (content_x + row_w - title_x).max(0.0);
                let fitted = fit_start(painter, text, 10.5, 600, false, title_avail);
                let used = measure(painter, &fitted, 10.5, 600, false).min(title_avail);
                painter.text(
                    &fitted,
                    Rect::new(title_x, top, title_avail, KV_TITLE_H),
                    TextStyle::new(10.5, 600, theme.muted, Align::Left),
                )?;
                let line_x = title_x + used + 8.0;
                let line_w = (content_x + row_w - line_x).max(0.0);
                if line_w > 12.0 {
                    painter.hline(line_x, top + KV_TITLE_H * 0.5, line_w, 1.0, theme.line)?;
                }
            }
            KvItem::Row {
                key,
                lines,
                mono,
                y,
                h,
            } => {
                let top = rect.y + KV_PAD_Y + *y - scroll;
                if top + *h < clip.y || top > clip.y + clip.h {
                    continue;
                }
                let key_text = fit_start(painter, key, 11.5, 500, false, key_w);
                painter.text(
                    &key_text,
                    Rect::new(content_x, top + KV_ROW_PAD_TOP, key_w, KV_LINE_H),
                    TextStyle::new(11.5, 500, theme.muted, Align::Left),
                )?;
                for (line_index, line) in lines.iter().enumerate() {
                    let line_top = top + KV_ROW_PAD_TOP + line_index as f32 * KV_LINE_H;
                    let style = if *mono {
                        TextStyle::mono(12.5, 400, theme.text, Align::Left)
                    } else {
                        TextStyle::new(12.5, 500, theme.text, Align::Left)
                    };
                    painter.text(
                        line,
                        Rect::new(value_x, line_top, value_w, KV_LINE_H),
                        style,
                    )?;
                }
                painter.hline(content_x, top + *h - 0.5, row_w, 1.0, theme.line)?;
            }
        }
    }
    painter.pop_clip();
    draw_scrollbar(painter, theme, card, content_h, scroll)?;
    Ok(KeyValueLayout { content_h })
}

// ---------------------------------------------------------------------------
// TableView
// ---------------------------------------------------------------------------

/// Columna de una tabla: ancho fijo o proporcional, alineación y fuente mono opcional.
#[derive(Clone, Debug, PartialEq)]
pub struct TableColumn {
    pub title: String,
    /// Ancho fijo en DIPs. Si es `None` (o no positivo), la columna reparte el ancho
    /// restante según `frac`.
    pub width: Option<f32>,
    /// Peso relativo cuando `width` es `None` (un valor no positivo cuenta como 1).
    pub frac: f32,
    pub align: Align,
    pub mono: bool,
}

impl TableColumn {
    /// Columna de ancho fijo en DIPs, alineada a la izquierda.
    pub fn fixed(title: impl Into<String>, width: f32) -> Self {
        Self {
            title: title.into(),
            width: Some(width),
            frac: 0.0,
            align: Align::Left,
            mono: false,
        }
    }

    /// Columna proporcional que reparte el ancho libre según `frac`.
    pub fn fraction(title: impl Into<String>, frac: f32) -> Self {
        Self {
            title: title.into(),
            width: None,
            frac,
            align: Align::Left,
            mono: false,
        }
    }

    /// Cambia la alineación de la columna.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Alinea la columna a la derecha (habitual para números).
    pub fn right(mut self) -> Self {
        self.align = Align::Right;
        self
    }

    /// Pinta el contenido con la fuente monoespaciada.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

/// Especificación de una tabla de solo lectura.
#[derive(Clone, Debug, PartialEq)]
pub struct TableSpec {
    pub columns: Vec<TableColumn>,
    /// Filas de celdas; si faltan celdas se pintan vacías y si sobran se ignoran.
    pub rows: Vec<Vec<String>>,
    /// Alto de cada fila (por defecto 28 DIP).
    pub row_h: f32,
    /// Alto de la cabecera (por defecto 28 DIP).
    pub header_h: f32,
    /// Fila bajo el cursor, resaltada con `theme.glass_hover`.
    pub hover_row: Option<usize>,
    /// Fila seleccionada, resaltada con un tinte de acento.
    pub selected_row: Option<usize>,
    /// Alterna un fondo tenue en las filas impares.
    pub zebra: bool,
}

impl TableSpec {
    /// Tabla con las columnas dadas y alturas de fila y cabecera de 28 DIP.
    pub fn new(columns: Vec<TableColumn>) -> Self {
        Self {
            columns,
            rows: Vec::new(),
            row_h: 28.0,
            header_h: 28.0,
            hover_row: None,
            selected_row: None,
            zebra: false,
        }
    }
}

/// Resultado del layout de [`draw_table`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableLayout {
    /// Alto total del contenido: cabecera más filas.
    pub content_h: f32,
    /// Filas dibujadas (que tocan el cuerpo visible).
    pub visible_rows: usize,
    /// Scroll aplicado tras limitarlo al contenido.
    pub scroll: f32,
    /// Número de columnas.
    pub columns: usize,
}

/// Anchos en DIPs de cada columna para un ancho total `total_w`: las fijas conservan su
/// ancho (se escalan si no caben), las proporcionales reparten lo que sobra según `frac`.
pub fn column_widths(columns: &[TableColumn], total_w: f32) -> Vec<f32> {
    if columns.is_empty() {
        return Vec::new();
    }
    let total_w = if total_w.is_finite() {
        total_w.max(0.0)
    } else {
        0.0
    };
    let mut widths = vec![0.0_f32; columns.len()];
    let mut fixed_total = 0.0;
    let mut flexible: Vec<usize> = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        match column.width {
            Some(width) if width.is_finite() && width > 0.0 => {
                widths[index] = width;
                fixed_total += width;
            }
            _ => flexible.push(index),
        }
    }
    if flexible.is_empty() {
        if fixed_total > total_w && fixed_total > 0.0 {
            let scale = total_w / fixed_total;
            for width in &mut widths {
                *width *= scale;
            }
        }
        return widths;
    }
    let fixed_scale = if fixed_total > total_w && fixed_total > 0.0 {
        total_w / fixed_total
    } else {
        1.0
    };
    for width in &mut widths {
        *width *= fixed_scale;
    }
    let remaining = (total_w - fixed_total).max(0.0);
    let weights: Vec<f32> = flexible
        .iter()
        .map(|&index| {
            let frac = columns[index].frac;
            if frac.is_finite() && frac > 0.0 {
                frac
            } else {
                1.0
            }
        })
        .collect();
    let total_weight: f32 = weights.iter().sum();
    if total_weight > 0.0 && remaining > 0.0 {
        for (slot, &index) in flexible.iter().enumerate() {
            widths[index] = remaining * weights[slot] / total_weight;
        }
    }
    widths
}

/// Borde izquierdo en DIPs de cada columna dentro de un ancho `total_w` (acumulado de
/// [`column_widths`]).
pub fn column_x(columns: &[TableColumn], total_w: f32) -> Vec<f32> {
    let widths = column_widths(columns, total_w);
    let mut xs = Vec::with_capacity(widths.len());
    let mut x = 0.0;
    for width in widths {
        xs.push(x);
        x += width;
    }
    xs
}

/// Pinta una tabla con cabecera fija, scroll vertical en el cuerpo, columnas alineadas
/// (mono opcionales), zebra y resaltado de hover/selección. Pinta su propia tarjeta
/// `theme.card` con radio 12 y borde `theme.border`.
pub fn draw_table(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    table: &TableSpec,
    scroll: f32,
) -> Result<TableLayout> {
    let row_h = if table.row_h.is_finite() && table.row_h > 0.0 {
        table.row_h
    } else {
        28.0
    };
    let header_h = if table.header_h.is_finite() && table.header_h >= 0.0 {
        table.header_h
    } else {
        0.0
    };
    let rows_h = table.rows.len() as f32 * row_h;
    let content_h = if table.columns.is_empty() {
        0.0
    } else {
        header_h + rows_h
    };
    let mut layout = TableLayout {
        content_h,
        visible_rows: 0,
        scroll: 0.0,
        columns: table.columns.len(),
    };
    if rect.w <= 8.0
        || rect.h <= 8.0
        || !rect.w.is_finite()
        || !rect.h.is_finite()
        || table.columns.is_empty()
    {
        return Ok(layout);
    }
    painter.rounded_rect(rect, 12.0, theme.card)?;
    painter.round_rect_stroke(rect, 12.0, 1.0, theme.border)?;
    let inner = Rect::new(
        rect.x + 12.0,
        rect.y + 2.0,
        (rect.w - 24.0).max(0.0),
        (rect.h - 4.0).max(0.0),
    );
    let body_h = (inner.h - header_h).max(0.0);
    let scroll = clamp_scroll(scroll, rows_h, body_h);
    layout.scroll = scroll;
    let content_w = (inner.w - SCROLLBAR_GUTTER).max(0.0);
    let widths = column_widths(&table.columns, content_w);
    let xs = column_x(&table.columns, content_w);
    if content_w <= 0.0 {
        return Ok(layout);
    }

    // Cuerpo con scroll.
    let body_rect = Rect::new(inner.x, inner.y + header_h, content_w, body_h);
    if body_h > 0.0 && !table.rows.is_empty() {
        let (first, last) = visible_rows_range(scroll, row_h, body_h, table.rows.len());
        let mut visible_rows = 0;
        painter.push_clip(body_rect);
        for (row_index, row) in table.rows.iter().enumerate().take(last).skip(first) {
            let top = body_rect.y - scroll + row_index as f32 * row_h;
            let band = Rect::new(body_rect.x, top, content_w, row_h);
            let selected = table.selected_row == Some(row_index);
            let hovered = table.hover_row == Some(row_index);
            if selected {
                painter.rounded_rect(band, 6.0, theme.accent.with_alpha(26))?;
            } else if hovered {
                painter.rounded_rect(band, 6.0, theme.glass_hover)?;
            } else if table.zebra && row_index % 2 == 1 {
                painter.rounded_rect(band, 6.0, theme.glass)?;
            }
            for (column_index, column) in table.columns.iter().enumerate() {
                let size = if column.mono { 11.5 } else { 12.0 };
                let emphasized = column_index == 0 || column.align == Align::Right;
                let weight = if emphasized { 600 } else { 500 };
                let cell_x = body_rect.x + xs[column_index] + 3.0;
                let cell_w = (widths[column_index] - 9.0).max(0.0);
                let raw = row
                    .get(column_index)
                    .map(String::as_str)
                    .unwrap_or_default();
                if raw.is_empty() || cell_w <= 0.0 {
                    continue;
                }
                let cell_text = fit_start(painter, raw, size, weight, column.mono, cell_w);
                // La primera columna y las columnas numéricas/mono llevan la tinta
                // principal; el texto secundario queda atenuado.
                let color = if emphasized || column.mono {
                    theme.text
                } else {
                    theme.muted
                };
                let style = if column.mono {
                    TextStyle::mono(size, weight, color, column.align)
                } else {
                    TextStyle::new(size, weight, color, column.align)
                };
                painter.text(&cell_text, Rect::new(cell_x, top, cell_w, row_h), style)?;
            }
            painter.hline(body_rect.x, top + row_h - 0.5, content_w, 1.0, theme.line)?;
            visible_rows += 1;
        }
        painter.pop_clip();
        layout.visible_rows = visible_rows;
    }

    // Cabecera fija: banda tenue, títulos en mayúsculas y alineados como su columna.
    let header_rect = Rect::new(inner.x, inner.y, content_w, header_h);
    if header_h > 0.0 {
        let band = Rect::new(
            inner.x - 6.0,
            inner.y,
            (content_w + 12.0).min(rect.w - 12.0).max(0.0),
            header_h,
        );
        if band.h >= 6.0 && band.w > 12.0 {
            painter.rounded_rect(band, 8.0, theme.glass)?;
        }
        painter.push_clip(Rect::new(inner.x, inner.y, inner.w, header_h));
        for (column_index, column) in table.columns.iter().enumerate() {
            let cell_x = header_rect.x + xs[column_index] + 3.0;
            let cell_w = (widths[column_index] - 9.0).max(0.0);
            if cell_w <= 0.0 {
                continue;
            }
            let title = fit_start(
                painter,
                &column.title.to_uppercase(),
                10.0,
                600,
                false,
                cell_w,
            );
            painter.text(
                &title,
                Rect::new(cell_x, header_rect.y, cell_w, header_h),
                TextStyle::new(10.0, 600, theme.muted, column.align),
            )?;
        }
        painter.pop_clip();
    }
    draw_scrollbar(
        painter,
        theme,
        Rect::new(inner.x, inner.y + header_h, inner.w, body_h),
        rows_h,
        scroll,
    )?;
    Ok(layout)
}

// ---------------------------------------------------------------------------
// CodeView
// ---------------------------------------------------------------------------

/// Alto de cada línea de código en DIPs.
pub const CODE_LINE_H: f32 = 17.5;
/// Alto de la cabecera opcional de [`draw_code_view_titled`].
pub const CODE_HEADER_H: f32 = 28.0;
const CODE_PAD_Y: f32 = 8.0;

/// Resultado del layout de [`draw_code_view`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeViewLayout {
    /// Líneas lógicas del código (`\n` final no cuenta como línea vacía).
    pub total_lines: usize,
    /// Líneas realmente dibujadas.
    pub visible_lines: usize,
    /// Primer índice de línea dibujado (scroll efectivo en líneas).
    pub scroll: usize,
}

/// Líneas que caben en un bloque de alto `rect_h` (con cabecera o sin ella), descontando
/// márgenes y la cabecera de [`CODE_HEADER_H`]. El panel la usa para el scroll máximo.
pub fn code_view_capacity(rect_h: f32, with_header: bool) -> usize {
    if !rect_h.is_finite() {
        return 0;
    }
    let header = if with_header { CODE_HEADER_H } else { 0.0 };
    let inner = (rect_h - CODE_PAD_Y * 2.0 - header).max(0.0);
    (inner / CODE_LINE_H).floor() as usize
}

/// Parte `code` en líneas: quita `\r`, cambia cada tabulador por 4 espacios y no genera
/// una línea vacía extra por el `\n` final. Un texto vacío no tiene líneas.
pub fn code_lines(code: &str) -> Vec<String> {
    if code.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = code
        .split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.contains('\t') {
                line.replace('\t', "    ")
            } else {
                line.to_string()
            }
        })
        .collect();
    if code.ends_with('\n') {
        lines.pop();
    }
    lines
}

/// Ancho en DIPs de la columna de números de línea (mono 10 DIP): 6.2 por dígito más
/// 18 DIP de aire (márgenes y separación con el código), redondeado hacia arriba.
pub fn line_number_gutter(lines: usize) -> f32 {
    let digits = lines.max(1).to_string().len();
    (digits as f32 * 6.2 + 18.0).ceil()
}

/// Pinta código monoespaciado (11.5 DIP) con números de línea y scroll vertical en
/// líneas, sin ajuste de línea (se recorta en horizontal). `highlight_lines` son
/// índices 1-based con fondo `theme.load` al 10 %. `max_visible_lines` limita cuántas
/// líneas se dibujan aunque quepan más en `rect`. Pinta su tarjeta `theme.card`.
#[allow(clippy::too_many_arguments)]
pub fn draw_code_view(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    code: &str,
    scroll_lines: usize,
    highlight_lines: Option<&[usize]>,
    max_visible_lines: Option<usize>,
) -> Result<CodeViewLayout> {
    draw_code_view_titled(
        painter,
        theme,
        rect,
        None,
        code,
        scroll_lines,
        highlight_lines,
        max_visible_lines,
    )
}

/// Igual que [`draw_code_view`], con una cabecera opcional de [`CODE_HEADER_H`] DIP que
/// muestra `title` y separa el título del código con una línea fina (estilo editor).
#[allow(clippy::too_many_arguments)]
pub fn draw_code_view_titled(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    title: Option<&str>,
    code: &str,
    scroll_lines: usize,
    highlight_lines: Option<&[usize]>,
    max_visible_lines: Option<usize>,
) -> Result<CodeViewLayout> {
    let lines = code_lines(code);
    let total = lines.len();
    let mut layout = CodeViewLayout {
        total_lines: total,
        ..CodeViewLayout::default()
    };
    if rect.w <= 8.0 || rect.h <= 8.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(layout);
    }
    painter.rounded_rect(rect, 12.0, theme.card)?;
    painter.round_rect_stroke(rect, 12.0, 1.0, theme.border)?;
    let title = title.filter(|text| !text.trim().is_empty());
    let header_h = if title.is_some() { CODE_HEADER_H } else { 0.0 };
    if let Some(title) = title {
        let title_w = (rect.w - 28.0).max(0.0);
        let fitted = fit_start(painter, title, 11.5, 600, false, title_w);
        painter.text(
            &fitted,
            Rect::new(rect.x + 14.0, rect.y + 1.0, title_w, CODE_HEADER_H - 2.0),
            TextStyle::new(11.5, 600, theme.text, Align::Left),
        )?;
        painter.hline(
            rect.x + 12.0,
            rect.y + CODE_HEADER_H - 0.5,
            (rect.w - 24.0).max(0.0),
            1.0,
            theme.line,
        )?;
    }
    if total == 0 {
        return Ok(layout);
    }
    let content_top = rect.y + header_h + CODE_PAD_Y;
    let inner_h = (rect.h - CODE_PAD_Y * 2.0 - header_h).max(0.0);
    let capacity = (inner_h / CODE_LINE_H).floor().max(0.0) as usize;
    let capacity = match max_visible_lines {
        Some(max) => capacity.min(max),
        None => capacity,
    };
    if capacity == 0 {
        return Ok(layout);
    }
    let max_scroll = total.saturating_sub(capacity);
    let scroll = scroll_lines.min(max_scroll);
    let visible = (total - scroll).min(capacity);
    layout.scroll = scroll;
    layout.visible_lines = visible;

    // Canal de números, separador vertical tenue y columna de código.
    let gutter = line_number_gutter(total);
    let content_x = rect.x + 12.0;
    let content_right = rect.x + rect.w - 14.0;
    let number_w = (gutter - 10.0).max(0.0);
    let divider_x = content_x + number_w + 4.0;
    let code_x = divider_x + 6.0;
    let code_w = (content_right - code_x).max(0.0);
    let column_h = (rect.h - CODE_PAD_Y - content_top + rect.y).max(0.0);
    if column_h > 4.0 && number_w > 0.0 {
        painter.rounded_rect(
            Rect::new(divider_x, content_top, 1.0, column_h),
            0.5,
            theme.line,
        )?;
    }

    let drawn_h = visible as f32 * CODE_LINE_H;
    let clip = Rect::new(rect.x + 3.0, content_top, rect.w - 6.0, drawn_h);

    painter.push_clip(clip);
    for offset in 0..visible {
        let line_index = scroll + offset;
        let top = content_top + offset as f32 * CODE_LINE_H;
        if highlight_lines.is_some_and(|marked| marked.contains(&(line_index + 1))) {
            painter.rounded_rect(
                Rect::new(rect.x + 6.0, top + 0.5, rect.w - 12.0, CODE_LINE_H - 1.0),
                4.0,
                theme.load.with_alpha(28),
            )?;
        }
        let number = (line_index + 1).to_string();
        painter.text(
            &number,
            Rect::new(content_x, top, number_w, CODE_LINE_H),
            TextStyle::mono(10.0, 400, theme.muted_faint, Align::Right),
        )?;
        let line = &lines[line_index];
        if !line.is_empty() && code_w > 0.0 {
            painter.text(
                line,
                Rect::new(code_x, top, code_w, CODE_LINE_H),
                TextStyle::mono(11.5, 400, theme.text, Align::Left),
            )?;
        }
    }
    painter.pop_clip();
    draw_scrollbar(
        painter,
        theme,
        Rect::new(rect.x, content_top, rect.w, inner_h),
        total as f32 * CODE_LINE_H,
        scroll as f32 * CODE_LINE_H,
    )?;
    Ok(layout)
}

// ---------------------------------------------------------------------------
// DiffView
// ---------------------------------------------------------------------------

/// Tipo de línea de un diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffKind {
    Equal,
    Added,
    Removed,
}

/// Línea de un diff con su número de línea antiguo/nuevo opcional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
}

/// Modelo de un diff para [`draw_diff_view`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffModel {
    pub lines: Vec<DiffLine>,
    /// Título opcional de la cabecera (implica mostrarla).
    pub title: Option<String>,
    /// Muestra cabecera con el contador de añadidas/eliminadas.
    pub show_header: bool,
    /// Muestra columnas de número de línea antiguo y nuevo.
    pub show_line_numbers: bool,
}

impl DiffModel {
    /// Crea el modelo a partir de un diff simplificado (`= `, `- `, `+ `) o unificado.
    pub fn from_unified(text: &str) -> Self {
        Self {
            lines: parse_unified_diff(text),
            ..Self::default()
        }
    }

    /// Activa la cabecera con contador y título opcional.
    pub fn with_header(mut self, title: Option<&str>) -> Self {
        self.show_header = true;
        self.title = title.map(str::to_string);
        self
    }

    /// Activa las columnas de números de línea.
    pub fn with_line_numbers(mut self) -> Self {
        self.show_line_numbers = true;
        self
    }

    /// Recuento de líneas añadidas, eliminadas e iguales.
    pub fn stats(&self) -> DiffStats {
        diff_stats(&self.lines)
    }
}

/// Recuento de líneas por tipo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
    pub equal: usize,
}

/// Cuenta las líneas añadidas, eliminadas e iguales de un diff.
pub fn diff_stats(lines: &[DiffLine]) -> DiffStats {
    let mut stats = DiffStats::default();
    for line in lines {
        match line.kind {
            DiffKind::Added => stats.added += 1,
            DiffKind::Removed => stats.removed += 1,
            DiffKind::Equal => stats.equal += 1,
        }
    }
    stats
}

/// Interpreta la cabecera de un bloque unificado `@@ -a,b +c,d @@` y devuelve
/// `(línea antigua inicial, línea nueva inicial)`.
fn parse_hunk_header(line: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut next = None;
    for token in line.split_whitespace() {
        if let Some(rest) = token.strip_prefix('-') {
            let digits = rest.split(',').next().unwrap_or(rest);
            start = digits.parse::<usize>().ok();
        } else if let Some(rest) = token.strip_prefix('+') {
            let digits = rest.split(',').next().unwrap_or(rest);
            next = digits.parse::<usize>().ok();
        }
    }
    Some((start?, next?))
}

/// Parsea un diff simplificado (líneas `= `, `- `, `+ `) o unificado estándar
/// (`--- `/`+++ `, bloques `@@ -a,b +c,d @@` y prefijos ` `, `-`, `+`) en líneas con
/// tipo y números de línea. Ignora cabeceras y líneas que no reconoce.
pub fn parse_unified_diff(text: &str) -> Vec<DiffLine> {
    let raw: Vec<&str> = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let unified = raw
        .iter()
        .any(|line| line.starts_with("@@") || line.starts_with("--- ") || line.starts_with("+++ "));
    let mut lines = Vec::new();
    let mut old_no = 1usize;
    let mut new_no = 1usize;
    for line in raw {
        if unified {
            if line.starts_with("diff ")
                || line.starts_with("index ")
                || line.starts_with("--- ")
                || line.starts_with("+++ ")
                || line.starts_with("new file")
                || line.starts_with("deleted file")
                || line.starts_with("old mode")
                || line.starts_with("new mode")
                || line.starts_with("similarity ")
                || line.starts_with("rename ")
                || line.starts_with('\\')
            {
                continue;
            }
            if line.starts_with("@@") {
                if let Some((old_start, new_start)) = parse_hunk_header(line) {
                    old_no = old_start;
                    new_no = new_start;
                }
                continue;
            }
            let (kind, content) = match line.chars().next() {
                Some('+') => (DiffKind::Added, &line[1..]),
                Some('-') => (DiffKind::Removed, &line[1..]),
                Some(' ') => (DiffKind::Equal, &line[1..]),
                None => (DiffKind::Equal, ""),
                Some(_) => (DiffKind::Equal, line),
            };
            match kind {
                DiffKind::Added => {
                    lines.push(DiffLine {
                        kind,
                        text: content.to_string(),
                        old_line: None,
                        new_line: Some(new_no),
                    });
                    new_no += 1;
                }
                DiffKind::Removed => {
                    lines.push(DiffLine {
                        kind,
                        text: content.to_string(),
                        old_line: Some(old_no),
                        new_line: None,
                    });
                    old_no += 1;
                }
                DiffKind::Equal => {
                    lines.push(DiffLine {
                        kind,
                        text: content.to_string(),
                        old_line: Some(old_no),
                        new_line: Some(new_no),
                    });
                    old_no += 1;
                    new_no += 1;
                }
            }
        } else {
            let Some(prefix) = line.chars().next() else {
                continue;
            };
            let rest = &line[prefix.len_utf8()..];
            let content = rest.strip_prefix(' ').unwrap_or(rest);
            match prefix {
                '=' => {
                    lines.push(DiffLine {
                        kind: DiffKind::Equal,
                        text: content.to_string(),
                        old_line: Some(old_no),
                        new_line: Some(new_no),
                    });
                    old_no += 1;
                    new_no += 1;
                }
                '+' => {
                    lines.push(DiffLine {
                        kind: DiffKind::Added,
                        text: content.to_string(),
                        old_line: None,
                        new_line: Some(new_no),
                    });
                    new_no += 1;
                }
                '-' => {
                    lines.push(DiffLine {
                        kind: DiffKind::Removed,
                        text: content.to_string(),
                        old_line: Some(old_no),
                        new_line: None,
                    });
                    old_no += 1;
                }
                _ => {}
            }
        }
    }
    lines
}

/// Alto de la cabecera opcional de [`draw_diff_view`] (título y contadores).
pub const DIFF_HEADER_H: f32 = 30.0;
const DIFF_PAD_BOTTOM: f32 = 8.0;

/// Líneas que caben en un diff de alto `rect_h` (con cabecera o sin ella). El panel la
/// usa para el scroll máximo y el salto de página.
pub fn diff_view_capacity(rect_h: f32, with_header: bool) -> usize {
    if !rect_h.is_finite() {
        return 0;
    }
    let top = if with_header {
        DIFF_HEADER_H + 2.0
    } else {
        8.0
    };
    let inner = (rect_h - top - DIFF_PAD_BOTTOM).max(0.0);
    (inner / CODE_LINE_H).floor() as usize
}

/// Resultado del layout de [`draw_diff_view`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffViewLayout {
    /// Líneas del diff.
    pub total_lines: usize,
    /// Líneas dibujadas.
    pub visible_lines: usize,
    /// Scroll máximo útil en líneas.
    pub max_scroll: usize,
    /// Scroll aplicado (limitado a `max_scroll`).
    pub scroll: usize,
}

/// Pinta un diff con signo `+`/`-`/` `, banda tenue verde/rojo y marca lateral en las
/// líneas cambiadas, cabecera opcional con título y contadores en fichas de color, y
/// números de línea opcionales. Recorta con `rect` y aplica `scroll_lines`. Pinta su
/// tarjeta `theme.card` con radio 12.
pub fn draw_diff_view(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    diff: &DiffModel,
    scroll_lines: usize,
) -> Result<DiffViewLayout> {
    let total = diff.lines.len();
    let mut layout = DiffViewLayout {
        total_lines: total,
        ..DiffViewLayout::default()
    };
    if rect.w <= 8.0 || rect.h <= 8.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(layout);
    }
    painter.rounded_rect(rect, 12.0, theme.card)?;
    painter.round_rect_stroke(rect, 12.0, 1.0, theme.border)?;
    let line_h = CODE_LINE_H;
    let show_header = diff.show_header || diff.title.is_some();
    let header_h = if show_header { DIFF_HEADER_H } else { 0.0 };
    let lines_top = rect.y + if show_header { header_h + 2.0 } else { 8.0 };
    let lines_bottom = rect.y + rect.h - DIFF_PAD_BOTTOM;

    // Cabecera: título a la izquierda y contadores +N / −M en fichas a la derecha.
    if show_header {
        let stats = diff_stats(&diff.lines);
        let added_text = format!("+{}", stats.added);
        let removed_text = format!("−{}", stats.removed);
        let counter_size = 10.5;
        let chip_h = 18.0;
        let chip_pad = 7.0;
        let added_chip_w =
            painter.measure_text_mono(&added_text, counter_size, 700) + chip_pad * 2.0;
        let removed_chip_w =
            painter.measure_text_mono(&removed_text, counter_size, 700) + chip_pad * 2.0;
        let right = rect.x + rect.w - 12.0;
        let chip_y = rect.y + (header_h - chip_h) * 0.5;
        let removed_chip = Rect::new(right - removed_chip_w, chip_y, removed_chip_w, chip_h);
        let added_chip = Rect::new(
            removed_chip.x - 6.0 - added_chip_w,
            chip_y,
            added_chip_w,
            chip_h,
        );
        let added_color = theme.success();
        painter.rounded_rect(added_chip, chip_h / 2.0, added_color.with_alpha(28))?;
        painter.text(
            &added_text,
            added_chip,
            TextStyle::mono(counter_size, 700, added_color, Align::Center),
        )?;
        painter.rounded_rect(removed_chip, chip_h / 2.0, theme.danger.with_alpha(28))?;
        painter.text(
            &removed_text,
            removed_chip,
            TextStyle::mono(counter_size, 700, theme.danger, Align::Center),
        )?;
        if let Some(title) = &diff.title {
            let title_x = rect.x + 14.0;
            let title_max = (added_chip.x - 10.0 - title_x).max(0.0);
            let fitted = fit_start(painter, title, 11.5, 600, false, title_max);
            painter.text(
                &fitted,
                Rect::new(title_x, rect.y + 1.0, title_max, header_h - 2.0),
                TextStyle::new(11.5, 600, theme.text, Align::Left),
            )?;
        }
        painter.hline(
            rect.x + 12.0,
            lines_top - 2.5,
            (rect.w - 24.0).max(0.0),
            1.0,
            theme.line,
        )?;
    }

    let inner_h = (lines_bottom - lines_top).max(0.0);
    let capacity = (inner_h / line_h).floor().max(0.0) as usize;
    if capacity == 0 || total == 0 {
        layout.max_scroll = total.saturating_sub(capacity);
        return Ok(layout);
    }
    let max_scroll = total.saturating_sub(capacity);
    let scroll = scroll_lines.min(max_scroll);
    let visible = (total - scroll).min(capacity);
    layout.max_scroll = max_scroll;
    layout.scroll = scroll;
    layout.visible_lines = visible;

    let content_left = rect.x + 10.0;
    let content_right = rect.x + rect.w - 10.0 - SCROLLBAR_GUTTER;
    let prefix_w = 14.0;
    let number_size = 10.0;
    let digits = total.max(1).to_string().len();
    let num_col_w = (digits as f32 * 6.2 + 6.0).ceil();
    let old_x = content_left + prefix_w;
    let new_x = old_x + num_col_w;
    let code_x = if diff.show_line_numbers {
        new_x + num_col_w + 6.0
    } else {
        content_left + prefix_w
    };
    let code_w = (content_right - code_x).max(0.0);
    let clip = Rect::new(
        rect.x + 3.0,
        lines_top,
        rect.w - 6.0,
        inner_h.min(visible as f32 * line_h),
    );

    painter.push_clip(clip);
    for offset in 0..visible {
        let line = &diff.lines[scroll + offset];
        let top = lines_top + offset as f32 * line_h;
        let sign_color = match line.kind {
            DiffKind::Added => theme.success(),
            DiffKind::Removed => theme.danger,
            DiffKind::Equal => theme.muted_faint,
        };
        if line.kind != DiffKind::Equal {
            let band_color = match line.kind {
                DiffKind::Added => theme.success().with_alpha(30),
                DiffKind::Removed => theme.danger.with_alpha(30),
                DiffKind::Equal => Rgba::TRANSPARENT,
            };
            painter.rounded_rect(
                Rect::new(rect.x + 5.0, top + 0.5, rect.w - 10.0, line_h - 1.0),
                4.0,
                band_color,
            )?;
            // Marca lateral de color para localizar el cambio de un vistazo.
            painter.rounded_rect(
                Rect::new(rect.x + 5.5, top + 3.0, 2.5, line_h - 6.0),
                1.25,
                sign_color.with_alpha(210),
            )?;
        }
        let sign = match line.kind {
            DiffKind::Added => "+",
            DiffKind::Removed => "-",
            DiffKind::Equal => " ",
        };
        if line.kind != DiffKind::Equal {
            painter.text(
                sign,
                Rect::new(content_left, top, prefix_w, line_h),
                TextStyle::mono(11.5, 700, sign_color, Align::Center),
            )?;
        }
        if diff.show_line_numbers {
            if let Some(old) = line.old_line {
                painter.text(
                    &old.to_string(),
                    Rect::new(old_x, top, num_col_w, line_h),
                    TextStyle::mono(number_size, 400, theme.muted_faint, Align::Right),
                )?;
            }
            if let Some(new) = line.new_line {
                painter.text(
                    &new.to_string(),
                    Rect::new(new_x, top, num_col_w, line_h),
                    TextStyle::mono(number_size, 400, theme.muted_faint, Align::Right),
                )?;
            }
        }
        if !line.text.is_empty() && code_w > 0.0 {
            painter.text(
                &line.text,
                Rect::new(code_x, top, code_w, line_h),
                TextStyle::mono(11.5, 400, theme.text, Align::Left),
            )?;
        }
    }
    painter.pop_clip();
    draw_scrollbar(
        painter,
        theme,
        Rect::new(rect.x, lines_top, rect.w, inner_h),
        total as f32 * line_h,
        scroll as f32 * line_h,
    )?;
    Ok(layout)
}

// ---------------------------------------------------------------------------
// FileList
// ---------------------------------------------------------------------------

/// Glifos de icono (Segoe Fluent Icons / Segoe MDL2 Assets) usados por [`file_glyph`].
pub const GLYPH_IMAGE: &str = "\u{E8B9}";
pub const GLYPH_AUDIO: &str = "\u{E8D6}";
pub const GLYPH_VIDEO: &str = "\u{E714}";
pub const GLYPH_PDF: &str = "\u{E8A5}";
pub const GLYPH_FOLDER: &str = "\u{E8B7}";
pub const GLYPH_FILE: &str = "\u{E7C3}";

/// Alto de cada fila de [`draw_file_list`].
pub const FILE_ROW_H: f32 = 42.0;

/// Archivo de una lista: nombre, detalle y resaltado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FileRow<'a> {
    /// Nombre o ruta; si no cabe se recorta por el principio con `…`.
    pub name: &'a str,
    /// Línea de detalle (tipo, nota), p. ej. "PNG".
    pub detail: &'a str,
    /// Glifo propio; si es `None` se deduce por la extensión con [`file_glyph`].
    pub glyph: Option<&'a str>,
    /// Resalta la fila como seleccionada.
    pub selected: bool,
    /// Texto secundario alineado a la derecha en la primera línea (p. ej. el tamaño).
    pub right: Option<&'a str>,
}

impl<'a> FileRow<'a> {
    /// Fila con nombre y detalle, sin glifo propio, sin resaltar y sin texto a la derecha.
    pub fn new(name: &'a str, detail: &'a str) -> Self {
        Self {
            name,
            detail,
            glyph: None,
            selected: false,
            right: None,
        }
    }
}

/// Resultado del layout de [`draw_file_list`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FileListLayout {
    /// Alto total del contenido (`filas * FILE_ROW_H`).
    pub content_h: f32,
    /// Filas dibujadas (que tocan el viewport).
    pub visible_rows: usize,
    /// Scroll aplicado tras limitarlo al contenido.
    pub scroll: f32,
}

/// Glifo de icono según el nombre o la extensión: imagen (`E8B9`), audio (`E8D6`),
/// vídeo (`E714`), pdf (`E8A5`), carpeta (`E8B7`, si el nombre acaba en `/` o `\`) y
/// genérico (`E7C3`) para el resto. No distingue mayúsculas en la extensión.
pub fn file_glyph(name: &str) -> &'static str {
    let trimmed = name.trim_end();
    if trimmed.ends_with('/') || trimmed.ends_with('\\') {
        return GLYPH_FOLDER;
    }
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let Some((_, ext)) = base.rsplit_once('.') else {
        return GLYPH_FILE;
    };
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "ico" | "svg"
        | "avif" | "heic" => GLYPH_IMAGE,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" | "aiff" => GLYPH_AUDIO,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg" | "ts" => {
            GLYPH_VIDEO
        }
        "pdf" => GLYPH_PDF,
        _ => GLYPH_FILE,
    }
}

/// Pinta una lista de archivos con scroll vertical: ficha con glifo por extensión, nombre
/// a 12.5/600 (recortado por el inicio si es una ruta), detalle a 10.5 atenuado y
/// separador `theme.line`. Para resaltar hover usa [`draw_file_list_state`].
pub fn draw_file_list(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    files: &[FileRow<'_>],
    scroll: f32,
) -> Result<FileListLayout> {
    draw_file_list_state(painter, theme, rect, files, scroll, None)
}

/// Igual que [`draw_file_list`], con índice de fila bajo el cursor (`hover`).
/// Cada fila es estilo gestor de archivos: ficha con glifo por tipo, nombre 13/600,
/// tamaño opcional alineado a la derecha (`FileRow::right`) y detalle 11 atenuado.
pub fn draw_file_list_state(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    files: &[FileRow<'_>],
    scroll: f32,
    hover: Option<usize>,
) -> Result<FileListLayout> {
    let content_h = files.len() as f32 * FILE_ROW_H;
    if rect.w <= 0.0
        || rect.h <= 0.0
        || !rect.w.is_finite()
        || !rect.h.is_finite()
        || files.is_empty()
    {
        return Ok(FileListLayout {
            content_h,
            visible_rows: 0,
            scroll: clamp_scroll(scroll, content_h, rect.h),
        });
    }
    let scroll = clamp_scroll(scroll, content_h, rect.h);
    let row_w = (rect.w - SCROLLBAR_GUTTER).max(0.0);
    let (first, last) = visible_rows_range(scroll, FILE_ROW_H, rect.h, files.len());
    let mut visible_rows = 0;
    painter.push_clip(rect);
    for (index, file) in files.iter().enumerate().take(last).skip(first) {
        let top = rect.y - scroll + index as f32 * FILE_ROW_H;
        let row = Rect::new(rect.x, top, row_w, FILE_ROW_H);
        let hovered = hover == Some(index);
        if file.selected {
            painter.rounded_rect(row, 9.0, theme.accent.with_alpha(26))?;
        } else if hovered {
            painter.rounded_rect(row, 9.0, theme.glass_hover)?;
        }
        let badge = Rect::new(row.x + 5.0, top + 6.0, 30.0, 30.0);
        painter.rounded_rect(badge, 8.0, theme.glass_strong)?;
        let glyph = file.glyph.unwrap_or_else(|| file_glyph(file.name));
        let glyph_color = if file.selected || hovered {
            theme.text
        } else {
            theme.muted
        };
        painter.icon(glyph, badge, 15.0, glyph_color, Align::Center)?;
        let text_x = row.x + 44.0;
        let right_edge = row.x + row_w - 8.0;
        let right_text = file.right.map(str::trim).filter(|text| !text.is_empty());
        let right_max = (row_w - 44.0 - 8.0 - 32.0).max(0.0);
        let right_w = right_text
            .map(|text| measure(painter, text, 11.5, 500, true).min(right_max))
            .unwrap_or(0.0);
        let reserve = if right_w > 0.0 { right_w + 10.0 } else { 0.0 };
        let text_w = (right_edge - text_x - reserve).max(0.0);
        let name = fit_end(painter, file.name, 13.0, 600, false, text_w);
        painter.text(
            &name,
            Rect::new(text_x, top + 4.0, text_w, 17.0),
            TextStyle::new(13.0, 600, theme.text, Align::Left),
        )?;
        if let Some(right) = right_text
            && right_w > 0.0
            && text_w > 0.0
        {
            let fitted = fit_start(painter, right, 11.5, 500, true, right_w);
            painter.text(
                &fitted,
                Rect::new(right_edge - right_w, top + 4.0, right_w, 17.0),
                TextStyle::mono(11.5, 500, theme.muted, Align::Right),
            )?;
        }
        if !file.detail.is_empty() && text_w > 0.0 {
            let detail_w = (right_edge - text_x).max(0.0);
            let detail = fit_start(painter, file.detail, 11.0, 400, false, detail_w);
            painter.text(
                &detail,
                Rect::new(text_x, top + 22.0, detail_w, 15.0),
                TextStyle::new(11.0, 400, theme.muted, Align::Left),
            )?;
        }
        painter.hline(
            text_x,
            top + FILE_ROW_H - 0.5,
            (right_edge - text_x).max(0.0),
            1.0,
            theme.line,
        )?;
        visible_rows += 1;
    }
    painter.pop_clip();
    draw_scrollbar(painter, theme, rect, content_h, scroll)?;
    Ok(FileListLayout {
        content_h,
        visible_rows,
        scroll,
    })
}

// ---------------------------------------------------------------------------
// ColorSwatch y PaletteGrid
// ---------------------------------------------------------------------------

/// Muestra de color con etiqueta y hex opcionales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSwatch<'a> {
    pub color: Rgba,
    /// Etiqueta bajo la muestra (12/600).
    pub label: Option<&'a str>,
    /// Hex bajo la muestra, en monoespaciada (11 atenuado).
    pub hex: Option<&'a str>,
    /// Fuerza un borde aunque el color sea oscuro y opaco.
    pub border_needed: bool,
}

impl<'a> ColorSwatch<'a> {
    /// Muestra de `color` sin textos.
    pub fn new(color: Rgba) -> Self {
        Self {
            color,
            label: None,
            hex: None,
            border_needed: false,
        }
    }
}

/// Verdadero si la muestra necesita borde para distinguirse del fondo: colores claros
/// (luminancia >= 0.55) o traslúcidos (alfa < 230).
pub fn swatch_needs_border(color: Rgba) -> bool {
    color.luminance() >= 0.55 || color.3 < 230
}

fn swatch_border_color(theme: &Theme, color: Rgba) -> Rgba {
    if color.luminance() >= 0.55 {
        Rgba(0, 0, 0, 46)
    } else if theme.is_light {
        theme.border
    } else {
        Rgba(255, 255, 255, 46)
    }
}

/// Bloque redondeado (radio 12) de una muestra de color, con borde automático si el
/// color es claro o traslúcido, y etiqueta/hex opcionales debajo. Si hay textos, el
/// cuadrado ocupa la parte superior de `rect` y los textos van en la inferior.
pub fn draw_color_swatch(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    swatch: &ColorSwatch<'_>,
) -> Result<()> {
    if rect.w <= 4.0 || rect.h <= 4.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(());
    }
    let label_h = if swatch.label.is_some() { 17.0 } else { 0.0 };
    let hex_h = if swatch.hex.is_some() { 14.0 } else { 0.0 };
    let text_gap = if label_h > 0.0 || hex_h > 0.0 {
        4.0
    } else {
        0.0
    };
    let swatch_h = (rect.h - label_h - hex_h - text_gap).max(8.0);
    let block = Rect::new(rect.x, rect.y, rect.w, swatch_h);
    let radius = 12.0_f32.min(block.w / 2.0).min(block.h / 2.0);
    painter.rounded_rect(block, radius, swatch.color)?;
    if swatch.border_needed || swatch_needs_border(swatch.color) {
        painter.round_rect_stroke(block, radius, 1.0, swatch_border_color(theme, swatch.color))?;
    }
    let mut y = rect.y + swatch_h + text_gap;
    if let Some(label) = swatch.label {
        let fitted = fit_start(painter, label, 12.0, 600, false, rect.w);
        painter.text(
            &fitted,
            Rect::new(rect.x, y, rect.w, label_h),
            TextStyle::new(12.0, 600, theme.text, Align::Left),
        )?;
        y += label_h;
    }
    if let Some(hex) = swatch.hex {
        let fitted = fit_start(painter, hex, 11.0, 400, true, rect.w);
        painter.text(
            &fitted,
            Rect::new(rect.x, y, rect.w, hex_h),
            TextStyle::mono(11.0, 400, theme.muted, Align::Left),
        )?;
    }
    Ok(())
}

/// Altura total de [`draw_palette_grid`] para `count` muestras, `width` DIP y `cols`
/// columnas: `filas * alto_muestra + (filas - 1) * 8`.
pub fn palette_grid_height(count: usize, width: f32, cols: usize) -> f32 {
    if count == 0 || cols == 0 || !width.is_finite() || width <= 4.0 {
        return 0.0;
    }
    let cols = cols.min(count);
    let gap = 8.0;
    let cell_w = ((width - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
    let tile_h = (cell_w * 0.62).clamp(44.0, 86.0);
    let rows = count.div_ceil(cols);
    rows as f32 * tile_h + (rows as f32 - 1.0) * gap
}

/// Pinta una rejilla de muestras de paleta: cada celda es un bloque redondeado del color
/// con una ficha translúcida al pie que reúne el hex (mono), el porcentaje y una barra
/// fina de proporción, en tinta legible según la luminancia. `swatches` es
/// `(color, hex, porcentaje 0..=100)`. Devuelve la altura usada.
pub fn draw_palette_grid(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    swatches: &[(Rgba, String, f32)],
    cols: usize,
) -> Result<f32> {
    if swatches.is_empty() || cols == 0 || rect.w <= 4.0 || !rect.w.is_finite() {
        return Ok(0.0);
    }
    let cols = cols.min(swatches.len());
    let gap = 8.0;
    let cell_w = ((rect.w - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
    let tile_h = (cell_w * 0.62).clamp(44.0, 86.0);
    let rows = swatches.len().div_ceil(cols);
    let total_h = rows as f32 * tile_h + (rows as f32 - 1.0) * gap;
    for (index, (color, hex, percent)) in swatches.iter().enumerate() {
        let row = index / cols;
        let col = index % cols;
        let cell = Rect::new(
            rect.x + col as f32 * (cell_w + gap),
            rect.y + row as f32 * (tile_h + gap),
            cell_w,
            tile_h,
        );
        let radius = 11.0_f32.min(cell.w / 2.0).min(cell.h / 2.0);
        painter.rounded_rect(cell, radius, *color)?;
        if swatch_needs_border(*color) {
            painter.round_rect_stroke(cell, radius, 1.0, swatch_border_color(theme, *color))?;
        }
        let ink = color.readable_ink();
        let percent_value = if percent.is_finite() {
            percent.clamp(0.0, 100.0)
        } else {
            0.0
        };
        // Pie de la muestra: ficha translúcida para asegurar contraste de etiquetas y
        // barra de proporción con el porcentaje.
        let pad = 7.0_f32.min(cell.w * 0.08);
        let pill_h = 22.0_f32.min((cell.h - 8.0).max(14.0));
        let pill = Rect::new(
            cell.x + 4.0,
            cell.y + cell.h - pill_h - 4.0,
            (cell.w - 8.0).max(0.0),
            pill_h,
        );
        if pill.w > 8.0 && pill.h > 8.0 {
            let scrim = if ink.0 > 127 {
                Rgba(0, 0, 0, 54)
            } else {
                Rgba(255, 255, 255, 72)
            };
            painter.rounded_rect(pill, (pill_h * 0.32).min(8.0), scrim)?;
        }
        let text_h = 13.0_f32.min((pill.h - 7.0).max(8.0));
        let text_y = pill.y + 3.0;
        let percent_text = format!("{} %", percent_value.round() as i32);
        let pill_inner_w = (pill.w - pad * 2.0).max(0.0);
        let percent_w = measure(painter, &percent_text, 10.5, 700, false).min(pill_inner_w * 0.45);
        if percent_w > 0.0 && pill_inner_w > 0.0 {
            let fitted = fit_start(painter, &percent_text, 10.5, 700, false, percent_w);
            painter.text(
                &fitted,
                Rect::new(
                    pill.x + pill.w - pad - percent_w,
                    text_y,
                    percent_w + 1.0,
                    text_h,
                ),
                TextStyle::new(10.5, 700, ink, Align::Right),
            )?;
        }
        let percent_gap = if percent_w > 0.0 { 5.0 } else { 0.0 };
        let hex_max = (pill_inner_w - percent_w - percent_gap).max(0.0);
        if !hex.is_empty() && hex_max > 0.0 {
            let hex_text = fit_start(painter, hex, 10.5, 600, true, hex_max);
            painter.text(
                &hex_text,
                Rect::new(pill.x + pad, text_y, hex_max, text_h),
                TextStyle::mono(10.5, 600, ink, Align::Left),
            )?;
        }
        let bar_pad = 6.0;
        let bar = Rect::new(
            pill.x + bar_pad,
            pill.y + pill.h - 5.5,
            (pill.w - bar_pad * 2.0).max(0.0),
            2.5,
        );
        if bar.w > 6.0 {
            painter.rounded_rect(bar, 1.25, ink.with_alpha(60))?;
            let fill = (bar.w * (percent_value / 100.0))
                .max(if percent_value > 0.0 { 2.5 } else { 0.0 })
                .min(bar.w);
            if fill > 0.0 {
                painter.rounded_rect(
                    Rect::new(bar.x, bar.y, fill, bar.h),
                    1.25,
                    ink.with_alpha(220),
                )?;
            }
        }
    }
    Ok(total_h)
}

// ---------------------------------------------------------------------------
// EmptyState
// ---------------------------------------------------------------------------

/// Estado vacío centrado: glifo tenue, título, descripción envuelta y acción opcional.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EmptyState<'a> {
    /// Glifo de icono (Segoe Fluent Icons/MDL2), p. ej. `GLYPH_FILE`.
    pub glyph: &'a str,
    pub title: &'a str,
    /// Descripción envuelta (hasta 3 líneas, ancho máximo 360 DIP).
    pub description: &'a str,
    /// Texto del botón de acción opcional; el panel registra su región con `action_rect`.
    pub action_label: Option<&'a str>,
}

/// Resultado del layout de [`draw_empty_state`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EmptyStateLayout {
    /// Alto del bloque dibujado.
    pub content_h: f32,
    /// Rectángulo del botón de acción (si lo hay) para registrar la región de clic.
    pub action_rect: Option<Rect>,
}

/// Pinta un estado vacío centrado en `rect`.
pub fn draw_empty_state(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    state: &EmptyState<'_>,
) -> Result<EmptyStateLayout> {
    if rect.w <= 8.0 || rect.h <= 8.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return Ok(EmptyStateLayout::default());
    }
    let max_text_w = (rect.w - 32.0).clamp(0.0, 360.0);
    let center_x = rect.x + rect.w / 2.0;
    let description_lines = wrap_text(painter, state.description, 11.5, 400, false, max_text_w, 3);
    let has_glyph = !state.glyph.is_empty();
    let has_title = !state.title.is_empty();
    let has_desc = !description_lines.is_empty();
    let has_action = state.action_label.is_some();
    let icon_h = if has_glyph { 30.0 } else { 0.0 };
    let title_h = if has_title { 19.0 } else { 0.0 };
    let desc_h = description_lines.len() as f32 * 16.0;
    let action_h = if has_action { 30.0 } else { 0.0 };
    let gap_title = if has_glyph && has_title { 8.0 } else { 0.0 };
    let gap_desc = if (has_glyph || has_title) && has_desc {
        4.0
    } else {
        0.0
    };
    let gap_action = if (has_glyph || has_title || has_desc) && has_action {
        12.0
    } else {
        0.0
    };
    let total = icon_h + gap_title + title_h + gap_desc + desc_h + gap_action + action_h;
    let text_w = max_text_w.max(1.0);
    let text_x = center_x - text_w / 2.0;
    let mut y = rect.y + ((rect.h - total) * 0.5).max(0.0);
    if has_glyph {
        painter.icon(
            state.glyph,
            Rect::new(center_x - 20.0, y, 40.0, icon_h),
            28.0,
            theme.muted_faint,
            Align::Center,
        )?;
        y += icon_h + gap_title;
    }
    if has_title {
        let title = fit_start(painter, state.title, 13.5, 600, false, max_text_w);
        painter.text(
            &title,
            Rect::new(text_x, y, text_w, title_h),
            TextStyle::new(13.5, 600, theme.text, Align::Center),
        )?;
        y += title_h + gap_desc;
    }
    for line in &description_lines {
        painter.text(
            line,
            Rect::new(text_x, y, text_w, 16.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Center),
        )?;
        y += 16.0;
    }
    let mut action_rect = None;
    if let Some(label) = state.action_label {
        y += gap_action;
        let label_w = painter.measure_text(label, 12.0, 600);
        let width = (label_w + 28.0).clamp(72.0, text_w.max(72.0)).min(rect.w);
        let button = Rect::new(center_x - width / 2.0, y, width, 30.0);
        painter.rounded_rect(button, 15.0, theme.accent)?;
        let fitted = fit_start(painter, label, 12.0, 600, false, (width - 16.0).max(0.0));
        painter.text(
            &fitted,
            button,
            TextStyle::new(12.0, 600, theme.on_accent, Align::Center),
        )?;
        action_rect = Some(button);
    }
    Ok(EmptyStateLayout {
        content_h: total,
        action_rect,
    })
}

// ---------------------------------------------------------------------------
// InlineBanner
// ---------------------------------------------------------------------------

/// Tipo de aviso en línea.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BannerKind {
    Info,
    Success,
    Warning,
    Danger,
}

/// Color de acento de cada tipo de aviso en el tema dado (legible sobre claro y oscuro).
pub fn banner_color(theme: &Theme, kind: BannerKind) -> Rgba {
    match kind {
        BannerKind::Info => theme.info(),
        BannerKind::Success => theme.success(),
        BannerKind::Warning => theme.warning(),
        BannerKind::Danger => theme.danger,
    }
}

/// Glifo de icono (Segoe Fluent Icons / MDL2) de cada tipo de aviso.
pub fn banner_glyph(kind: BannerKind) -> &'static str {
    match kind {
        BannerKind::Info => "\u{E946}",
        BannerKind::Success => "\u{E73E}",
        BannerKind::Warning => "\u{E7BA}",
        BannerKind::Danger => "\u{E783}",
    }
}

/// Pinta un aviso en línea con el ancho de `rect`: fondo del color del tipo al 10 %,
/// borde tenue, icono y texto envuelto en hasta 3 líneas. El alto se calcula solo
/// (`rect.h` se ignora) y se devuelve el alto usado.
pub fn draw_banner(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    kind: BannerKind,
    text: &str,
) -> Result<f32> {
    if rect.w <= 24.0 || !rect.w.is_finite() {
        return Ok(0.0);
    }
    let color = banner_color(theme, kind);
    let pad_x = 12.0;
    let pad_y = 9.0;
    let icon_w = 18.0;
    let gap = 8.0;
    let text_x = rect.x + pad_x + icon_w + gap;
    let text_w = (rect.x + rect.w - pad_x - text_x).max(0.0);
    let mut lines = wrap_text(painter, text, 11.75, 500, false, text_w, 3);
    if lines.is_empty() {
        lines.push(String::new());
    }
    let line_h = 16.5;
    let height = (pad_y * 2.0 + lines.len() as f32 * line_h).max(34.0);
    let background = Rect::new(rect.x, rect.y, rect.w, height);
    let radius = 10.0_f32.min(height / 2.0);
    painter.rounded_rect(background, radius, color.with_alpha(26))?;
    painter.round_rect_stroke(background, radius, 1.0, color.with_alpha(64))?;
    painter.icon(
        banner_glyph(kind),
        Rect::new(rect.x + pad_x, rect.y + pad_y, icon_w, 16.0),
        16.0,
        color,
        Align::Left,
    )?;
    for (index, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        painter.text(
            line,
            Rect::new(
                text_x,
                rect.y + pad_y + index as f32 * line_h,
                text_w,
                line_h,
            ),
            TextStyle::new(11.75, 500, theme.text, Align::Left),
        )?;
    }
    Ok(height)
}

#[cfg(test)]
#[path = "../tests/unit/kit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/kit_demo_tests.rs"]
mod demo_tests;

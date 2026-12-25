//! Historial acotado de muestras por métrica para las mini gráficas del panel.

use std::collections::VecDeque;

use dux_contracts::metrics::{MetricKind, MetricSample};

use crate::METRIC_ORDER;

/// Número máximo de muestras guardadas por métrica.
pub const HISTORY_LEN: usize = 40;

/// Serie de las últimas [`HISTORY_LEN`] muestras finitas de cada métrica, en orden
/// cronológico (la más antigua delante y la más reciente detrás).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    series: [VecDeque<f32>; METRIC_ORDER.len()],
}

fn index(kind: MetricKind) -> usize {
    METRIC_ORDER
        .iter()
        .position(|item| *item == kind)
        .unwrap_or(0)
}

impl History {
    /// Registra una muestra; ignora `None`, NaN e infinitos. Al superar el límite
    /// descarta la muestra más antigua.
    pub fn push(&mut self, kind: MetricKind, value: Option<f32>) {
        let Some(value) = value.filter(|value| value.is_finite()) else {
            return;
        };
        let series = &mut self.series[index(kind)];
        if series.len() >= HISTORY_LEN {
            series.pop_front();
        }
        series.push_back(value);
    }

    /// Registra las muestras con dato de una lectura del monitor.
    pub fn push_samples(&mut self, samples: &[MetricSample]) {
        for sample in samples {
            self.push(sample.kind, sample.value);
        }
    }

    /// Serie de una métrica de la más antigua a la más reciente.
    pub fn values(&self, kind: MetricKind) -> &VecDeque<f32> {
        &self.series[index(kind)]
    }

    pub fn len(&self, kind: MetricKind) -> usize {
        self.values(kind).len()
    }

    pub fn is_empty(&self, kind: MetricKind) -> bool {
        self.values(kind).is_empty()
    }

    pub fn clear(&mut self) {
        for series in &mut self.series {
            series.clear();
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/history_tests.rs"]
mod tests;

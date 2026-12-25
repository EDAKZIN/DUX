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
mod tests {
    use super::*;

    #[test]
    fn historial_acotado_y_en_orden() {
        let mut history = History::default();
        assert!(history.is_empty(MetricKind::CpuUsage));
        for value in 0..60 {
            history.push(MetricKind::CpuUsage, Some(value as f32));
        }
        assert_eq!(history.len(MetricKind::CpuUsage), HISTORY_LEN);
        let values = history.values(MetricKind::CpuUsage);
        assert_eq!(values.len(), HISTORY_LEN);
        // Se conservan las 40 más recientes, de la más antigua a la más nueva.
        assert_eq!(values.front().copied(), Some(20.0));
        assert_eq!(values.back().copied(), Some(59.0));
        assert_eq!(values[0], 20.0);
        assert_eq!(values[39], 59.0);
    }

    #[test]
    fn ignora_none_nan_e_infinitos_y_separa_metricas() {
        let mut history = History::default();
        history.push(MetricKind::CpuUsage, None);
        history.push(MetricKind::CpuUsage, Some(f32::NAN));
        history.push(MetricKind::CpuUsage, Some(f32::INFINITY));
        history.push(MetricKind::CpuUsage, Some(f32::NEG_INFINITY));
        assert!(history.is_empty(MetricKind::CpuUsage));

        history.push(MetricKind::CpuUsage, Some(10.0));
        history.push(MetricKind::RamUsage, Some(50.0));
        history.push(MetricKind::CpuUsage, Some(20.0));
        let cpu: Vec<f32> = history
            .values(MetricKind::CpuUsage)
            .iter()
            .copied()
            .collect();
        let ram: Vec<f32> = history
            .values(MetricKind::RamUsage)
            .iter()
            .copied()
            .collect();
        assert_eq!(cpu, vec![10.0, 20.0]);
        assert_eq!(ram, vec![50.0]);
        assert!(history.is_empty(MetricKind::GpuUsage));

        history.clear();
        assert!(history.is_empty(MetricKind::CpuUsage));
        assert!(history.is_empty(MetricKind::RamUsage));
    }

    #[test]
    fn push_samples_toma_solo_las_finitas() {
        let mut history = History::default();
        let samples = [
            MetricSample::new(MetricKind::CpuUsage, Some(42.0), "%"),
            MetricSample::new(MetricKind::GpuUsage, Some(41.0), "%"),
            MetricSample::new(MetricKind::Fps, None, "FPS"),
            MetricSample::new(MetricKind::GpuUsage, Some(f32::NAN), "%"),
        ];
        history.push_samples(&samples);
        let cpu: Vec<f32> = history
            .values(MetricKind::CpuUsage)
            .iter()
            .copied()
            .collect();
        let gpu: Vec<f32> = history
            .values(MetricKind::GpuUsage)
            .iter()
            .copied()
            .collect();
        assert_eq!(cpu, vec![42.0]);
        assert_eq!(gpu, vec![41.0]);
        assert!(history.is_empty(MetricKind::Fps));
    }
}

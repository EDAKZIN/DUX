//! Imprime una muestra real de los sensores de esta máquina y el tiempo de `sample()`.

use std::time::{Duration, Instant};

use dux_contracts::metrics::{MetricKind, MetricSample, MetricsProvider};
use dux_sensors::WindowsSensors;

fn print_samples(samples: &[MetricSample]) {
    for sample in samples {
        let value = match (sample.kind, sample.value) {
            // El uptime llega en segundos; se muestra también en horas y minutos.
            (MetricKind::Uptime, Some(seconds)) => {
                let secs = seconds.max(0.0) as u64;
                format!(
                    "{seconds:.1} s ({} h {} min)",
                    secs / 3600,
                    (secs % 3600) / 60
                )
            }
            (_, Some(value)) if sample.unit.is_empty() => format!("{value:.2}"),
            (_, Some(value)) => format!("{value:.2} {}", sample.unit),
            (_, None) if sample.unit.is_empty() => "N/D".to_string(),
            (_, None) => format!("N/D ({})", sample.unit),
        };
        let detail = sample
            .detail
            .as_deref()
            .map(|detail| format!(" [{detail}]"))
            .unwrap_or_default();
        println!("{:?}: {value}{detail}", sample.kind);
    }
}

fn main() {
    let sensors = match WindowsSensors::new() {
        Ok(sensors) => sensors,
        Err(error) => {
            eprintln!("no se pudieron crear los sensores: {error}");
            return;
        }
    };

    // Primera muestra: fija las referencias (CPU y red); sus tasas de red son 0.0.
    let start_first = Instant::now();
    let first = sensors.sample();
    let first_elapsed = start_first.elapsed();
    println!(
        "primera muestra ({} muestras, {:.2} ms):",
        first.len(),
        first_elapsed.as_secs_f64() * 1000.0
    );
    print_samples(&first);

    // Espera a que el hilo `dux-ping` haga su primera medición y actualice la caché.
    std::thread::sleep(Duration::from_millis(1200));

    let start = Instant::now();
    let samples = sensors.sample();
    let elapsed = start.elapsed();
    println!("segunda muestra:");
    print_samples(&samples);
    println!(
        "tiempo de sample(): {:.2} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}

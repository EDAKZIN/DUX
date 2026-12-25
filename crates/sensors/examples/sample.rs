//! Imprime una muestra real de los sensores de esta máquina y el tiempo de `sample()`.

use std::time::{Duration, Instant};

use dux_contracts::metrics::MetricsProvider;
use dux_sensors::WindowsSensors;

fn print_samples(samples: &[dux_contracts::metrics::MetricSample]) {
    for sample in samples {
        let value = match sample.value {
            Some(value) if sample.unit.is_empty() => format!("{value:.2}"),
            Some(value) => format!("{value:.2} {}", sample.unit),
            None if sample.unit.is_empty() => "N/D".to_string(),
            None => format!("N/D ({})", sample.unit),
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

    std::thread::sleep(Duration::from_millis(500));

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

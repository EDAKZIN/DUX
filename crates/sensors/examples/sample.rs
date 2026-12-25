//! Imprime una muestra real de los sensores de esta máquina y el tiempo de `sample()`.

use std::time::{Duration, Instant};

use dux_contracts::metrics::MetricsProvider;
use dux_sensors::WindowsSensors;

fn main() {
    let sensors = match WindowsSensors::new() {
        Ok(sensors) => sensors,
        Err(error) => {
            eprintln!("no se pudieron crear los sensores: {error}");
            return;
        }
    };

    // Primera muestra: fija la referencia de tiempos de CPU.
    let _ = sensors.sample();
    std::thread::sleep(Duration::from_millis(500));

    let start = Instant::now();
    let samples = sensors.sample();
    let elapsed = start.elapsed();

    for sample in &samples {
        let value = match sample.value {
            Some(value) => format!("{value:.2} {}", sample.unit),
            None => format!("N/D ({})", sample.unit),
        };
        let detail = sample
            .detail
            .as_deref()
            .map(|detail| format!(" [{detail}]"))
            .unwrap_or_default();
        println!("{:?}: {value}{detail}", sample.kind);
    }
    println!(
        "tiempo de sample(): {:.2} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}

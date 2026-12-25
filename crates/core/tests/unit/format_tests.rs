use super::*;

#[test]
fn bytes_legibles() {
    assert_eq!(human_bytes(0), "0 B");
    assert_eq!(human_bytes(1023), "1023 B");
    assert_eq!(human_bytes(1024), "1 KB");
    assert_eq!(human_bytes(1536), "1.5 KB");
    assert_eq!(human_bytes(1_572_864), "1.5 MB");
    assert_eq!(human_bytes(1_500_000), "1.4 MB");
    assert_eq!(human_bytes(10 * 1024 * 1024), "10 MB");
    assert_eq!(human_bytes(1024 * 1024 - 1), "1 MB");
    assert_eq!(human_bytes(1024 * 1024 * 1024), "1 GB");
    assert_eq!(human_bytes(1024 * 1024 * 1024 * 1024), "1 TB");
    assert_eq!(human_bytes(1024 * 1024 * 1024 * 1024 * 1024), "1 PB");
    assert_eq!(human_bytes(u64::MAX), "16 EB");
}

#[test]
fn duraciones_legibles() {
    assert_eq!(human_duration(0.0), "0 s");
    assert_eq!(human_duration(-5.0), "0 s");
    assert_eq!(human_duration(f64::NAN), "0 s");
    assert_eq!(human_duration(12.0), "12 s");
    assert_eq!(human_duration(59.4), "59 s");
    assert_eq!(human_duration(59.6), "1 min 00 s");
    assert_eq!(human_duration(60.0), "1 min 00 s");
    assert_eq!(human_duration(65.0), "1 min 05 s");
    assert_eq!(human_duration(185.0), "3 min 05 s");
    assert_eq!(human_duration(3600.0), "1 h 00 min");
    assert_eq!(human_duration(3725.0), "1 h 02 min");
    assert_eq!(human_duration(90061.0), "25 h 01 min");
}

#[test]
fn velocidades_legibles() {
    assert_eq!(human_speed(0.0), "0 B/s");
    assert_eq!(human_speed(-1.0), "0 B/s");
    assert_eq!(human_speed(f64::INFINITY), "0 B/s");
    assert_eq!(human_speed(512.0), "512 B/s");
    assert_eq!(human_speed(1536.0), "1.5 KB/s");
    assert_eq!(human_speed(2_500_000.0), "2.4 MB/s");
}

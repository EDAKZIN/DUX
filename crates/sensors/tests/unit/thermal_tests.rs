use super::*;
use std::fs::FileTimes;
use std::time::UNIX_EPOCH;

fn archivo_temporal(
    nombre: &str,
    contenido: &str,
    modificado: SystemTime,
) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "dux-sensors-thermal-{nombre}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(HELPER_TEMP_FILE);
    fs::write(&path, contenido).unwrap();
    let archivo = fs::OpenOptions::new().write(true).open(&path).unwrap();
    archivo
        .set_times(FileTimes::new().set_modified(modificado))
        .unwrap();
    (dir, path)
}

#[test]
fn parsea_y_valida_el_archivo_del_helper() {
    assert_eq!(parse_helper_celsius("64.9\n"), Some(64.9));
    assert_eq!(parse_helper_celsius(" 65 \r\n"), Some(65.0));
    assert_eq!(parse_helper_celsius("64,5\n"), Some(64.5));
    assert_eq!(parse_helper_celsius("-12.5"), Some(-12.5));
    assert_eq!(parse_helper_celsius("64.9\nsegunda linea"), Some(64.9));
    // Límites plausibles incluidos.
    assert_eq!(parse_helper_celsius("-40"), Some(-40.0));
    assert_eq!(parse_helper_celsius("150"), Some(150.0));
    // Fuera de rango, no numéricos o no finitos.
    assert_eq!(parse_helper_celsius("-40.1"), None);
    assert_eq!(parse_helper_celsius("150.1"), None);
    assert_eq!(parse_helper_celsius(""), None);
    assert_eq!(parse_helper_celsius("  \n"), None);
    assert_eq!(parse_helper_celsius("64.9 C"), None);
    assert_eq!(parse_helper_celsius("NaN"), None);
    assert_eq!(parse_helper_celsius("inf"), None);
    assert_eq!(parse_helper_celsius("-inf"), None);
    assert_eq!(parse_helper_celsius("0x41"), None);
}

#[test]
fn acepta_solo_archivos_frescos_por_mtime() {
    let ahora = SystemTime::now();
    let (dir_fresco, fresco) =
        archivo_temporal("fresco", "58.2\n", ahora - Duration::from_secs(9));
    assert_eq!(read_helper_celsius_at(&fresco, ahora), Some(58.2));
    // Justo en el límite de 10 s todavía vale.
    let (dir_limite, limite) = archivo_temporal("limite", "61.0\n", ahora - HELPER_MAX_AGE);
    assert_eq!(read_helper_celsius_at(&limite, ahora), Some(61.0));
    // Más viejo que 10 s: el helper se considera muerto.
    let (dir_viejo, viejo) = archivo_temporal(
        "viejo",
        "70.0\n",
        ahora - HELPER_MAX_AGE - Duration::from_millis(1),
    );
    assert_eq!(read_helper_celsius_at(&viejo, ahora), None);
    // Un mtime en el futuro (reloj desajustado) se considera fresco.
    let (dir_futuro, futuro) =
        archivo_temporal("futuro", "47.5\n", ahora + Duration::from_secs(60));
    assert_eq!(read_helper_celsius_at(&futuro, ahora), Some(47.5));
    // Contenido inválido o vacío aunque sea fresco.
    let (dir_invalido, invalido) = archivo_temporal("invalido", "200\n", ahora);
    assert_eq!(read_helper_celsius_at(&invalido, ahora), None);
    let (dir_vacio, vacio) = archivo_temporal("vacio", "", ahora);
    assert_eq!(read_helper_celsius_at(&vacio, ahora), None);
    // Archivo inexistente o directorio.
    let ausente = dir_fresco.join("no_existe.txt");
    assert_eq!(read_helper_celsius_at(&ausente, ahora), None);
    assert_eq!(read_helper_celsius_at(&dir_fresco, ahora), None);

    let _ = fs::remove_dir_all(&dir_fresco);
    let _ = fs::remove_dir_all(&dir_limite);
    let _ = fs::remove_dir_all(&dir_viejo);
    let _ = fs::remove_dir_all(&dir_futuro);
    let _ = fs::remove_dir_all(&dir_invalido);
    let _ = fs::remove_dir_all(&dir_vacio);
}

#[test]
fn cache_codifica_y_decodifica_centesimas() {
    assert_eq!(decode_celsius(NO_VALUE), None);
    let encoded = encode_celsius(64.35);
    assert_eq!(encoded, 6435);
    let decoded = decode_celsius(encoded).unwrap();
    assert!((decoded - 64.35).abs() < 0.001);
    assert_eq!(decode_celsius(encode_celsius(0.0)), Some(0.0));
}

#[test]
fn variante_vacia_no_da_valor() {
    let value = unsafe { VariantInit() };
    assert_eq!(unsafe { variant_to_tenths(&value) }, None);
}

/// Sonda manual: `cargo test -p dux-sensors sonda_wmi -- --ignored --nocapture`.
#[test]
#[ignore = "consulta WMI real; solo diagnostico manual"]
fn sonda_wmi_real() {
    let _com = ComScope::init();
    let result = query_thermal_zone_tenths();
    println!("WMI MSAcpi_ThermalZoneTemperature: {result:?}");
}

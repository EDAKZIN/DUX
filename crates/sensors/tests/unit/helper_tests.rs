use super::*;

#[test]
fn argumentos_entrecomillados_con_pid_y_ruta() {
    let args = helper_arguments(
        4321,
        Path::new(r"C:\Users\Alguien Con Espacios\AppData\Local\DUX\data\cpu_temp.txt"),
    );
    assert_eq!(
        args,
        r#""4321" "C:\Users\Alguien Con Espacios\AppData\Local\DUX\data\cpu_temp.txt""#
    );
}

#[test]
fn path_del_helper_en_desarrollo_o_instalado() {
    // En el repo (cargo test) debe resolver vendor/bin/lhm/cpu-temp.exe; si no existe
    // (por ejemplo en un entorno sin vendor) simplemente no debe entrar en pánico.
    if let Some(path) = cpu_temp_helper_path() {
        assert!(path.is_file());
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some(CPU_TEMP_HELPER_EXE)
        );
        assert_eq!(
            path.parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str()),
            Some(CPU_TEMP_HELPER_DIR)
        );
    }
}

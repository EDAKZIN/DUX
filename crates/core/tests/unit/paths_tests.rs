use super::*;

#[test]
fn construye_las_rutas_a_partir_de_la_raiz() {
    let paths = Paths::new(r"C:\datos\dux");
    assert_eq!(
        paths.config_file(),
        PathBuf::from(r"C:\datos\dux\config.toml")
    );
    assert_eq!(paths.data_dir(), PathBuf::from(r"C:\datos\dux\data"));
    assert_eq!(
        paths.log_file(),
        PathBuf::from(r"C:\datos\dux\logs\dux.log")
    );
    assert_eq!(
        paths.module_file("notes"),
        PathBuf::from(r"C:\datos\dux\data\notes.json")
    );
}

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::{FileItemView, FilesView, ResultView};
use dux_contracts::tool::{Category, FieldKind, RunMode, ToolError, ToolInput, ToolOutput};
use dux_core::i18n::translate;

use super::*;
use crate::SimpleContext;
use crate::image::test_util::{gradient_png, path_text, temp_dir};

fn run(input: ToolInput) -> Result<ToolOutput, ToolError> {
    let tool = HeicToJpg;
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run(&input, &ctx)
}

fn es(key: &str) -> String {
    translate("es", key)
}

fn view_items(output: &ToolOutput) -> &[FileItemView] {
    match output.view.as_ref() {
        Some(ResultView::Files(FilesView { items, folder })) => {
            assert!(folder.is_none());
            items
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
}

#[test]
fn catalogo_y_claves() {
    let tools = tools();
    assert_eq!(tools.len(), 1);
    let descriptor = tools[0].descriptor();
    assert_eq!(descriptor.id, "image.heic_to_jpg");
    assert_eq!(descriptor.categories, &[Category::Image]);
    assert_eq!(descriptor.run_mode, RunMode::Manual);
    assert!(!descriptor.custom_view);
    assert_eq!(descriptor.name_key, "tools.image.heic_to_jpg.title");
    assert_eq!(
        descriptor.description_key,
        "tools.image.heic_to_jpg.description"
    );
    assert_eq!(descriptor.fields.len(), 3);
    let file = &descriptor.fields[0];
    assert_eq!(file.key, "file");
    assert!(file.required);
    let FieldKind::File(filter) = file.kind else {
        panic!("se esperaba filtro de archivo");
    };
    assert_eq!(filter[0].name_key, "tools.image.filter.heic");
    assert_eq!(filter[0].extensions, &["heic", "heif"]);
    let quality = &descriptor.fields[1];
    assert_eq!(quality.key, "quality");
    assert_eq!(quality.default, Some("90"));
    assert!(matches!(quality.kind, FieldKind::Number));
    let output = &descriptor.fields[2];
    assert_eq!(output.key, "output");
    assert!(matches!(output.kind, FieldKind::SaveFile(_)));

    let available = crate::locale_keys();
    let mut used: BTreeSet<String> = BTreeSet::new();
    used.insert(descriptor.name_key.to_string());
    used.insert(descriptor.description_key.to_string());
    for field in descriptor.fields {
        used.insert(field.label_key.to_string());
        if let Some(hint) = field.hint_key {
            used.insert(hint.to_string());
        }
        if let Some(placeholder) = field.placeholder_key {
            used.insert(placeholder.to_string());
        }
        if let FieldKind::File(filters) | FieldKind::Files(filters) | FieldKind::SaveFile(filters) =
            field.kind
        {
            for filter in filters {
                used.insert(filter.name_key.to_string());
            }
        }
    }
    used.insert("tools.image.heic_to_jpg.out.saved".to_string());
    used.insert("tools.image.heic_to_jpg.error.decode".to_string());
    let missing: Vec<&String> = used.difference(&available).collect();
    assert!(missing.is_empty(), "claves sin documentar: {missing:?}");
}

#[test]
fn valida_extension_calidad_y_salida() {
    let dir = temp_dir("heic-validacion");
    // Extensión admitida (sin distinguir mayúsculas).
    for name in ["a.heic", "b.HEIC", "c.heif", "d.HeIf"] {
        assert!(is_heic_extension(Path::new(name)), "{name}");
    }
    for name in ["a.jpg", "a.png", "a", "a.heic.jpg", "heic"] {
        assert!(!is_heic_extension(Path::new(name)), "{name}");
    }

    // Un PNG válido no se acepta como entrada HEIC.
    let png = dir.path().join("foto.png");
    gradient_png(&png, 8, 8);
    let error = run(ToolInput::new().with("file", path_text(&png))).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(_)));

    // Archivo inexistente con extensión correcta.
    assert!(matches!(
        run(ToolInput::new().with("file", path_text(&dir.path().join("no-existe.heic")))),
        Err(ToolError::Invalid(_))
    ));

    // Calidad fuera de rango o no numérica se valida antes de decodificar.
    let fake = dir.path().join("falso.heic");
    fs::write(&fake, b"no es un HEIC").unwrap();
    for quality in ["0", "150", "-1", "abc", "1,5"] {
        let error = run(ToolInput::new()
            .with("file", path_text(&fake))
            .with("quality", quality))
        .unwrap_err();
        assert!(
            matches!(error, ToolError::Invalid(_)),
            "calidad {quality:?} debería ser inválida"
        );
    }

    // La salida no puede ser el propio archivo de entrada.
    assert!(matches!(
        run(ToolInput::new()
            .with("file", path_text(&fake))
            .with("output", path_text(&fake))),
        Err(ToolError::Invalid(_))
    ));

    // Un archivo con extensión .heic pero contenido inválido da el error humano.
    let error = run(ToolInput::new().with("file", path_text(&fake))).unwrap_err();
    let expected = es("tools.image.heic_to_jpg.error.decode");
    assert!(matches!(error, ToolError::Failed(message) if message == expected));
}

#[test]
fn transcodifica_png_simulado_a_jpg() {
    let dir = temp_dir("heic-png");
    let png_path = dir.path().join("entrada.png");
    gradient_png(&png_path, 32, 24);
    let png = fs::read(&png_path).unwrap();
    assert!(png.starts_with(PNG_MAGIC));

    let (bytes, width, height) = png_to_jpeg(&png, 90).unwrap();
    assert_eq!((width, height), (32, 24));
    assert!(bytes.starts_with(&[0xFF, 0xD8, 0xFF]), "cabecera JPEG");
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (32, 24));

    // La calidad afecta al tamaño final.
    let (low, _, _) = png_to_jpeg(&png, 20).unwrap();
    let (high, _, _) = png_to_jpeg(&png, 95).unwrap();
    assert!(low.len() < high.len(), "{} vs {}", low.len(), high.len());

    // Datos que no son PNG o están vacíos se rechazan.
    assert!(png_to_jpeg(b"no es un png", 90).is_err());
    assert!(png_to_jpeg(b"", 90).is_err());
    assert!(png_to_jpeg(PNG_MAGIC, 90).is_err());
    let mut truncated = png.clone();
    truncated.truncate(png.len() / 2);
    assert!(png_to_jpeg(&truncated, 90).is_err());
}

#[test]
#[ignore = "requiere DUX_HEIC_TEST_FILE con la ruta de un .heic real"]
fn conversion_real_heic() {
    let source = std::env::var("DUX_HEIC_TEST_FILE")
        .expect("define DUX_HEIC_TEST_FILE con la ruta de un archivo .heic real");
    let source = Path::new(&source);
    assert!(source.is_file(), "no existe {}", source.display());
    let dir = temp_dir("heic-real");
    let heic = dir.path().join("muestra.heic");
    fs::copy(source, &heic).unwrap();
    let output = dir.path().join("muestra.jpg");
    let result = run(ToolInput::new()
        .with("file", path_text(&heic))
        .with("quality", "88")
        .with("output", path_text(&output)))
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let bytes = fs::read(&output).unwrap();
    assert!(bytes.starts_with(&[0xFF, 0xD8, 0xFF]));
    let image = image::load_from_memory(&bytes).unwrap();
    assert!(image.width() > 0 && image.height() > 0);
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "muestra.jpg");
    assert!(items[0].detail.contains("JPG"), "{}", items[0].detail);
    assert!(
        items[0]
            .detail
            .contains(&format!("{}×{}", image.width(), image.height()))
    );
    let text = result.text.unwrap();
    assert!(text.starts_with(&format!("{}: ", es("tools.image.heic_to_jpg.out.saved"))));
    if let Some(snap) = std::env::var_os("DUX_SNAPSHOT_DIR") {
        let folder = PathBuf::from(snap).join("image-heic");
        fs::create_dir_all(&folder).unwrap();
        let target = folder.join("ejemplo-heic.jpg");
        fs::copy(&output, &target).unwrap();
        println!("captura HEIC: {}", target.display());
    }
    println!(
        "HEIC real convertido: {}x{} px, jpg {} bytes, entrada {} bytes",
        image.width(),
        image.height(),
        bytes.len(),
        fs::metadata(&heic).unwrap().len()
    );
}

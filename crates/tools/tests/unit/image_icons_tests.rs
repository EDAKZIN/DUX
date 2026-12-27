use super::*;
use crate::image::test_util::{gradient_png, path_text, run, save_png, temp_dir};
use dux_contracts::result::{FileItemView, ResultView};
use std::io::BufReader;

fn names(files: &[std::path::PathBuf]) -> Vec<String> {
    files
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn view_items(output: &ToolOutput) -> Vec<FileItemView> {
    match output.view.as_ref() {
        Some(ResultView::Files(view)) => {
            assert_eq!(view.folder, None);
            view.items.clone()
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
}

#[test]
fn favicon_genera_ico_y_png() {
    let dir = temp_dir("favicon");
    let source = dir.path().join("origen.png");
    gradient_png(&source, 64, 32);
    let out = dir.path().join("web");
    let result = run(
        &Favicon,
        ToolInput::new()
            .with("file", path_text(&source))
            .with("output_folder", path_text(&out)),
    )
    .unwrap();
    assert_eq!(result.folder, Some(out.clone()));
    let items = view_items(&result);
    assert_eq!(
        items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        vec![
            "favicon.ico",
            "favicon-16x16.png",
            "favicon-32x32.png",
            "favicon-48x48.png"
        ]
    );
    assert!(items[0].detail.contains("ICO"));
    assert!(items[0].detail.contains("16, 32, 48 px"));
    assert!(items[1..].iter().all(|item| item.detail.contains("PNG")));
    assert!(items[1].detail.contains("16×16 px"));
    assert!(items[3].detail.contains("48×48 px"));
    assert!(items.iter().all(|item| item.glyph.is_none()));
    for (item, path) in items.iter().zip(result.files.iter()) {
        assert!(
            item.detail
                .contains(&human_bytes(fs::metadata(path).unwrap().len()))
        );
    }
    for (path, size) in result.files[1..].iter().zip([16u32, 32, 48]) {
        let image = image::open(path).unwrap();
        assert_eq!((image.width(), image.height()), (size, size));
    }
    let icon =
        ico::IconDir::read(BufReader::new(fs::File::open(&result.files[0]).unwrap())).unwrap();
    let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
    assert_eq!(sizes, vec![16, 32, 48]);
    let first = icon.entries()[0].decode().unwrap();
    assert_eq!((first.width(), first.height()), (16, 16));
    let text = result.text.unwrap();
    assert!(text.contains("favicon.ico"));
    assert!(text.contains("favicon-48x48.png"));

    // Sin carpeta de salida: junto a la imagen de origen.
    let sub = dir.path().join("sub");
    fs::create_dir_all(&sub).unwrap();
    let local = sub.join("local.png");
    gradient_png(&local, 20, 20);
    let result = run(&Favicon, ToolInput::new().with("file", path_text(&local))).unwrap();
    assert_eq!(result.folder, Some(sub.clone()));
    assert!(sub.join("favicon.ico").exists());

    assert!(matches!(
        run(
            &Favicon,
            ToolInput::new().with("file", path_text(&dir.path().join("no.png")))
        ),
        Err(ToolError::Invalid(_))
    ));
    let falso = dir.path().join("falso.png");
    fs::write(&falso, b"no imagen").unwrap();
    assert!(matches!(
        run(&Favicon, ToolInput::new().with("file", path_text(&falso))),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn iconos_de_aplicacion_generan_png_y_app_ico() {
    let dir = temp_dir("app-icons");
    let source = dir.path().join("marca.png");
    gradient_png(&source, 300, 200);
    let out = dir.path().join("iconos");
    let result = run(
        &AppIcons,
        ToolInput::new()
            .with("file", path_text(&source))
            .with("output_folder", path_text(&out)),
    )
    .unwrap();
    assert_eq!(result.folder, Some(out.clone()));
    let expected_png = [
        "icon-16x16.png",
        "icon-24x24.png",
        "icon-32x32.png",
        "icon-48x48.png",
        "icon-64x64.png",
        "icon-128x128.png",
        "icon-256x256.png",
    ];
    let mut expected = expected_png.to_vec();
    expected.push("app.ico");
    assert_eq!(names(&result.files), expected);
    let items = view_items(&result);
    assert_eq!(
        items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        expected
    );
    assert!(items[..7].iter().all(|item| item.detail.contains("PNG")));
    assert!(items[0].detail.contains("16×16 px"));
    assert!(items[6].detail.contains("256×256 px"));
    assert!(items[7].detail.contains("ICO"));
    assert!(items[7].detail.contains("16, 24, 32, 48, 64, 128, 256 px"));
    assert!(items.iter().all(|item| item.glyph.is_none()));
    for (path, size) in result.files[..7].iter().zip(APP_ICON_SIZES) {
        let image = image::open(path).unwrap();
        assert_eq!((image.width(), image.height()), (size, size));
    }
    let ico = &result.files[7];
    assert_eq!(ico.file_name().unwrap(), "app.ico");
    let icon = ico::IconDir::read(BufReader::new(fs::File::open(ico).unwrap())).unwrap();
    let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
    assert_eq!(sizes, vec![16, 24, 32, 48, 64, 128, 256]);
    let largest = icon
        .entries()
        .iter()
        .find(|entry| entry.width() == 256)
        .unwrap()
        .decode()
        .unwrap();
    assert_eq!((largest.width(), largest.height()), (256, 256));
    assert!(result.text.unwrap().contains("app.ico"));

    // Una imagen cuadrada pequeña no debe fallar.
    let small = dir.path().join("pequena.png");
    save_png(&DynamicImage::ImageRgb8(image::RgbImage::new(8, 8)), &small);
    let result = run(
        &AppIcons,
        ToolInput::new()
            .with("file", path_text(&small))
            .with("output_folder", path_text(&dir.path().join("mini"))),
    )
    .unwrap();
    assert_eq!(result.files.len(), 8);

    assert!(matches!(
        run(
            &AppIcons,
            ToolInput::new().with("file", path_text(&dir.path().join("no.png")))
        ),
        Err(ToolError::Invalid(_))
    ));
}

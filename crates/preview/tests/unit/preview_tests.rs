use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dux_platform::gfx::{BitmapTarget, dwrite_factory};
use dux_platform::window::PanelEvent;
use dux_ui::form::VK_RIGHT;
use dux_ui::{HitMap, Region};
use image::{Rgba, RgbaImage};

use super::*;
use crate::image_view::{
    CropRect, IMAGE_CENTER, IMAGE_FIT, IMAGE_MODE_CROP, IMAGE_MODE_VIEW, IMAGE_RATIO, IMAGE_RESET,
    IMAGE_STEP, IMAGE_VIEWPORT, IMAGE_ZOOM_IN, RatioPreset,
};
use crate::media::{TIME_ACTIVE_END, TIME_ACTIVE_START, TIME_ALL, TIME_STEP};
use crate::pdf_view::{PDF_ALL, PDF_LEFT, PDF_NONE, PDF_PAGE, PDF_RIGHT, PDF_ROTATE};
use crate::timeline::{Handle, TIMELINE_ID, track_rect};

const SIZE: (f32, f32) = (1000.0, 640.0);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn init_com() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // Inicializar COM en cada prueba es inocuo si ya estaba inicializado.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn render(view: &mut PreviewView, theme: &Theme, size: (f32, f32)) -> HitMap {
    init_com();
    let target = BitmapTarget::new(size.0 as u32, size.1 as u32).expect("bitmap");
    let dwrite = dwrite_factory().expect("dwrite");
    let hits = target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, size))
        })
        .expect("dibujo");
    view.set_hits(hits.clone());
    hits
}

fn save_render(view: &mut PreviewView, theme: &Theme, path: &Path) {
    init_com();
    let target = BitmapTarget::new(SIZE.0 as u32, SIZE.1 as u32).expect("bitmap");
    let dwrite = dwrite_factory().expect("dwrite");
    let hits = target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, SIZE))
        })
        .expect("dibujo");
    view.set_hits(hits);
    target.save_png(path).expect("guardar captura");
}

fn find_region(hits: &HitMap, id: &str, extra: Option<u64>) -> Option<Region> {
    hits.regions()
        .iter()
        .rev()
        .find(|region| region.id == id && extra.is_none_or(|value| region.extra == value))
        .copied()
}

fn click(
    view: &mut PreviewView,
    theme: &Theme,
    id: &str,
    extra: Option<u64>,
) -> Vec<PreviewAction> {
    let hits = render(view, theme, SIZE);
    let region = find_region(&hits, id, extra)
        .unwrap_or_else(|| panic!("no se encontró la región {id} (extra {extra:?})"));
    let (x, y) = (
        region.rect.x + region.rect.w / 2.0,
        region.rect.y + region.rect.h / 2.0,
    );
    view.handle_panel_event(PanelEvent::Click { x, y });
    view.take_actions()
}

fn click_at(view: &mut PreviewView, theme: &Theme, x: f32, y: f32) -> Vec<PreviewAction> {
    let _ = render(view, theme, SIZE);
    view.handle_panel_event(PanelEvent::Click { x, y });
    view.take_actions()
}

fn need_sidecar(name: &str) -> Option<PathBuf> {
    let path = dux_core::sidecars::resolve(name);
    if path.is_none() {
        eprintln!("[preview] se omite la prueba: falta el sidecar {name}");
    }
    path
}

fn write_sample_png(path: &Path, w: u32, h: u32) {
    let mut image = RgbaImage::new(w, h);
    let denom_x = (w.max(2) - 1) as f32;
    let denom_y = (h.max(2) - 1) as f32;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let fx = x as f32 / denom_x;
        let fy = y as f32 / denom_y;
        *pixel = Rgba([
            (40.0 + fx * 170.0) as u8,
            (70.0 + fy * 140.0) as u8,
            (225.0 - fx * 110.0) as u8,
            255,
        ]);
    }
    // Rectángulo cálido en la esquina superior izquierda.
    for y in (h / 8)..(h / 2) {
        for x in (w / 10)..(w / 3) {
            image.put_pixel(x, y, Rgba([250, 205, 70, 255]));
        }
    }
    // Círculo claro desplazado a la derecha.
    let (cx, cy) = (w as f32 * 0.68, h as f32 * 0.58);
    let radius = w.min(h) as f32 * 0.22;
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy <= radius * radius {
                image.put_pixel(x, y, Rgba([242, 246, 252, 255]));
            }
        }
    }
    // Banda oscura inferior para distinguir recortes.
    for y in (h * 5 / 6)..h {
        for x in 0..w {
            let previous = image.get_pixel(x, y);
            image.put_pixel(
                x,
                y,
                Rgba([previous[0] / 3, previous[1] / 3, previous[2] / 3, 255]),
            );
        }
    }
    image.save(path).expect("guardar PNG de ejemplo");
}

fn write_sample_wav(path: &Path, seconds: f32, rate: u32) {
    let total = (seconds * rate as f32).round().max(1.0) as u32;
    let tau = std::f32::consts::TAU;
    let mut data = Vec::with_capacity(total as usize * 2);
    for index in 0..total {
        let t = index as f32 / rate as f32;
        let envelope = 0.35 + 0.65 * (tau * 1.5 * t).sin().abs();
        let sample = ((tau * 440.0 * t).sin() * 0.6 + (tau * 660.0 * t).sin() * 0.25) * envelope;
        let value = (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
        data.extend_from_slice(&value.to_le_bytes());
    }
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    fs::write(path, out).expect("escribir WAV de ejemplo");
}

/// PDF mínimo válido con páginas de colores y bandas para distinguirlas.
fn make_pdf(pages: &[(f32, f32)]) -> Vec<u8> {
    let palette: [(f32, f32, f32); 6] = [
        (0.85, 0.28, 0.28),
        (0.20, 0.55, 0.85),
        (0.25, 0.70, 0.45),
        (0.90, 0.65, 0.20),
        (0.55, 0.38, 0.82),
        (0.20, 0.70, 0.72),
    ];
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 3 + i * 2))
        .collect();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
    );
    for (index, (width, height)) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << >> /Contents {} 0 R >>",
                4 + index * 2
            )
            .into_bytes(),
        );
        let (r, g, b) = palette[index % palette.len()];
        let head_h = height * 0.16;
        let head_y = height - head_h;
        let band_w = width * 0.68;
        let band_h = height * 0.09;
        let band_x = (width - band_w) / 2.0;
        let band_y = height * 0.42;
        let dot = width.min(*height) * 0.24;
        let dot_x = width * 0.12;
        let dot_y = height * 0.12;
        let content = format!(
            "q 0.96 0.96 0.97 rg 0 0 {width} {height} re f Q\nq {r:.3} {g:.3} {b:.3} rg 0 {head_y:.2} {width} {head_h:.2} re f Q\nq 0.16 0.17 0.21 rg {band_x:.2} {band_y:.2} {band_w:.2} {band_h:.2} re f Q\nq {r:.3} {g:.3} {b:.3} rg {dot_x:.2} {dot_y:.2} {dot:.2} {dot:.2} re f Q\n"
        );
        objects.push(
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                content
            )
            .into_bytes(),
        );
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn make_sample_video(ffmpeg: &Path, out: &Path, seconds: f32, width: u32, height: u32) -> bool {
    let source = format!("testsrc=duration={seconds}:size={width}x{height}:rate=24");
    let target = out.to_string_lossy().into_owned();
    let status = Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            source.as_str(),
            "-pix_fmt",
            "yuv420p",
            target.as_str(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    matches!(status, Ok(status) if status.success())
}

#[test]
fn imagen_visor_y_recorte_aplican_valores() {
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("muestra.png");
    write_sample_png(&path, 640, 400);
    let theme = Theme::dark();

    // Visor sin valores aplicables: sin botón Aplicar ni modo Recortar.
    let request = PreviewRequest::new(PreviewKind::Image, &path, "Imagen de prueba");
    let mut viewer = PreviewView::new(request, true).expect("vista previa de imagen");
    let hits = render(&mut viewer, &theme, SIZE);
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    assert!(find_region(&hits, IMAGE_MODE_CROP, None).is_none());
    assert!(find_region(&hits, IMAGE_ZOOM_IN, None).is_some());
    assert!(find_region(&hits, IMAGE_VIEWPORT, None).is_some());
    assert!(find_region(&hits, CLOSE_ID, None).is_some());
    assert!(find_region(&hits, CLOSE_FOOTER_ID, None).is_some());
    assert_eq!(viewer.content.apply_state(), None);
    let _ = render(&mut viewer, &Theme::light(), SIZE);

    // Zoom y Ajustar.
    assert!(click(&mut viewer, &theme, IMAGE_ZOOM_IN, None).is_empty());
    match &viewer.content {
        Content::Image(state) => assert!(state.zoom() > 1.0),
        _ => panic!("se esperaba el modo imagen"),
    }
    let _ = render(&mut viewer, &theme, SIZE);
    match &viewer.content {
        Content::Image(state) => assert!(state.layout().is_some()),
        _ => panic!("se esperaba el modo imagen"),
    }
    let _ = click(&mut viewer, &theme, IMAGE_FIT, None);
    match &viewer.content {
        Content::Image(state) => assert!((state.zoom() - 1.0).abs() < 1e-4),
        _ => panic!("se esperaba el modo imagen"),
    }
    viewer.handle_panel_event(PanelEvent::Wheel { delta: 120 });
    viewer.handle_panel_event(PanelEvent::Wheel { delta: -240 });
    viewer.handle_panel_event(PanelEvent::MouseMove { x: 400.0, y: 300.0 });
    let _ = render(&mut viewer, &theme, SIZE);

    // Cerrar con el pie, con la X y con Escape.
    assert_eq!(
        click(&mut viewer, &theme, CLOSE_FOOTER_ID, None),
        vec![PreviewAction::Close]
    );
    assert_eq!(
        click(&mut viewer, &theme, CLOSE_ID, None),
        vec![PreviewAction::Close]
    );
    viewer.handle_panel_event(PanelEvent::Escape);
    assert_eq!(viewer.take_actions(), vec![PreviewAction::Close]);

    // Abrir y copiar ruta.
    let path_text = path.to_string_lossy().into_owned();
    assert_eq!(
        click(&mut viewer, &theme, OPEN_ID, None),
        vec![PreviewAction::Open(path_text.clone())]
    );
    assert_eq!(
        click(&mut viewer, &theme, COPY_ID, None),
        vec![PreviewAction::Copy(path_text)]
    );

    // Recorte con valores iniciales.
    let initial = PreviewValues::ImageCrop {
        x: 100,
        y: 50,
        width: 320,
        height: 200,
    };
    let request = PreviewRequest {
        kind: PreviewKind::Image,
        path: path.clone(),
        title: "Recortar imagen".into(),
        initial: initial.clone(),
    };
    let mut view = PreviewView::new(request, true).expect("vista previa con recorte");
    // Aplicar no está habilitado mientras no haya cambios.
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());
    // Cambiar a Recortar.
    assert!(click(&mut view, &theme, IMAGE_MODE_CROP, None).is_empty());
    match &view.content {
        Content::Image(state) => assert!(state.crop_mode()),
        _ => panic!("se esperaba el modo imagen"),
    }
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, IMAGE_RATIO, Some(1)).is_some());
    assert!(find_region(&hits, IMAGE_STEP, Some(0)).is_some());
    assert!(find_region(&hits, IMAGE_STEP, Some(7)).is_some());
    assert!(find_region(&hits, IMAGE_CENTER, None).is_some());
    assert!(find_region(&hits, IMAGE_RESET, None).is_some());
    assert!(find_region(&hits, APPLY_ID, None).is_none());

    // Relación 1:1: el recorte se centra en su centro actual y se habilita Aplicar.
    assert!(click(&mut view, &theme, IMAGE_RATIO, Some(1)).is_empty());
    match &view.content {
        Content::Image(state) => assert_eq!(state.ratio(), RatioPreset::Square),
        _ => panic!("se esperaba el modo imagen"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_some());
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::ImageCrop {
            x: 110,
            y: 0,
            width: 300,
            height: 300
        })]
    );
    // Aplicar no cierra la ventana por sí solo.
    assert!(find_region(&render(&mut view, &theme, SIZE), CLOSE_ID, None).is_some());

    // Restablecer: vuelve al recorte inicial y deshabilita Aplicar.
    assert!(click(&mut view, &theme, IMAGE_RESET, None).is_empty());
    match &view.content {
        Content::Image(state) => {
            assert_eq!(state.crop(), CropRect::new(100, 50, 320, 200));
            assert_eq!(state.ratio(), RatioPreset::Free);
        }
        _ => panic!("se esperaba el modo imagen"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());

    // Pasos ±: X, Ancho y Alto.
    let _ = click(&mut view, &theme, IMAGE_STEP, Some(0)); // X − 10
    match &view.content {
        Content::Image(state) => assert_eq!(state.crop().x, 90),
        _ => panic!("se esperaba el modo imagen"),
    }
    let _ = click(&mut view, &theme, IMAGE_STEP, Some(1)); // X + 10
    match &view.content {
        Content::Image(state) => assert_eq!(state.crop().x, 100),
        _ => panic!("se esperaba el modo imagen"),
    }
    let _ = click(&mut view, &theme, IMAGE_STEP, Some(4)); // Ancho − 10 → 310
    let _ = click(&mut view, &theme, IMAGE_STEP, Some(7)); // Alto + 10 → 210
    match &view.content {
        Content::Image(state) => assert_eq!((state.crop().w, state.crop().h), (310, 210)),
        _ => panic!("se esperaba el modo imagen"),
    }
    // Centrar: el recorte resultante queda dentro de la imagen.
    let _ = click(&mut view, &theme, IMAGE_CENTER, None);
    match &view.content {
        Content::Image(state) => {
            let crop = state.crop();
            assert!(crop.x + crop.w <= 640 && crop.y + crop.h <= 400);
        }
        _ => panic!("se esperaba el modo imagen"),
    }
    // Volver a Ver reinicia el zoom.
    let _ = click(&mut view, &theme, IMAGE_ZOOM_IN, None);
    let _ = click(&mut view, &theme, IMAGE_MODE_VIEW, None);
    match &view.content {
        Content::Image(state) => {
            assert!(!state.crop_mode());
            assert!((state.zoom() - 1.0).abs() < 1e-4);
        }
        _ => panic!("se esperaba el modo imagen"),
    }
}

#[test]
fn imagen_arrastre_mueve_y_redimensiona_el_recorte() {
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("arrastre.png");
    write_sample_png(&path, 640, 400);
    let theme = Theme::dark();
    let request = PreviewRequest {
        kind: PreviewKind::Image,
        path: path.clone(),
        title: "Arrastre".into(),
        initial: PreviewValues::ImageCrop {
            x: 100,
            y: 50,
            width: 320,
            height: 200,
        },
    };
    let mut view = PreviewView::new(request, true).expect("vista");
    let _ = click(&mut view, &theme, IMAGE_MODE_CROP, None);
    let _ = render(&mut view, &theme, SIZE);
    let (layout, crop_screen) = match &view.content {
        Content::Image(state) => (
            state.layout().expect("layout"),
            state.crop_screen_rect().expect("recorte en pantalla"),
        ),
        _ => panic!("se esperaba el modo imagen"),
    };
    let (cx, cy) = (
        crop_screen.x + crop_screen.w / 2.0,
        crop_screen.y + crop_screen.h / 2.0,
    );
    // Arrastrar desde el centro mueve el rectángulo.
    let _ = click_at(&mut view, &theme, cx, cy);
    let dx_px = (30.0 / layout.scale).round() as i64;
    let dy_px = (20.0 / layout.scale).round() as i64;
    assert!(view.pointer_move(cx + 30.0, cy + 20.0, true));
    match &view.content {
        Content::Image(state) => {
            assert_eq!(
                (state.crop().x as i64, state.crop().y as i64),
                (100 + dx_px, 50 + dy_px)
            );
        }
        _ => panic!("se esperaba el modo imagen"),
    }
    // Soltar termina el arrastre.
    assert!(view.pointer_move(cx + 30.0, cy + 20.0, false));
    assert!(!view.pointer_move(cx + 60.0, cy + 40.0, true));

    // Arrastrar la esquina inferior derecha redimensiona desde el ancla superior izquierda.
    let _ = render(&mut view, &theme, SIZE);
    let crop_screen = match &view.content {
        Content::Image(state) => state.crop_screen_rect().expect("recorte"),
        _ => panic!("se esperaba el modo imagen"),
    };
    let (se_x, se_y) = (crop_screen.x + crop_screen.w, crop_screen.y + crop_screen.h);
    let before = match &view.content {
        Content::Image(state) => state.crop(),
        _ => panic!("se esperaba el modo imagen"),
    };
    let _ = click_at(&mut view, &theme, se_x, se_y);
    assert!(view.pointer_move(se_x + 15.0, se_y + 10.0, true));
    match &view.content {
        Content::Image(state) => {
            let after = state.crop();
            assert!(after.w > before.w && after.h > before.h);
            assert_eq!((after.x, after.y), (before.x, before.y));
        }
        _ => panic!("se esperaba el modo imagen"),
    }
    // El recorte nunca sale de la imagen.
    let _ = view.pointer_move(9999.0, 9999.0, true);
    match &view.content {
        Content::Image(state) => {
            let crop = state.crop();
            assert!(crop.x + crop.w <= 640 && crop.y + crop.h <= 400);
        }
        _ => panic!("se esperaba el modo imagen"),
    }
}

#[test]
fn errores_de_carga_claros() {
    let dir = tempfile::tempdir().expect("temporal");
    let missing = dir.path().join("no_existe.png");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Image, &missing, "x"), true)
        .err()
        .expect("debe fallar");
    assert!(error.contains("no_existe.png"), "{error}");

    let bad = dir.path().join("malo.png");
    fs::write(&bad, b"esto no es una imagen").expect("archivo");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Image, &bad, "x"), true)
        .err()
        .expect("debe fallar");
    assert!(error.contains("malo.png"), "{error}");

    let error = PreviewView::new(
        PreviewRequest::new(PreviewKind::Image, dir.path(), "x"),
        true,
    )
    .err()
    .expect("un directorio no es archivo");
    assert!(!error.is_empty());

    let bad_pdf = dir.path().join("malo.pdf");
    fs::write(&bad_pdf, b"%PDF-1.4 esto no es un PDF valido").expect("archivo");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Pdf, &bad_pdf, "x"), true).err();
    if let Some(error) = error {
        assert!(error.to_lowercase().contains("pdf"), "{error}");
    }

    let bad_media = dir.path().join("malo.mp4");
    fs::write(&bad_media, b"no es un video ni audio").expect("archivo");
    if need_sidecar("ffprobe").is_some() {
        let error = PreviewView::new(
            PreviewRequest::new(PreviewKind::Video, &bad_media, "x"),
            true,
        )
        .err()
        .expect("vídeo inválido");
        assert!(!error.is_empty());
        let error = PreviewView::new(
            PreviewRequest::new(PreviewKind::Audio, &bad_media, "x"),
            true,
        )
        .err()
        .expect("audio inválido");
        assert!(!error.is_empty());
    }
}

#[test]
fn pdf_page_count_cuenta_las_paginas() {
    if need_sidecar("pdfium.dll").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("cuenta.pdf");
    fs::write(&path, make_pdf(&[(420.0, 595.0); 4])).expect("pdf");
    assert_eq!(crate::pdf_page_count(&path), Ok(4));
    let bad = dir.path().join("malo.pdf");
    fs::write(&bad, b"%PDF-1.4 roto").expect("pdf roto");
    assert!(crate::pdf_page_count(&bad).is_err());
    assert!(crate::pdf_page_count(&dir.path().join("no-existe.pdf")).is_err());
}

#[test]
fn pdf_seleccion_orden_y_rotacion() {
    if need_sidecar("pdfium.dll").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("documento.pdf");
    fs::write(
        &path,
        make_pdf(&[
            (420.0, 595.0),
            (595.0, 420.0),
            (420.0, 595.0),
            (320.0, 320.0),
            (420.0, 595.0),
        ]),
    )
    .expect("pdf");
    let theme = Theme::dark();

    let request = PreviewRequest {
        kind: PreviewKind::Pdf,
        path: path.clone(),
        title: "Organizar PDF".into(),
        initial: PreviewValues::PdfPages {
            pages: vec![0, 1, 2, 3, 4],
        },
    };
    let mut view = PreviewView::new(request, true).expect("pdf");
    let hits = render(&mut view, &theme, SIZE);
    for page in 0..5u64 {
        assert!(
            find_region(&hits, PDF_PAGE, Some(page)).is_some(),
            "falta la página {page}"
        );
        assert!(find_region(&hits, PDF_ROTATE, Some(page)).is_some());
    }
    assert!(find_region(&hits, PDF_ALL, None).is_some());
    assert!(find_region(&hits, PDF_NONE, None).is_some());
    // Sin flechas en los extremos del orden.
    assert!(find_region(&hits, PDF_LEFT, Some(0)).is_none());
    assert!(find_region(&hits, PDF_RIGHT, Some(0)).is_some());
    assert!(find_region(&hits, PDF_RIGHT, Some(4)).is_none());
    // Sin cambios todavía: Aplicar deshabilitado.
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    // Render claro.
    let _ = render(&mut view, &Theme::light(), SIZE);

    // Excluir la página de índice 1: 4 de 5 seleccionadas y Aplicar habilitado.
    assert!(click(&mut view, &theme, PDF_PAGE, Some(1)).is_empty());
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.included(), &[0, 2, 3, 4]);
            assert!(state.status().0.contains("4 de 5"), "{}", state.status().0);
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_some());

    // Mover la página 0 a la derecha → [2, 0, 3, 4].
    assert!(click(&mut view, &theme, PDF_RIGHT, Some(0)).is_empty());
    match &view.content {
        Content::Pdf(state) => assert_eq!(state.included(), &[2, 0, 3, 4]),
        _ => panic!("se esperaba el modo PDF"),
    }
    // Girar la página de índice 2: la miniatura intercambia ancho y alto.
    let (before_w, before_h) = match &view.content {
        Content::Pdf(state) => state.thumb_dims(2).expect("miniatura"),
        _ => panic!("se esperaba el modo PDF"),
    };
    assert!(click(&mut view, &theme, PDF_ROTATE, Some(2)).is_empty());
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.rotation(2), Some(1));
            assert_eq!(state.thumb_dims(2), Some((before_h, before_w)));
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    let _ = render(&mut view, &theme, SIZE);

    // Aplicar devuelve las páginas incluidas en su orden final (0-based).
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::PdfPages {
            pages: vec![2, 0, 3, 4]
        })]
    );

    // Ninguna: estado de aviso y Aplicar deshabilitado.
    let _ = click(&mut view, &theme, PDF_NONE, None);
    match &view.content {
        Content::Pdf(state) => {
            assert!(state.included().is_empty());
            assert!(state.status().1);
            assert!(state.apply().is_none());
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());

    // Todas: vuelve al estado inicial (sin cambios) → Aplicar deshabilitado.
    let _ = click(&mut view, &theme, PDF_ALL, None);
    match &view.content {
        Content::Pdf(state) => assert_eq!(state.included(), &[0, 1, 2, 3, 4]),
        _ => panic!("se esperaba el modo PDF"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());
    // La rueda no rompe aunque la rejilla quepa entera.
    view.handle_panel_event(PanelEvent::Wheel { delta: -120 });

    // Modo solo lectura (initial None): se puede marcar pero nunca aplicar.
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Pdf, &path, "Ver PDF"),
        true,
    )
    .expect("pdf visor");
    assert!(find_region(&render(&mut viewer, &theme, SIZE), APPLY_ID, None).is_none());
    let _ = click(&mut viewer, &theme, PDF_PAGE, Some(0));
    assert!(find_region(&render(&mut viewer, &theme, SIZE), APPLY_ID, None).is_none());
    assert_eq!(viewer.content.apply_state(), None);
}

#[test]
fn audio_wav_real_timeline_y_aplicar() {
    if need_sidecar("ffprobe").is_none() || need_sidecar("ffmpeg").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("tono.wav");
    write_sample_wav(&path, 2.0, 16_000);
    let theme = Theme::dark();
    let request = PreviewRequest {
        kind: PreviewKind::Audio,
        path: path.clone(),
        title: "Recortar audio".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 500,
            end_ms: 0,
        },
    };
    let mut view = PreviewView::new(request, true).expect("audio");
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, TIMELINE_ID, None).is_some());
    assert!(find_region(&hits, TIME_ACTIVE_START, None).is_some());
    assert!(find_region(&hits, TIME_ACTIVE_END, None).is_some());
    for step in 0..4u64 {
        assert!(
            find_region(&hits, TIME_STEP, Some(step)).is_some(),
            "paso {step}"
        );
    }
    assert!(find_region(&hits, TIME_ALL, None).is_some());
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    match &view.content {
        Content::Audio(state) => {
            assert_eq!((state.range.start_ms, state.range.end_ms), (500, 2_000));
            assert_eq!(state.background_len(), 1_000);
        }
        _ => panic!("se esperaba el modo audio"),
    }
    let _ = render(&mut view, &Theme::light(), SIZE);

    // +1 s sobre el tirador activo (Inicio): 1.5 s – 2.0 s.
    let _ = click(&mut view, &theme, TIME_STEP, Some(3));
    match &view.content {
        Content::Audio(state) => assert_eq!(state.range.start_ms, 1_500),
        _ => panic!("se esperaba el modo audio"),
    }
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::TimeRange {
            start_ms: 1_500,
            end_ms: 2_000
        })]
    );

    // Todo: rango completo (sigue difiriendo del inicial 0.5 – 2 s).
    let _ = click(&mut view, &theme, TIME_ALL, None);
    match &view.content {
        Content::Audio(state) => {
            assert_eq!((state.range.start_ms, state.range.end_ms), (0, 2_000));
        }
        _ => panic!("se esperaba el modo audio"),
    }

    // Clic en la línea de tiempo al 25 %: coloca el tirador activo (Inicio) en 0.5 s,
    // que coincide con el estado inicial → Aplicar se deshabilita.
    let hits = render(&mut view, &theme, SIZE);
    let card = find_region(&hits, TIMELINE_ID, None)
        .expect("timeline")
        .rect;
    let track = track_rect(card);
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.25, y);
    match &view.content {
        Content::Audio(state) => {
            assert_eq!(state.range.start_ms, 500);
            assert_eq!(state.range.drag, Some(Handle::Start));
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());

    // Activar Fin y arrastrar del 50 % al 75 %.
    let _ = click(&mut view, &theme, TIME_ACTIVE_END, None);
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.50, y);
    assert!(view.pointer_move(track.x + track.w * 0.75, y, true));
    match &view.content {
        Content::Audio(state) => assert_eq!(state.range.end_ms, 1_500),
        _ => panic!("se esperaba el modo audio"),
    }
    // Soltar (sin botón) termina el arrastre y el rango se puede aplicar.
    assert!(view.pointer_move(track.x + track.w * 0.75, y, false));
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::TimeRange {
            start_ms: 500,
            end_ms: 1_500
        })]
    );

    // Teclado: Mayús+Derecha suma 1 s al tirador activo (Fin), limitado a la duración.
    view.handle_panel_event(PanelEvent::Key {
        vk: VK_RIGHT,
        ctrl: false,
        shift: true,
    });
    match &view.content {
        Content::Audio(state) => assert_eq!(state.range.end_ms, 2_000),
        _ => panic!("se esperaba el modo audio"),
    }

    // Archivo inexistente: error claro con el nombre.
    let missing = dir.path().join("no_existe.wav");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Audio, &missing, "x"), true)
        .err()
        .expect("debe fallar");
    assert!(error.contains("no_existe.wav"), "{error}");
}

#[test]
fn video_mp4_real_filmstrip_timeline_y_aplicar() {
    let Some(ffmpeg) = need_sidecar("ffmpeg") else {
        return;
    };
    if need_sidecar("ffprobe").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("clip.mp4");
    if !make_sample_video(&ffmpeg, &path, 2.0, 320, 180) {
        eprintln!("[preview] se omite la prueba de vídeo: no se pudo generar el MP4");
        return;
    }
    let theme = Theme::dark();
    let request = PreviewRequest::new(PreviewKind::Video, &path, "Recortar vídeo");
    let mut view = PreviewView::new(request, true).expect("vídeo");
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, TIMELINE_ID, None).is_some());
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    let duration = match &view.content {
        Content::Video(state) => {
            assert!(
                (state.range.duration_ms as i64 - 2_000).abs() <= 100,
                "duración {}",
                state.range.duration_ms
            );
            assert_eq!(state.range.start_ms, 0);
            assert_eq!(state.range.end_ms, state.range.duration_ms);
            let frames = state.background_len();
            assert!((10..=12).contains(&frames), "fotogramas {frames}");
            state.range.duration_ms
        }
        _ => panic!("se esperaba el modo vídeo"),
    };
    let _ = render(&mut view, &Theme::light(), SIZE);

    // Clic al 25 %: coloca el tirador activo (Inicio).
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.25, y);
    let start = match &view.content {
        Content::Video(state) => state.range.start_ms,
        _ => panic!("se esperaba el modo vídeo"),
    };
    assert!(
        (start as i64 - duration as i64 / 4).abs() <= 5,
        "inicio {start}"
    );
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::TimeRange {
            start_ms: start,
            end_ms: duration
        })]
    );

    // Activar Fin y arrastrar del 50 % al 75 %.
    let _ = click(&mut view, &theme, TIME_ACTIVE_END, None);
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.50, y);
    assert!(view.pointer_move(track.x + track.w * 0.75, y, true));
    assert!(view.pointer_move(track.x + track.w * 0.75, y, false));
    let end = match &view.content {
        Content::Video(state) => state.range.end_ms,
        _ => panic!("se esperaba el modo vídeo"),
    };
    assert!(
        (end as i64 - duration as i64 * 3 / 4).abs() <= 5,
        "fin {end}"
    );
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::TimeRange {
            start_ms: start,
            end_ms: end
        })]
    );

    // Un WAV no sirve como vídeo.
    let wav = dir.path().join("solo_audio.wav");
    write_sample_wav(&wav, 1.0, 8_000);
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Video, &wav, "x"), true)
        .err()
        .expect("un wav no tiene vídeo");
    assert!(error.contains("vídeo"), "{error}");
}

#[test]
fn tamanos_pequenos_no_panican() {
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("pequena.png");
    write_sample_png(&path, 320, 200);
    let theme = Theme::dark();
    let request = PreviewRequest {
        kind: PreviewKind::Image,
        path: path.clone(),
        title: "Tamaños".into(),
        initial: PreviewValues::ImageCrop {
            x: 20,
            y: 20,
            width: 200,
            height: 100,
        },
    };
    let mut view = PreviewView::new(request, true).expect("vista");
    let _ = click(&mut view, &theme, IMAGE_MODE_CROP, None);
    for size in [
        (620.0, 420.0),
        (700.0, 480.0),
        (1400.0, 900.0),
        (400.0, 300.0),
    ] {
        let _ = render(&mut view, &theme, size);
    }
    // Vista sin recorte en tamaños pequeños.
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Image, &path, "Pequeña"),
        true,
    )
    .expect("visor");
    for size in [(620.0, 420.0), (400.0, 300.0)] {
        let _ = render(&mut viewer, &theme, size);
    }
}

/// Prueba manual de la ventana real: abre una ventana ~0,5 s, pinta, pulsa Escape y
/// comprueba que se cierre. Se ejecuta con:
/// `cargo test -p dux-preview ventana_real_abre_pinta_y_cierra -- --ignored --nocapture`.
#[test]
#[ignore = "abre una ventana real brevemente"]
fn ventana_real_abre_pinta_y_cierra() {
    use dux_platform::gfx::Device;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, PostMessageW, TranslateMessage, WM_KEYDOWN,
    };

    let _ = dux_platform::startup::enable_dpi_awareness();
    let controller = dux_platform::startup::ui_thread().expect("hilo de UI con DispatcherQueue");
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("ventana.png");
    write_sample_png(&path, 640, 400);
    let request = PreviewRequest {
        kind: PreviewKind::Image,
        path: path.clone(),
        title: "Prueba de ventana".into(),
        initial: PreviewValues::ImageCrop {
            x: 100,
            y: 50,
            width: 320,
            height: 200,
        },
    };
    let theme = Theme::dark();
    let device = Arc::new(Device::new().expect("dispositivo gráfico"));

    // 1) Ruta de integración: dispositivo de la app y notify nulo (la app sondea).
    let mut window = PreviewWindow::open_with_host(
        request.clone(),
        true,
        Arc::clone(&device),
        HWND(std::ptr::null_mut()),
    )
    .expect("abrir ventana");
    assert!(window.alive());
    window.paint(&device, &theme).expect("primer dibujo");
    let deadline = Instant::now() + Duration::from_millis(450);
    while Instant::now() < deadline {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let actions = window.handle_events(&theme);
        assert!(
            actions
                .iter()
                .all(|action| !matches!(action, PreviewAction::Close))
        );
        if window.take_dirty() {
            window.paint(&device, &theme).expect("repintar");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(window.alive());
    // Escape (WM_KEYDOWN con VK_ESCAPE) debe cerrar la ventana y devolver Close.
    unsafe {
        let _ = PostMessageW(Some(window.hwnd()), WM_KEYDOWN, WPARAM(0x1B), LPARAM(0));
    }
    let mut closed = false;
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline && !closed {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let actions = window.handle_events(&theme);
        if actions
            .iter()
            .any(|action| matches!(action, PreviewAction::Close))
        {
            closed = true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(closed, "Escape debe devolver PreviewAction::Close");
    assert!(!window.alive(), "la ventana debe quedar cerrada");

    // 2) Ruta autónoma: `open` crea su propio dispositivo; se pinta con el de la app.
    let mut standalone = PreviewWindow::open(request, true).expect("abrir ventana autónoma");
    assert!(standalone.alive());
    standalone.paint(&device, &theme).expect("dibujo autónomo");
    standalone.close();
    assert!(!standalone.alive());
    drop(controller);
}

/// Genera archivos de ejemplo y capturas reales en `capturas-preview/`:
/// `cargo test -p dux-preview snapshot_capturas -- --ignored --nocapture`.
#[test]
#[ignore = "genera capturas manuales en capturas-preview"]
fn snapshot_capturas() {
    init_com();
    let out_dir = Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-preview");
    fs::create_dir_all(out_dir).expect("carpeta de capturas");
    let dir = tempfile::tempdir().expect("temporal");

    // Muestra de imagen 1280×800.
    let png_path = dir.path().join("paisaje.png");
    write_sample_png(&png_path, 1280, 800);

    // Visor de imagen (sin recorte).
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Image, &png_path, "Vista previa de imagen"),
        true,
    )
    .expect("visor de imagen");
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        save_render(
            &mut viewer,
            &theme,
            &out_dir.join(format!("imagen-visor-{name}.png")),
        );
    }

    // Recorte con relación 16:9, Aplicar habilitado.
    let crop_request = PreviewRequest {
        kind: PreviewKind::Image,
        path: png_path.clone(),
        title: "Recortar imagen".into(),
        initial: PreviewValues::ImageCrop {
            x: 220,
            y: 150,
            width: 760,
            height: 430,
        },
    };
    let mut crop = PreviewView::new(crop_request, true).expect("recorte de imagen");
    let _ = click(&mut crop, &Theme::dark(), IMAGE_MODE_CROP, None);
    let _ = click(&mut crop, &Theme::dark(), IMAGE_RATIO, Some(3)); // 16:9
    for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        save_render(
            &mut crop,
            &theme,
            &out_dir.join(format!("imagen-recorte-{name}.png")),
        );
        let _ = fs::copy(
            out_dir.join(format!("imagen-recorte-{name}.png")),
            out_dir.join(format!("imagen-{name}.png")),
        );
    }

    // PDF de 6 páginas.
    if need_sidecar("pdfium.dll").is_some() {
        let pdf_path = dir.path().join("revista.pdf");
        fs::write(
            &pdf_path,
            make_pdf(&[
                (420.0, 595.0),
                (595.0, 420.0),
                (420.0, 595.0),
                (420.0, 595.0),
                (595.0, 420.0),
                (420.0, 595.0),
            ]),
        )
        .expect("pdf");
        let request = PreviewRequest {
            kind: PreviewKind::Pdf,
            path: pdf_path.clone(),
            title: "Organizar páginas del PDF".into(),
            initial: PreviewValues::PdfPages {
                pages: vec![0, 1, 2, 3, 4, 5],
            },
        };
        let mut pdf = PreviewView::new(request, true).expect("pdf");
        let theme = Theme::dark();
        let _ = click(&mut pdf, &theme, PDF_PAGE, Some(3)); // excluir la página 4
        let _ = click(&mut pdf, &theme, PDF_LEFT, Some(4)); // mover la página 5 antes de la 3
        let _ = click(&mut pdf, &theme, PDF_ROTATE, Some(1));
        let _ = click(&mut pdf, &theme, PDF_ROTATE, Some(1)); // 180°
        let _ = click(&mut pdf, &theme, PDF_ROTATE, Some(2)); // 90°
        for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
            save_render(&mut pdf, &theme, &out_dir.join(format!("pdf-{name}.png")));
        }
    }

    // Vídeo de 4 s.
    if let (Some(ffmpeg), Some(_)) = (need_sidecar("ffmpeg"), need_sidecar("ffprobe")) {
        let video_path = dir.path().join("clip.mp4");
        if make_sample_video(&ffmpeg, &video_path, 4.0, 960, 540) {
            let request = PreviewRequest {
                kind: PreviewKind::Video,
                path: video_path.clone(),
                title: "Recortar vídeo".into(),
                initial: PreviewValues::TimeRange {
                    start_ms: 600,
                    end_ms: 3_400,
                },
            };
            let mut video = PreviewView::new(request, true).expect("vídeo");
            let theme = Theme::dark();
            let _ = click(&mut video, &theme, TIME_ACTIVE_END, None);
            let hits = render(&mut video, &theme, SIZE);
            if let Some(card) = find_region(&hits, TIMELINE_ID, None) {
                let track = track_rect(card.rect);
                let y = track.y + track.h / 2.0;
                let _ = click_at(&mut video, &theme, track.x + track.w * 0.78, y);
                let _ = video.pointer_move(track.x + track.w * 0.78, y, false);
            }
            for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
                save_render(
                    &mut video,
                    &theme,
                    &out_dir.join(format!("video-{name}.png")),
                );
            }
        } else {
            eprintln!("[preview] no se pudo generar el vídeo de ejemplo para las capturas");
        }
    }

    // Audio de 4 s.
    if need_sidecar("ffmpeg").is_some() && need_sidecar("ffprobe").is_some() {
        let audio_path = dir.path().join("melodia.wav");
        write_sample_wav(&audio_path, 4.0, 16_000);
        let request = PreviewRequest {
            kind: PreviewKind::Audio,
            path: audio_path.clone(),
            title: "Recortar audio".into(),
            initial: PreviewValues::TimeRange {
                start_ms: 400,
                end_ms: 3_400,
            },
        };
        let mut audio = PreviewView::new(request, true).expect("audio");
        let theme = Theme::dark();
        let _ = click(&mut audio, &theme, TIME_ACTIVE_END, None);
        let hits = render(&mut audio, &theme, SIZE);
        if let Some(card) = find_region(&hits, TIMELINE_ID, None) {
            let track = track_rect(card.rect);
            let y = track.y + track.h / 2.0;
            let _ = click_at(&mut audio, &theme, track.x + track.w * 0.80, y);
            let _ = audio.pointer_move(track.x + track.w * 0.80, y, false);
        }
        for (name, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
            save_render(
                &mut audio,
                &theme,
                &out_dir.join(format!("audio-{name}.png")),
            );
        }
    }
}

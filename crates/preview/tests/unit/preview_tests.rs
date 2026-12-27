use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dux_platform::gfx::{BitmapTarget, dwrite_factory};
use dux_platform::window::PanelEvent;
use dux_ui::form::{VK_LEFT, VK_RIGHT};
use dux_ui::{HitMap, Region};
use image::{Rgba, RgbaImage};

use super::*;
use crate::image_view::{
    CropRect, IMAGE_CENTER, IMAGE_FIT, IMAGE_MODE_CROP, IMAGE_MODE_VIEW, IMAGE_RATIO, IMAGE_RESET,
    IMAGE_STEP, IMAGE_VIEWPORT, IMAGE_ZOOM_IN, RatioPreset,
};
use crate::media::{
    Frame, PlayPhase, TIME_ACTIVE_END, TIME_ACTIVE_START, TIME_ALL, TIME_PLAY, TIME_STEP,
};
use crate::pdf_view::{
    PDF_ALL, PDF_EXCLUDE, PDF_LEFT, PDF_MODE_ORIGINAL, PDF_MODE_RESULT, PDF_NONE, PDF_PAGE,
    PDF_RIGHT, PDF_ROTATE,
};
use crate::playback::{AudioOutput, FfmpegSource, MediaSource, SilentOutput};
use crate::timeline::{GRAB_HALF, Handle, KNOB_DIAMETER, TIMELINE_ID, scrub_rect, track_rect};

const SIZE: (f32, f32) = (1000.0, 640.0);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const VK_SPACE: u32 = 0x20;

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
    save_render_size(view, theme, SIZE, path);
}

fn save_render_size(view: &mut PreviewView, theme: &Theme, size: (f32, f32), path: &Path) {
    init_com();
    let target = BitmapTarget::new(size.0 as u32, size.1 as u32).expect("bitmap");
    let dwrite = dwrite_factory().expect("dwrite");
    let hits = target
        .draw(|rt| {
            dux_ui::paint_target(rt, &dwrite, 1.0, |painter| view.draw(painter, theme, size))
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

/// PNG pequeño válido para los fotogramas simulados del reproductor.
fn tiny_png(w: u32, h: u32, tint: u8) -> Vec<u8> {
    let image = RgbaImage::from_pixel(w, h, Rgba([tint, 120, 210, 255]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("png");
    out
}

#[derive(Default)]
struct FakeLog {
    frame_calls: Vec<(u64, u64)>,
    audio_calls: Vec<(u64, u64, u32)>,
}

struct FakeSource {
    log: Arc<Mutex<FakeLog>>,
    frames: Vec<Frame>,
    pcm: Vec<i16>,
    frames_error: Option<&'static str>,
    audio_error: Option<&'static str>,
}

impl FakeSource {
    fn new(log: &Arc<Mutex<FakeLog>>) -> Self {
        Self {
            log: Arc::clone(log),
            frames: Vec::new(),
            pcm: Vec::new(),
            frames_error: None,
            audio_error: None,
        }
    }
}

impl MediaSource for FakeSource {
    fn extract_frames(
        &mut self,
        _path: &Path,
        start_ms: u64,
        duration_ms: u64,
    ) -> Result<Vec<Frame>, String> {
        self.log
            .lock()
            .unwrap()
            .frame_calls
            .push((start_ms, duration_ms));
        if let Some(error) = self.frames_error {
            return Err(error.to_string());
        }
        Ok(self.frames.clone())
    }

    fn decode_audio(
        &mut self,
        _path: &Path,
        start_ms: u64,
        duration_ms: u64,
        rate: u32,
    ) -> Result<Vec<i16>, String> {
        self.log
            .lock()
            .unwrap()
            .audio_calls
            .push((start_ms, duration_ms, rate));
        if let Some(error) = self.audio_error {
            return Err(error.to_string());
        }
        Ok(self.pcm.clone())
    }
}

#[derive(Default)]
struct FakeOutputLog {
    plays: Vec<usize>,
    stops: usize,
    error: Option<String>,
}

struct FakeOutput {
    log: Arc<Mutex<FakeOutputLog>>,
}

impl AudioOutput for FakeOutput {
    fn play(&mut self, samples: &[i16], _rate: u32) -> Result<(), String> {
        let mut log = self.log.lock().unwrap();
        if let Some(error) = log.error.clone() {
            return Err(error);
        }
        log.plays.push(samples.len());
        Ok(())
    }

    fn stop(&mut self) {
        self.log.lock().unwrap().stops += 1;
    }
}

fn inject_media(view: &mut PreviewView, source: FakeSource, output_log: Arc<Mutex<FakeOutputLog>>) {
    let output = FakeOutput { log: output_log };
    match &mut view.content {
        Content::Video(state) | Content::Audio(state) => {
            state.inject_playback(Box::new(source), Box::new(output));
        }
        _ => panic!("se esperaba un modo de medios"),
    }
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

fn tiny_frames(count: u32) -> Vec<Frame> {
    (0..count)
        .map(|index| Frame {
            png: tiny_png(32, 18, 60 + index as u8 * 50),
            w: 32,
            h: 18,
        })
        .collect()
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
    // Un solo cierre: sin X interna, sin «Cerrar» en el pie y sin «Copiar ruta».
    assert!(find_region(&hits, "preview.close", None).is_none());
    assert!(find_region(&hits, "preview.close_footer", None).is_none());
    assert!(find_region(&hits, "preview.copy", None).is_none());
    assert!(find_region(&hits, OPEN_ID, None).is_some());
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

    // Se cierra con la X del marco (CloseRequested) y con Escape; la esquina superior derecha
    // ya no tiene botón de cierre interno.
    // Fuera del botón «Abrir» y sin botón de cierre interno en la cabecera.
    assert_eq!(
        click_at(&mut viewer, &theme, SIZE.0 - 4.0, 30.0),
        Vec::new()
    );
    assert!(!viewer.handle_panel_event(PanelEvent::CloseRequested));
    assert_eq!(viewer.take_actions(), vec![PreviewAction::Close]);
    viewer.handle_panel_event(PanelEvent::Escape);
    assert_eq!(viewer.take_actions(), vec![PreviewAction::Close]);

    // Abrir (icono + etiqueta); no hay región de «Copiar ruta».
    let path_text = path.to_string_lossy().into_owned();
    let hits = render(&mut viewer, &theme, SIZE);
    assert!(find_region(&hits, "preview.copy", None).is_none());
    assert_eq!(
        click(&mut viewer, &theme, OPEN_ID, None),
        vec![PreviewAction::Open(path_text)]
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
    // Los botones ± son de 28×28 y el campo numérico queda a 8 DIP o más de ellos.
    for extra in 0..8u64 {
        let step = find_region(&hits, IMAGE_STEP, Some(extra)).expect("botón ±");
        assert!((step.rect.w - 28.0).abs() < 0.01 && (step.rect.h - 28.0).abs() < 0.01);
    }
    let minus_x = find_region(&hits, IMAGE_STEP, Some(0)).expect("−X").rect;
    let next_x = find_region(&hits, IMAGE_STEP, Some(2)).expect("−Y").rect;
    assert!((next_x.y - minus_x.y - 34.0).abs() < 0.01);
    // El campo de X termina al menos 8 DIP antes del botón −X (no hay región del campo,
    // se comprueba la geometría del panel: hueco = 8 DIP).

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
    // Aplicar no cierra la ventana por sí solo ni aparece un cierre interno.
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, "preview.close", None).is_none());
    assert!(find_region(&hits, "preview.close_footer", None).is_none());
    assert!(!view.handle_panel_event(PanelEvent::CloseRequested));
    assert_eq!(view.take_actions(), vec![PreviewAction::Close]);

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
fn imagen_recorte_completo_y_panel_compacto() {
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("completa.png");
    write_sample_png(&path, 640, 400);
    let theme = Theme::dark();
    let request = PreviewRequest {
        kind: PreviewKind::Image,
        path: path.clone(),
        title: "Recorte completo".into(),
        initial: PreviewValues::ImageCrop {
            x: 0,
            y: 0,
            width: 640,
            height: 400,
        },
    };
    let mut view = PreviewView::new(request, true).expect("vista");
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    assert!(click(&mut view, &theme, IMAGE_MODE_CROP, None).is_empty());
    // El panel lateral se comprime sin cortar controles en 820×560 y 780×520.
    for size in [(820.0, 560.0), (780.0, 520.0)] {
        let hits = render(&mut view, &theme, size);
        let bottom = size.1 - 64.0;
        for id in [IMAGE_RESET, IMAGE_CENTER, IMAGE_FIT, IMAGE_ZOOM_IN] {
            let region =
                find_region(&hits, id, None).unwrap_or_else(|| panic!("falta {id} en {size:?}"));
            assert!(
                region.rect.y + region.rect.h <= bottom + 0.5,
                "{id} se sale en {size:?}: {:?}",
                region.rect
            );
        }
        for extra in 0..8u64 {
            let region = find_region(&hits, IMAGE_STEP, Some(extra))
                .unwrap_or_else(|| panic!("falta paso {extra} en {size:?}"));
            assert!(
                region.rect.y + region.rect.h <= bottom + 0.5,
                "paso {extra} se sale en {size:?}"
            );
        }
        let _ = render(&mut view, &Theme::light(), size);
    }
    // Con el recorte a tamaño completo, arrastrar el centro no lo mueve.
    let _ = render(&mut view, &theme, SIZE);
    let crop_screen = match &view.content {
        Content::Image(state) => {
            assert_eq!(state.crop(), CropRect::new(0, 0, 640, 400));
            state.crop_screen_rect().expect("recorte en pantalla")
        }
        _ => panic!("se esperaba el modo imagen"),
    };
    let (cx, cy) = (
        crop_screen.x + crop_screen.w / 2.0,
        crop_screen.y + crop_screen.h / 2.0,
    );
    let _ = click_at(&mut view, &theme, cx, cy);
    let _ = view.pointer_move(cx + 30.0, cy + 20.0, true);
    let _ = view.pointer_move(cx + 30.0, cy + 20.0, false);
    match &view.content {
        Content::Image(state) => assert_eq!(state.crop(), CropRect::new(0, 0, 640, 400)),
        _ => panic!("se esperaba el modo imagen"),
    }
    // Relación 1:1: el cuadrado máximo queda centrado y se activa Aplicar.
    let _ = click(&mut view, &theme, IMAGE_RATIO, Some(1));
    match &view.content {
        Content::Image(state) => assert_eq!(state.crop(), CropRect::new(120, 0, 400, 400)),
        _ => panic!("se esperaba el modo imagen"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_some());
    // Arrastrar la esquina superior izquierda con relación fija conserva la proporción.
    let _ = render(&mut view, &theme, SIZE);
    let crop_screen = match &view.content {
        Content::Image(state) => state.crop_screen_rect().expect("recorte"),
        _ => panic!("se esperaba el modo imagen"),
    };
    let _ = click_at(&mut view, &theme, crop_screen.x, crop_screen.y);
    let _ = view.pointer_move(crop_screen.x + 25.0, crop_screen.y + 25.0, true);
    let _ = view.pointer_move(crop_screen.x + 25.0, crop_screen.y + 25.0, false);
    match &view.content {
        Content::Image(state) => {
            let crop = state.crop();
            assert!(crop.w < 400 && crop.h < 400);
            let ratio = crop.w as f32 / crop.h as f32;
            assert!((ratio - 1.0).abs() < 0.03, "{ratio}");
            assert!(crop.x + crop.w <= 640 && crop.y + crop.h <= 400);
        }
        _ => panic!("se esperaba el modo imagen"),
    }
    // Hover sobre un tirador y sobre el interior no rompe el dibujo en ambos temas.
    let crop_screen = match &view.content {
        Content::Image(state) => state.crop_screen_rect().expect("recorte"),
        _ => panic!("se esperaba el modo imagen"),
    };
    let _ = render(&mut view, &theme, SIZE);
    let _ = view.pointer_move(crop_screen.x, crop_screen.y, false);
    let _ = render(&mut view, &theme, SIZE);
    let _ = view.pointer_move(
        crop_screen.x + crop_screen.w / 2.0,
        crop_screen.y + crop_screen.h / 2.0,
        false,
    );
    let _ = render(&mut view, &Theme::light(), SIZE);
    // Restablecer vuelve al recorte inicial completo y desactiva Aplicar.
    let _ = click(&mut view, &theme, IMAGE_RESET, None);
    match &view.content {
        Content::Image(state) => {
            assert_eq!(state.crop(), CropRect::new(0, 0, 640, 400));
            assert_eq!(state.ratio(), RatioPreset::Free);
        }
        _ => panic!("se esperaba el modo imagen"),
    }
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());
}

#[test]
fn errores_de_carga_claros() {
    let dir = tempfile::tempdir().expect("temporal");
    let missing = dir.path().join("no_existe.png");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Image, &missing, "x"), true)
        .err()
        .expect("debe fallar");
    // Mensajes humanos cortos: sin rutas, sin nombres de sidecars ni detalles técnicos.
    assert_eq!(error, "No se pudo abrir la imagen.");
    assert!(!error.contains("no_existe.png"), "{error}");

    let bad = dir.path().join("malo.png");
    fs::write(&bad, b"esto no es una imagen").expect("archivo");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Image, &bad, "x"), true)
        .err()
        .expect("debe fallar");
    assert_eq!(error, "No se pudo abrir la imagen.");
    assert!(!error.contains("malo.png"), "{error}");

    let error = PreviewView::new(
        PreviewRequest::new(PreviewKind::Image, dir.path(), "x"),
        true,
    )
    .err()
    .expect("un directorio no es archivo");
    assert_eq!(error, "No se pudo abrir la imagen.");

    let bad_pdf = dir.path().join("malo.pdf");
    fs::write(&bad_pdf, b"%PDF-1.4 esto no es un PDF valido").expect("archivo");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Pdf, &bad_pdf, "x"), true)
        .err()
        .expect("pdf inválido");
    assert_eq!(error, "No se pudo abrir el PDF.");
    for technical in ["pdfium", "malo.pdf", "PDFium", "dañado", "componente"] {
        assert!(!error.contains(technical), "{error}");
    }
    // El detalle técnico no llega al usuario; `pdf_page_count` también devuelve el aviso corto.
    assert_eq!(
        crate::pdf_page_count(&bad_pdf),
        Err("No se pudo abrir el PDF.".to_string())
    );
    assert_eq!(
        crate::pdf_page_count(&dir.path().join("no-existe.pdf")),
        Err("No se pudo abrir el PDF.".to_string())
    );

    let bad_media = dir.path().join("malo.mp4");
    fs::write(&bad_media, b"no es un video ni audio").expect("archivo");
    if need_sidecar("ffprobe").is_some() {
        let error = PreviewView::new(
            PreviewRequest::new(PreviewKind::Video, &bad_media, "x"),
            true,
        )
        .err()
        .expect("vídeo inválido");
        assert_eq!(error, "No se pudo leer el vídeo.");
        let error = PreviewView::new(
            PreviewRequest::new(PreviewKind::Audio, &bad_media, "x"),
            true,
        )
        .err()
        .expect("audio inválido");
        assert_eq!(error, "No se pudo leer el audio.");
        let missing_video = dir.path().join("no_existe.mp4");
        let error = PreviewView::new(
            PreviewRequest::new(PreviewKind::Video, &missing_video, "x"),
            true,
        )
        .err()
        .expect("vídeo inexistente");
        assert_eq!(error, "No se pudo leer el vídeo.");
        assert!(!error.contains("no_existe.mp4"));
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

fn sorted_by_x(hits: &HitMap, id: &str) -> Vec<u64> {
    let mut cells: Vec<(f32, u64)> = hits
        .regions()
        .iter()
        .filter(|region| region.id == id)
        .map(|region| (region.rect.x, region.extra))
        .collect();
    cells.sort_by(|a, b| a.0.total_cmp(&b.0));
    cells.into_iter().map(|(_, extra)| extra).collect()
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
            (420.0, 595.0),
            (595.0, 420.0),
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
    assert!(find_region(&hits, PDF_MODE_ORIGINAL, None).is_some());
    assert!(find_region(&hits, PDF_MODE_RESULT, None).is_some());
    // Sin flechas en los extremos del orden.
    assert!(find_region(&hits, PDF_LEFT, Some(0)).is_none());
    assert!(find_region(&hits, PDF_RIGHT, Some(0)).is_some());
    assert!(find_region(&hits, PDF_RIGHT, Some(4)).is_none());
    // Contador único en la cabecera de la tarjeta; el pie no lo repite.
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.counter_text(), "5 de 5 seleccionadas");
            assert!(!state.view_result());
            assert_eq!(state.status().0, "");
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    // Sin cambios todavía: Aplicar deshabilitado.
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    // Render claro.
    let _ = render(&mut view, &Theme::light(), SIZE);

    // Excluir la página de índice 1: 4 de 5 seleccionadas y Aplicar habilitado.
    assert!(click(&mut view, &theme, PDF_PAGE, Some(1)).is_empty());
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.included(), &[0, 2, 3, 4]);
            assert!(state.status().0.is_empty());
            assert_eq!(state.counter_text(), "4 de 5 seleccionadas");
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, APPLY_ID, None).is_some());

    // Resultado: solo las incluidas, en su orden final; la excluida no aparece.
    assert!(click(&mut view, &theme, PDF_MODE_RESULT, None).is_empty());
    match &view.content {
        Content::Pdf(state) => {
            assert!(state.view_result());
            assert_eq!(state.counter_text(), "Quedan 4 de 5 páginas");
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, PDF_PAGE, None).is_none());
    assert!(find_region(&hits, PDF_EXCLUDE, Some(1)).is_none());
    for page in [0u64, 2, 3, 4] {
        assert!(find_region(&hits, PDF_EXCLUDE, Some(page)).is_some());
        assert!(find_region(&hits, PDF_ROTATE, Some(page)).is_some());
    }
    assert_eq!(sorted_by_x(&hits, PDF_ROTATE), vec![0, 2, 3, 4]);
    // En Resultado también se puede reordenar: flechas habilitadas solo donde cabe mover.
    assert!(find_region(&hits, PDF_LEFT, Some(0)).is_none());
    assert!(find_region(&hits, PDF_RIGHT, Some(0)).is_some());
    assert!(find_region(&hits, PDF_LEFT, Some(4)).is_some());
    assert!(find_region(&hits, PDF_RIGHT, Some(4)).is_none());
    assert!(click(&mut view, &theme, PDF_RIGHT, Some(2)).is_empty());
    match &view.content {
        Content::Pdf(state) => assert_eq!(state.included(), &[0, 3, 2, 4]),
        _ => panic!("se esperaba el modo PDF"),
    }
    let hits = render(&mut view, &theme, SIZE);
    assert_eq!(sorted_by_x(&hits, PDF_ROTATE), vec![0, 3, 2, 4]);
    assert!(click(&mut view, &theme, PDF_LEFT, Some(2)).is_empty());
    match &view.content {
        Content::Pdf(state) => assert_eq!(state.included(), &[0, 2, 3, 4]),
        _ => panic!("se esperaba el modo PDF"),
    }

    // Girar la página 2 desde Resultado: la miniatura intercambia ancho y alto.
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
    // Excluir la página 4 desde Resultado: quedan 3.
    assert!(click(&mut view, &theme, PDF_EXCLUDE, Some(4)).is_empty());
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.included(), &[0, 2, 3]);
            assert_eq!(state.counter_text(), "Quedan 3 de 5 páginas");
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    // Clic en la miniatura de la tarjeta (fuera de los botones) también excluye la página.
    let hits = render(&mut view, &theme, SIZE);
    let rot = find_region(&hits, PDF_ROTATE, Some(3))
        .expect("girar página 3")
        .rect;
    let _ = click_at(&mut view, &theme, rot.x + 25.0, rot.y - 90.0);
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.included(), &[0, 2]);
            assert_eq!(state.counter_text(), "Quedan 2 de 5 páginas");
        }
        _ => panic!("se esperaba el modo PDF"),
    }

    // Volver a Original e incluir de nuevo la página 3 con un clic en su tarjeta.
    assert!(click(&mut view, &theme, PDF_MODE_ORIGINAL, None).is_empty());
    assert!(click(&mut view, &theme, PDF_PAGE, Some(3)).is_empty());
    match &view.content {
        Content::Pdf(state) => assert_eq!(state.included(), &[0, 2, 3]),
        _ => panic!("se esperaba el modo PDF"),
    }
    // Reordenar: la página 0 pasa a la derecha → [2, 0, 3].
    assert!(click(&mut view, &theme, PDF_RIGHT, Some(0)).is_empty());
    match &view.content {
        Content::Pdf(state) => assert_eq!(state.included(), &[2, 0, 3]),
        _ => panic!("se esperaba el modo PDF"),
    }
    // Resultado refleja el reorden en vivo; Aplicar devuelve el orden final (0-based).
    assert!(click(&mut view, &theme, PDF_MODE_RESULT, None).is_empty());
    let hits = render(&mut view, &theme, SIZE);
    assert_eq!(sorted_by_x(&hits, PDF_ROTATE), vec![2, 0, 3]);
    assert!(find_region(&hits, PDF_ROTATE, Some(3)).is_some());
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::PdfPages {
            pages: vec![2, 0, 3]
        })]
    );

    // Ninguna: estado vacío en Resultado, aviso en el pie y Aplicar deshabilitado.
    let _ = click(&mut view, &theme, PDF_NONE, None);
    match &view.content {
        Content::Pdf(state) => {
            assert!(state.included().is_empty());
            assert!(state.status().1);
            assert!(state.apply().is_none());
            assert_eq!(state.counter_text(), "Quedan 0 de 5 páginas");
            assert!(
                state.status().0.contains("al menos una"),
                "{}",
                state.status().0
            );
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    assert!(find_region(&hits, PDF_ROTATE, None).is_none());
    assert!(find_region(&hits, PDF_EXCLUDE, None).is_none());
    assert!(find_region(&hits, PDF_MODE_RESULT, None).is_some());

    // Todas: vuelve al estado inicial (sin cambios) → Aplicar deshabilitado.
    let _ = click(&mut view, &theme, PDF_ALL, None);
    match &view.content {
        Content::Pdf(state) => {
            assert_eq!(state.included(), &[0, 1, 2, 3, 4]);
            assert_eq!(state.counter_text(), "Quedan 5 de 5 páginas");
        }
        _ => panic!("se esperaba el modo PDF"),
    }
    let _ = click(&mut view, &theme, PDF_MODE_ORIGINAL, None);
    assert!(find_region(&render(&mut view, &theme, SIZE), APPLY_ID, None).is_none());
    // La rueda no rompe aunque la rejilla quepa entera.
    view.handle_panel_event(PanelEvent::Wheel { delta: -120 });

    // Visor (initial None): sin selección, orden, giro ni pestañas; solo rejilla y scroll.
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Pdf, &path, "Ver PDF"),
        true,
    )
    .expect("pdf visor");
    let hits = render(&mut viewer, &theme, SIZE);
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    assert!(find_region(&hits, "preview.close", None).is_none());
    assert!(find_region(&hits, "preview.close_footer", None).is_none());
    for id in [
        PDF_MODE_ORIGINAL,
        PDF_MODE_RESULT,
        PDF_LEFT,
        PDF_RIGHT,
        PDF_EXCLUDE,
        PDF_ALL,
        PDF_NONE,
    ] {
        assert!(
            find_region(&hits, id, None).is_none(),
            "el visor no debe mostrar {id}"
        );
    }
    for page in 0..5u64 {
        assert!(find_region(&hits, PDF_PAGE, Some(page)).is_none());
        assert!(find_region(&hits, PDF_ROTATE, Some(page)).is_none());
    }
    assert_eq!(viewer.content.apply_state(), None);
    viewer.handle_panel_event(PanelEvent::Wheel { delta: -120 });
    let _ = render(&mut viewer, &Theme::light(), SIZE);
}

#[test]
fn pdf_resultado_rejilla_sin_filas_cortadas() {
    if need_sidecar("pdfium.dll").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("seis.pdf");
    fs::write(&path, make_pdf(&[(420.0, 595.0); 6])).expect("pdf de 6");
    let theme = Theme::dark();
    let request = PreviewRequest {
        kind: PreviewKind::Pdf,
        path: path.clone(),
        title: "Seis páginas".into(),
        initial: PreviewValues::PdfPages {
            pages: (0..6).collect(),
        },
    };
    let mut view = PreviewView::new(request, true).expect("pdf");
    let hits = render(&mut view, &theme, SIZE);
    // A 1000×640 caben 2 filas completas de 5 columnas: las 6 páginas se ven enteras.
    let bottom_limit = SIZE.1 - 64.0 - 12.0;
    let cells: Vec<_> = hits
        .regions()
        .iter()
        .filter(|region| region.id == PDF_PAGE)
        .collect();
    assert_eq!(cells.len(), 6);
    for cell in &cells {
        assert!(
            cell.rect.y >= 64.0 && cell.rect.y + cell.rect.h <= bottom_limit + 0.5,
            "tarjeta cortada: {:?}",
            cell.rect
        );
    }
    // Con 12 páginas hay 3 filas, pero solo se dibujan filas completas (5 celdas por fila).
    let many = dir.path().join("doce.pdf");
    fs::write(&many, make_pdf(&[(420.0, 595.0); 12])).expect("pdf de 12");
    let request = PreviewRequest {
        kind: PreviewKind::Pdf,
        path: many,
        title: "Doce páginas".into(),
        initial: PreviewValues::PdfPages {
            pages: (0..12).collect(),
        },
    };
    let mut view = PreviewView::new(request, true).expect("pdf de 12");
    let hits = render(&mut view, &theme, SIZE);
    let cells: Vec<_> = hits
        .regions()
        .iter()
        .filter(|region| region.id == PDF_PAGE)
        .collect();
    assert_eq!(cells.len() % 5, 0, "deben verse filas completas");
    assert_eq!(cells.len(), 10);
    for cell in &cells {
        assert!(
            cell.rect.y >= 64.0 && cell.rect.y + cell.rect.h <= bottom_limit + 0.5,
            "fila cortada: {:?}",
            cell.rect
        );
    }
    // La rueda baja una fila exacta: se ven las filas 2 y 3, también completas.
    view.handle_panel_event(PanelEvent::Wheel { delta: -120 });
    let hits = render(&mut view, &theme, SIZE);
    let mut pages: Vec<u64> = hits
        .regions()
        .iter()
        .filter(|region| region.id == PDF_PAGE)
        .map(|region| region.extra)
        .collect();
    pages.sort_unstable();
    assert_eq!(pages, vec![5, 6, 7, 8, 9, 10, 11]);
    for cell in hits.regions().iter().filter(|region| region.id == PDF_PAGE) {
        assert!(
            cell.rect.y >= 64.0 && cell.rect.y + cell.rect.h <= bottom_limit + 0.5,
            "fila cortada tras scroll: {:?}",
            cell.rect
        );
    }
    // Y en Resultado ocurre lo mismo: 11 incluidas → 3 filas (5 + 5 + 1) y, en la posición
    // de scroll actual, se ven 2 filas completas (5 + 1) sin ninguna tarjeta cortada.
    let _ = click(&mut view, &theme, PDF_PAGE, Some(5));
    let _ = click(&mut view, &theme, PDF_MODE_RESULT, None);
    let hits = render(&mut view, &theme, SIZE);
    let cells: Vec<_> = hits
        .regions()
        .iter()
        .filter(|region| region.id == PDF_ROTATE)
        .collect();
    assert_eq!(cells.len(), 6);
    for cell in &cells {
        assert!(
            cell.rect.y >= 64.0 && cell.rect.y + cell.rect.h <= bottom_limit + 0.5,
            "fila cortada en Resultado: {:?}",
            cell.rect
        );
    }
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
    assert!(find_region(&hits, TIME_PLAY, None).is_some());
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
            assert!(!state.is_video());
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

    // Activar Fin y arrastrar su tirador del 100 % al 75 %.
    let _ = click(&mut view, &theme, TIME_ACTIVE_END, None);
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w, y);
    assert!(view.pointer_move(track.x + track.w * 0.75, y, true));
    match &view.content {
        Content::Audio(state) => {
            assert_eq!(state.range.end_ms, 1_500);
            // El monitor sonoro sigue el tirador: la posición explorada es el fin.
            assert_eq!(state.scrub_ms(), Some(1_500));
        }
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

    // Arrastrar el centro de la selección [500, 1500] mueve el rango completo sin cambiar
    // su duración: pulsar al 50 % y mover al 75 % suma 0,5 s → [1000, 2000].
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.50, y);
    match &view.content {
        Content::Audio(state) => {
            assert!(state.range.range_drag.is_some());
            assert_eq!(state.range.drag, None);
            assert_eq!((state.range.start_ms, state.range.end_ms), (500, 1_500));
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(view.pointer_move(track.x + track.w * 0.75, y, true));
    match &view.content {
        Content::Audio(state) => assert_eq!(
            (state.range.start_ms, state.range.end_ms),
            (1_000, 2_000),
            "el rango se desplaza conservando 1 s"
        ),
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(view.pointer_move(track.x + track.w * 0.75, y, false));
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::TimeRange {
            start_ms: 1_000,
            end_ms: 2_000
        })]
    );

    // Todo vuelve al rango completo; con la selección completa el clic en la pista
    // coloca el tirador activo (Inicio) al 25 % (0,5 s).
    let _ = click(&mut view, &theme, TIME_ALL, None);
    let _ = click(&mut view, &theme, TIME_ACTIVE_START, None);
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.25, y);
    match &view.content {
        Content::Audio(state) => {
            assert_eq!((state.range.start_ms, state.range.end_ms), (500, 2_000));
            assert_eq!(state.range.drag, Some(Handle::Start));
        }
        _ => panic!("se esperaba el modo audio"),
    }
    let _ = click(&mut view, &theme, TIME_ALL, None);
    // Teclado: Mayús+Izquierda resta 1 s al tirador activo (Fin), limitado al inicio + mínimo.
    let _ = click(&mut view, &theme, TIME_ACTIVE_END, None);
    view.handle_panel_event(PanelEvent::Key {
        vk: VK_RIGHT,
        ctrl: false,
        shift: true,
    });
    match &view.content {
        Content::Audio(state) => assert_eq!(state.range.end_ms, 2_000),
        _ => panic!("se esperaba el modo audio"),
    }
    view.handle_panel_event(PanelEvent::Key {
        vk: VK_LEFT,
        ctrl: false,
        shift: true,
    });
    match &view.content {
        Content::Audio(state) => assert_eq!(state.range.end_ms, 1_000),
        _ => panic!("se esperaba el modo audio"),
    }
    assert_eq!(
        click(&mut view, &theme, APPLY_ID, None),
        vec![PreviewAction::Apply(PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 1_000
        })]
    );

    // Archivo inexistente: aviso humano corto.
    let missing = dir.path().join("no_existe.wav");
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Audio, &missing, "x"), true)
        .err()
        .expect("debe fallar");
    assert_eq!(error, "No se pudo leer el audio.");
    assert!(!error.contains("no_existe.wav"), "{error}");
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
    let request = PreviewRequest {
        kind: PreviewKind::Video,
        path: path.clone(),
        title: "Recortar vídeo".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 0,
        },
    };
    let mut view = PreviewView::new(request, true).expect("vídeo");
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, TIMELINE_ID, None).is_some());
    assert!(find_region(&hits, TIME_PLAY, None).is_some());
    assert!(find_region(&hits, TIME_STEP, None).is_some());
    assert!(find_region(&hits, TIME_ALL, None).is_some());
    assert!(find_region(&hits, TIME_ACTIVE_START, None).is_some());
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

    // Activar Fin y arrastrar su tirador del 100 % al 75 %.
    let _ = click(&mut view, &theme, TIME_ACTIVE_END, None);
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w, y);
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

    // Arrastrar el centro de la selección la desplaza conservando su duración.
    let selected_before = end - start;
    let mid_fraction = (start as f32 + end as f32) / 2.0 / duration as f32;
    let hits = render(&mut view, &theme, SIZE);
    let track = track_rect(
        find_region(&hits, TIMELINE_ID, None)
            .expect("timeline")
            .rect,
    );
    let y = track.y + track.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * mid_fraction, y);
    assert!(view.pointer_move(track.x + track.w * (mid_fraction + 0.10), y, true));
    match &view.content {
        Content::Video(state) => {
            assert_eq!(state.range.selected_ms(), selected_before);
            assert!(state.range.start_ms > start);
            assert!(state.range.end_ms > end);
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    assert!(view.pointer_move(track.x + track.w * (mid_fraction + 0.10), y, false));

    // Un WAV no sirve como vídeo.
    let wav = dir.path().join("solo_audio.wav");
    write_sample_wav(&wav, 1.0, 8_000);
    let error = PreviewView::new(PreviewRequest::new(PreviewKind::Video, &wav, "x"), true)
        .err()
        .expect("un wav no tiene vídeo");
    assert_eq!(error, "No se pudo leer el vídeo.");
}

#[test]
fn video_regla_scrub_y_visor_puro() {
    let Some(ffmpeg) = need_sidecar("ffmpeg") else {
        return;
    };
    if need_sidecar("ffprobe").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("scrub.mp4");
    if !make_sample_video(&ffmpeg, &path, 2.0, 320, 180) {
        return;
    }
    let theme = Theme::dark();
    let request = PreviewRequest {
        kind: PreviewKind::Video,
        path: path.clone(),
        title: "Explorar vídeo".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 0,
        },
    };
    let mut view = PreviewView::new(request, true).expect("vídeo");
    let hits = render(&mut view, &theme, SIZE);
    let card = find_region(&hits, TIMELINE_ID, None)
        .expect("timeline")
        .rect;
    let track = track_rect(card);
    let scrub = scrub_rect(card);
    let duration = match &view.content {
        Content::Video(state) => {
            assert_eq!(state.effective_playhead(), None);
            assert_eq!(state.scrub_ms(), None);
            assert!(!state.is_scrub_drag());
            state.range.duration_ms
        }
        _ => panic!("se esperaba el modo vídeo"),
    };
    // Clic en la regla al 75 %: aparece la cabeza y el monitor muestra ese fotograma.
    let y = scrub.y + scrub.h / 2.0;
    let _ = click_at(&mut view, &theme, track.x + track.w * 0.75, y);
    match &view.content {
        Content::Video(state) => {
            let ms = state.scrub_ms().expect("posición explorada");
            assert!((ms as i64 - duration as i64 * 3 / 4).abs() <= 5, "{ms}");
            assert_eq!(state.effective_playhead(), Some(ms));
            assert!(state.is_scrub_drag());
            assert!(state.monitor_frame_png().is_some(), "fotograma del monitor");
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    let hit_pts = render(&mut view, &theme, SIZE);
    assert!(find_region(&hit_pts, TIMELINE_ID, None).is_some());
    // Arrastrar por la regla mueve la vista previa; al soltar se muestra el fotograma.
    assert!(view.pointer_move(track.x + track.w * 0.25, y, true));
    match &view.content {
        Content::Video(state) => {
            let ms = state.scrub_ms().expect("posición explorada");
            assert!((ms as i64 - duration as i64 / 4).abs() <= 5, "{ms}");
            assert!(state.is_scrub_drag());
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    assert!(view.pointer_move(track.x + track.w * 0.25, y, false));
    match &view.content {
        Content::Video(state) => {
            assert!(!state.is_scrub_drag());
            assert!(state.scrub_ms().is_some());
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    // Reproducir limpia la exploración previa y prepara la reproducción.
    let _ = click(&mut view, &theme, TIME_PLAY, None);
    match &view.content {
        Content::Video(state) => {
            assert_eq!(state.scrub_ms(), None);
            assert_eq!(state.phase(), PlayPhase::Preparing);
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    let _ = view.handle_panel_event(PanelEvent::Escape);

    // Visor puro (sin valores aplicables): sin timeline editable ni scrub.
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Video, &path, "Ver vídeo"),
        true,
    )
    .expect("visor vídeo");
    let hits = render(&mut viewer, &theme, SIZE);
    assert!(find_region(&hits, TIMELINE_ID, None).is_none());
    let _ = click_at(&mut viewer, &theme, track.x + track.w * 0.5, y);
    match &viewer.content {
        Content::Video(state) => {
            assert_eq!(state.scrub_ms(), None);
            assert!(!state.is_scrub_drag());
            assert_eq!(state.range.drag, None);
            assert_eq!(state.range.range_drag, None);
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    let _ = render(&mut viewer, &Theme::light(), SIZE);
}

#[test]
fn reproductor_audio_play_stop_tick_limite_y_errores() {
    if need_sidecar("ffprobe").is_none() || need_sidecar("ffmpeg").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let path = dir.path().join("largo.wav");
    write_sample_wav(&path, 16.5, 16_000);
    let theme = Theme::dark();

    // Rango inicial [0, duración]: editable (no aplica cambios) y con 16.5 s seleccionados.
    let request = PreviewRequest {
        kind: PreviewKind::Audio,
        path: path.clone(),
        title: "Audio largo".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 0,
        },
    };
    let mut view = PreviewView::new(request, true).expect("audio");
    let output_log = Arc::new(Mutex::new(FakeOutputLog::default()));
    let source_log = Arc::new(Mutex::new(FakeLog::default()));
    let mut source = FakeSource::new(&source_log);
    source.pcm = vec![100_i16; 4410];
    inject_media(&mut view, source, Arc::clone(&output_log));

    // Antes de reproducir: sin ticks pendientes.
    assert!(!view.wants_ticks());
    assert!(!view.tick());

    // Reproducir: primer tick prepara (Preparando…) y el siguiente ya avanza.
    let _ = click(&mut view, &theme, TIME_PLAY, None);
    assert!(view.wants_ticks());
    match &view.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Preparing);
            assert_eq!(state.playhead_ms(), None);
        }
        _ => panic!("se esperaba el modo audio"),
    }
    let _ = render(&mut view, &theme, SIZE);
    assert!(view.tick());
    match &view.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Playing);
            assert_eq!(state.playhead_ms(), Some(0));
            // El tramo de 16.5 s se limita a los primeros 15 s.
            let notice = state.notice().expect("aviso de límite");
            assert!(notice.contains("15 s"), "{notice}");
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert_eq!(
        source_log.lock().unwrap().audio_calls,
        vec![(0, MAX_AUDIO_PLAY_MS, 44_100)]
    );
    assert_eq!(output_log.lock().unwrap().plays, vec![4410]);
    std::thread::sleep(Duration::from_millis(70));
    assert!(view.tick());
    let head = match &view.content {
        Content::Audio(state) => state.playhead_ms().expect("cabeza"),
        _ => panic!("se esperaba el modo audio"),
    };
    assert!(head > 0 && head < MAX_AUDIO_PLAY_MS, "cabeza {head}");
    // Repintar con la cabeza y el aviso.
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, TIME_PLAY, None).is_some());
    assert!(find_region(&hits, APPLY_ID, None).is_none());

    // Detener con el mismo botón: libera la salida y limpia la cabeza.
    let stops_before = output_log.lock().unwrap().stops;
    let _ = click(&mut view, &theme, TIME_PLAY, None);
    match &view.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.playhead_ms(), None);
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(output_log.lock().unwrap().stops > stops_before);
    assert!(!view.wants_ticks());
    assert!(!view.tick());

    // Cambiar el rango mientras suena detiene la reproducción y limpia el aviso.
    let _ = click(&mut view, &theme, TIME_PLAY, None);
    assert!(view.tick());
    let stops_before = output_log.lock().unwrap().stops;
    let _ = click(&mut view, &theme, TIME_STEP, Some(3)); // Inicio +1 s
    match &view.content {
        Content::Audio(state) => {
            assert_eq!(state.range.start_ms, 1_000);
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.playhead_ms(), None);
            assert_eq!(state.notice(), None);
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(output_log.lock().unwrap().stops > stops_before);
    assert!(!view.wants_ticks());

    // Rango corto: la reproducción termina sola al cumplirse la duración.
    let short = PreviewRequest {
        kind: PreviewKind::Audio,
        path: path.clone(),
        title: "Corto".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 200,
            end_ms: 320,
        },
    };
    let mut short_view = PreviewView::new(short, true).expect("audio corto");
    let short_output = Arc::new(Mutex::new(FakeOutputLog::default()));
    let short_source_log = Arc::new(Mutex::new(FakeLog::default()));
    let mut short_source = FakeSource::new(&short_source_log);
    short_source.pcm = vec![1_i16; 120];
    inject_media(&mut short_view, short_source, Arc::clone(&short_output));
    let _ = click(&mut short_view, &theme, TIME_PLAY, None);
    assert!(short_view.tick());
    assert_eq!(
        short_source_log.lock().unwrap().audio_calls,
        vec![(200, 120, 44_100)]
    );
    match &short_view.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Playing);
            assert_eq!(state.playhead_ms(), Some(200));
        }
        _ => panic!("se esperaba el modo audio"),
    }
    std::thread::sleep(Duration::from_millis(200));
    assert!(short_view.tick());
    match &short_view.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.playhead_ms(), None);
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(!short_view.wants_ticks());
    assert!(short_output.lock().unwrap().stops >= 1);

    // Visor de audio (initial None): sin timeline editable ni Aplicar; reproduce todo.
    let clip = dir.path().join("corto.wav");
    write_sample_wav(&clip, 0.3, 8_000);
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Audio, &clip, "Ver audio"),
        true,
    )
    .expect("visor audio");
    let hits = render(&mut viewer, &theme, SIZE);
    assert!(find_region(&hits, TIME_PLAY, None).is_some());
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    for id in [
        TIMELINE_ID,
        TIME_ACTIVE_START,
        TIME_ACTIVE_END,
        TIME_STEP,
        TIME_ALL,
        "preview.close",
        "preview.close_footer",
    ] {
        assert!(
            find_region(&hits, id, None).is_none(),
            "el visor no debe mostrar {id}"
        );
    }
    let viewer_output = Arc::new(Mutex::new(FakeOutputLog::default()));
    let viewer_log = Arc::new(Mutex::new(FakeLog::default()));
    let mut viewer_source = FakeSource::new(&viewer_log);
    viewer_source.pcm = vec![5_i16; 300];
    inject_media(&mut viewer, viewer_source, Arc::clone(&viewer_output));
    // Espacio también reproduce.
    viewer.handle_panel_event(PanelEvent::Key {
        vk: VK_SPACE,
        ctrl: false,
        shift: false,
    });
    assert!(viewer.tick());
    let calls = viewer_log.lock().unwrap().audio_calls.clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, 0);
    assert!(
        (250..=420).contains(&calls[0].1),
        "duración pedida {}",
        calls[0].1
    );
    match &viewer.content {
        Content::Audio(state) => assert_eq!(state.phase(), PlayPhase::Playing),
        _ => panic!("se esperaba el modo audio"),
    }
    // Escape detiene la salida y pide cerrar.
    let stops_before = viewer_output.lock().unwrap().stops;
    viewer.handle_panel_event(PanelEvent::Escape);
    assert_eq!(viewer.take_actions(), vec![PreviewAction::Close]);
    assert!(viewer_output.lock().unwrap().stops > stops_before);
    assert!(!viewer.wants_ticks());

    // Fallo al decodificar: aviso discreto y sin reproducción.
    let mut failing_source = FakeSource::new(&Arc::new(Mutex::new(FakeLog::default())));
    failing_source.audio_error = Some("fallo simulado de ffmpeg");
    inject_media(&mut viewer, failing_source, Arc::clone(&viewer_output));
    let _ = click(&mut viewer, &theme, TIME_PLAY, None);
    assert!(viewer.tick());
    match &viewer.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.notice(), Some("No se pudo reproducir el audio."));
        }
        _ => panic!("se esperaba el modo audio"),
    }
    assert!(!viewer.wants_ticks());

    // Fallo del dispositivo de salida: mismo aviso, sin sonar.
    let device_output = Arc::new(Mutex::new(FakeOutputLog::default()));
    device_output.lock().unwrap().error = Some("sin dispositivo".into());
    let mut ok_source = FakeSource::new(&Arc::new(Mutex::new(FakeLog::default())));
    ok_source.pcm = vec![1_i16; 120];
    inject_media(&mut viewer, ok_source, device_output);
    let _ = click(&mut viewer, &theme, TIME_PLAY, None);
    assert!(viewer.tick());
    match &viewer.content {
        Content::Audio(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.notice(), Some("No se pudo reproducir el audio."));
        }
        _ => panic!("se esperaba el modo audio"),
    }
}

#[test]
fn reproductor_video_fotogramas_tick_limite_y_errores() {
    let Some(ffmpeg) = need_sidecar("ffmpeg") else {
        return;
    };
    if need_sidecar("ffprobe").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let largo = dir.path().join("largo.mp4");
    if !make_sample_video(&ffmpeg, &largo, 12.0, 160, 90) {
        eprintln!(
            "[preview] se omite la prueba de reproducción de vídeo: no se pudo generar el MP4"
        );
        return;
    }
    let theme = Theme::dark();
    // Tramo de 12 s: el reproductor solo toma los primeros 10 s y avisa.
    let request = PreviewRequest {
        kind: PreviewKind::Video,
        path: largo.clone(),
        title: "Vídeo largo".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 12_000,
        },
    };
    let mut view = PreviewView::new(request, true).expect("vídeo largo");
    let output_log = Arc::new(Mutex::new(FakeOutputLog::default()));
    let source_log = Arc::new(Mutex::new(FakeLog::default()));
    let mut source = FakeSource::new(&source_log);
    source.frames = tiny_frames(4);
    inject_media(&mut view, source, Arc::clone(&output_log));
    // El vídeo de prueba no tiene audio: los fotogramas salen del doble.
    let _ = click(&mut view, &theme, TIME_PLAY, None);
    match &view.content {
        Content::Video(state) => assert_eq!(state.phase(), PlayPhase::Preparing),
        _ => panic!("se esperaba el modo vídeo"),
    }
    assert!(view.wants_ticks());
    assert!(view.tick());
    assert_eq!(
        source_log.lock().unwrap().frame_calls,
        vec![(0, MAX_VIDEO_PLAY_MS)]
    );
    match &view.content {
        Content::Video(state) => {
            assert_eq!(state.phase(), PlayPhase::Playing);
            assert_eq!(state.play_frame_count(), 4);
            assert_eq!(state.playhead_ms(), Some(0));
            let notice = state.notice().expect("aviso de límite");
            assert!(notice.contains("10 s"), "{notice}");
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    // El tramo pedido al doble es el limitado a 10 s.
    assert_eq!(MAX_VIDEO_PLAY_MS, 10_000);
    assert_eq!(MAX_AUDIO_PLAY_MS, 15_000);
    assert_eq!(VIDEO_PLAY_FPS, 8);
    std::thread::sleep(Duration::from_millis(80));
    assert!(view.tick());
    let head = match &view.content {
        Content::Video(state) => state.playhead_ms().expect("cabeza"),
        _ => panic!("se esperaba el modo vídeo"),
    };
    assert!(head > 0 && head < MAX_VIDEO_PLAY_MS, "cabeza {head}");
    // Se pinta el recuadro de vídeo con el fotograma y la cabeza sobre la timeline.
    let hits = render(&mut view, &theme, SIZE);
    assert!(find_region(&hits, TIME_PLAY, None).is_some());
    // Espacio detiene la reproducción.
    view.handle_panel_event(PanelEvent::Key {
        vk: VK_SPACE,
        ctrl: false,
        shift: false,
    });
    match &view.content {
        Content::Video(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.playhead_ms(), None);
            assert_eq!(state.play_frame_count(), 0);
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    assert!(!view.wants_ticks());

    // Vídeo corto: el rango se reproduce y termina solo.
    let clip = dir.path().join("clip.mp4");
    if !make_sample_video(&ffmpeg, &clip, 2.0, 160, 90) {
        return;
    }
    let request = PreviewRequest {
        kind: PreviewKind::Video,
        path: clip.clone(),
        title: "Vídeo corto".into(),
        initial: PreviewValues::TimeRange {
            start_ms: 500,
            end_ms: 650,
        },
    };
    let mut short = PreviewView::new(request, true).expect("vídeo corto");
    let short_output = Arc::new(Mutex::new(FakeOutputLog::default()));
    let short_log = Arc::new(Mutex::new(FakeLog::default()));
    let mut short_source = FakeSource::new(&short_log);
    short_source.frames = tiny_frames(2);
    inject_media(&mut short, short_source, Arc::clone(&short_output));
    let _ = click(&mut short, &theme, TIME_PLAY, None);
    assert!(short.tick());
    assert_eq!(short_log.lock().unwrap().frame_calls, vec![(500, 150)]);
    match &short.content {
        Content::Video(state) => {
            assert_eq!(state.phase(), PlayPhase::Playing);
            assert_eq!(state.playhead_ms(), Some(500));
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    std::thread::sleep(Duration::from_millis(220));
    assert!(short.tick());
    match &short.content {
        Content::Video(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.playhead_ms(), None);
            assert_eq!(state.notice(), None);
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    assert!(!short.wants_ticks());
    assert!(short_output.lock().unwrap().stops >= 1);

    // Error de extracción: aviso corto y sin reproducción.
    let mut failing = FakeSource::new(&Arc::new(Mutex::new(FakeLog::default())));
    failing.frames_error = Some("fallo simulado de ffmpeg");
    inject_media(&mut short, failing, Arc::clone(&short_output));
    let _ = click(&mut short, &theme, TIME_PLAY, None);
    assert!(short.tick());
    match &short.content {
        Content::Video(state) => {
            assert_eq!(state.phase(), PlayPhase::Idle);
            assert_eq!(state.notice(), Some("No se pudo reproducir el vídeo."));
            assert_eq!(state.playhead_ms(), None);
        }
        _ => panic!("se esperaba el modo vídeo"),
    }
    assert!(!short.wants_ticks());

    // Visor de vídeo (initial None): reproduce todo (hasta 10 s) sin timeline editable.
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Video, &clip, "Ver vídeo"),
        true,
    )
    .expect("visor vídeo");
    let hits = render(&mut viewer, &theme, SIZE);
    assert!(find_region(&hits, TIME_PLAY, None).is_some());
    assert!(find_region(&hits, APPLY_ID, None).is_none());
    for id in [TIMELINE_ID, TIME_ACTIVE_START, TIME_STEP, TIME_ALL] {
        assert!(
            find_region(&hits, id, None).is_none(),
            "no debe mostrar {id}"
        );
    }
    let viewer_log = Arc::new(Mutex::new(FakeLog::default()));
    let mut viewer_source = FakeSource::new(&viewer_log);
    viewer_source.frames = tiny_frames(2);
    inject_media(
        &mut viewer,
        viewer_source,
        Arc::new(Mutex::new(FakeOutputLog::default())),
    );
    let _ = click(&mut viewer, &theme, TIME_PLAY, None);
    assert!(viewer.tick());
    let calls = viewer_log.lock().unwrap().frame_calls.clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, 0);
    assert!(
        (1_900..=2_100).contains(&calls[0].1),
        "tramo pedido {}",
        calls[0].1
    );
}

#[test]
fn extraccion_real_de_fotogramas_y_audio_con_sidecars() {
    if need_sidecar("ffmpeg").is_none() || need_sidecar("ffprobe").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let video = dir.path().join("real.mp4");
    let ffmpeg = need_sidecar("ffmpeg").expect("ffmpeg");
    if !make_sample_video(&ffmpeg, &video, 1.0, 160, 90) {
        return;
    }
    let mut source = FfmpegSource;
    // 0.5 s a 8 fps ≈ 4 fotogramas PNG concatenados.
    let frames = source
        .extract_frames(&video, 200, 500)
        .expect("fotogramas reales");
    assert!(
        (3..=5).contains(&frames.len()),
        "fotogramas {}",
        frames.len()
    );
    for frame in &frames {
        assert_eq!(
            crate::media::png_dimensions(&frame.png),
            Some((frame.w, frame.h))
        );
        assert!(
            frame.w > 0 && frame.w <= 480 && frame.h > 0,
            "{}×{}",
            frame.w,
            frame.h
        );
    }
    // Audio: 0.3 s de un WAV de 1 s → unas 0.3 × 44100 muestras.
    let wav = dir.path().join("real.wav");
    write_sample_wav(&wav, 1.0, 16_000);
    let pcm = source
        .decode_audio(&wav, 200, 300, 44_100)
        .expect("PCM real");
    let expected = 300 * 44_100 / 1000;
    assert!(
        (pcm.len() as i64 - expected as i64).abs() < 4_410,
        "muestras {}",
        pcm.len()
    );
    assert!(pcm.iter().any(|&sample| sample != 0));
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
        (780.0, 520.0),
        (820.0, 560.0),
        (1000.0, 640.0),
        (1400.0, 900.0),
        (400.0, 300.0),
    ] {
        let _ = render(&mut view, &theme, size);
        let _ = render(&mut view, &Theme::light(), size);
    }
    // Vista sin recorte en tamaños pequeños.
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Image, &path, "Pequeña"),
        true,
    )
    .expect("visor");
    for size in [(620.0, 420.0), (780.0, 520.0), (400.0, 300.0)] {
        let _ = render(&mut viewer, &theme, size);
    }
}

#[test]
fn tamanos_pequenos_medios_y_pdf_no_panican() {
    let theme = Theme::dark();
    // Audio real: 0,8 s con rango parcial en 820×560 y 780×520.
    if need_sidecar("ffprobe").is_some() && need_sidecar("ffmpeg").is_some() {
        let dir = tempfile::tempdir().expect("temporal");
        let wav = dir.path().join("pequeno.wav");
        write_sample_wav(&wav, 0.8, 8_000);
        let request = PreviewRequest {
            kind: PreviewKind::Audio,
            path: wav.clone(),
            title: "Audio pequeño con nombre largo de prueba".into(),
            initial: PreviewValues::TimeRange {
                start_ms: 100,
                end_ms: 600,
            },
        };
        let mut audio = PreviewView::new(request, true).expect("audio");
        for size in [(820.0, 560.0), (780.0, 520.0)] {
            let hits = render(&mut audio, &theme, size);
            for id in [TIME_PLAY, TIME_ACTIVE_START, TIME_ACTIVE_END, TIME_ALL] {
                assert!(find_region(&hits, id, None).is_some(), "{id} en {size:?}");
            }
            // Los controles visibles no se solapan entre sí.
            let rects: Vec<Rect> = [
                find_region(&hits, TIME_PLAY, None),
                find_region(&hits, TIME_ACTIVE_START, None),
                find_region(&hits, TIME_ALL, None),
            ]
            .into_iter()
            .flatten()
            .map(|region| region.rect)
            .collect();
            for (index, a) in rects.iter().enumerate() {
                assert!(
                    a.x >= 16.0 && a.x + a.w <= size.0 - 16.0 + 0.5,
                    "control fuera de la ventana: {a:?}"
                );
                for b in rects.iter().skip(index + 1) {
                    let overlap = a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5;
                    assert!(!overlap, "controles solapados {a:?} y {b:?} en {size:?}");
                }
            }
            let steps: Vec<Rect> = hits
                .regions()
                .iter()
                .filter(|region| region.id == TIME_STEP)
                .map(|region| region.rect)
                .collect();
            for (index, a) in steps.iter().enumerate() {
                for b in steps.iter().skip(index + 1) {
                    let overlap = a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5;
                    assert!(!overlap, "pasos solapados {a:?} y {b:?}");
                }
                let all = find_region(&hits, TIME_ALL, None).expect("Todo").rect;
                assert!(
                    a.x + a.w <= all.x + 0.5,
                    "un paso pisa «Todo» en {size:?}: {a:?} vs {all:?}"
                );
            }
            let _ = render(&mut audio, &Theme::light(), size);
        }
        // Manual: sin rango inicial no hay controles de edición.
        let mut viewer = PreviewView::new(
            PreviewRequest::new(PreviewKind::Audio, &wav, "Ver audio"),
            true,
        )
        .expect("visor audio");
        for size in [(820.0, 560.0), (780.0, 520.0)] {
            let hits = render(&mut viewer, &theme, size);
            assert!(find_region(&hits, TIME_PLAY, None).is_some());
            assert!(find_region(&hits, TIME_ACTIVE_START, None).is_none());
        }
    }
    if need_sidecar("pdfium.dll").is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("temporal");
    let pdf_path = dir.path().join("pequeno.pdf");
    fs::write(&pdf_path, make_pdf(&[(420.0, 595.0); 5])).expect("pdf");
    let request = PreviewRequest {
        kind: PreviewKind::Pdf,
        path: pdf_path,
        title: "PDF pequeño".into(),
        initial: PreviewValues::PdfPages {
            pages: vec![0, 1, 2, 3, 4],
        },
    };
    let mut pdf = PreviewView::new(request, true).expect("pdf");
    for size in [(820.0, 560.0), (780.0, 520.0)] {
        let hits = render(&mut pdf, &theme, size);
        for id in [PDF_ALL, PDF_NONE, PDF_MODE_ORIGINAL, PDF_MODE_RESULT] {
            let region =
                find_region(&hits, id, None).unwrap_or_else(|| panic!("falta {id} en {size:?}"));
            assert!(
                region.rect.x >= 16.0 && region.rect.x + region.rect.w <= size.0 - 16.0 + 0.5,
                "{id} fuera de la ventana en {size:?}: {:?}",
                region.rect
            );
        }
        let _ = render(&mut pdf, &Theme::light(), size);
    }
    // En Resultado a 780×520 las tarjetas visibles no se cortan.
    let _ = click(&mut pdf, &theme, PDF_MODE_RESULT, None);
    let hits = render(&mut pdf, &theme, (780.0, 520.0));
    let bottom = 520.0 - 64.0 - 12.0;
    for region in hits
        .regions()
        .iter()
        .filter(|region| region.id == PDF_ROTATE)
    {
        assert!(
            region.rect.y >= 64.0 && region.rect.y + region.rect.h <= bottom + 0.5,
            "tarjeta cortada a 780×520: {:?}",
            region.rect
        );
    }
}

#[test]
fn timeline_tiradores_visibles_y_zona_de_agarre() {
    let (knob, grab) = (KNOB_DIAMETER, GRAB_HALF);
    assert!(knob >= 14.0, "pomo de {knob} DIP");
    assert!(grab >= 16.0, "agarre de {grab} DIP");
    let track = Rect::new(100.0, 50.0, 1000.0, 100.0);
    let mut state = crate::timeline::TimeRangeState::new(10_000, Some((2_000, 8_000)));
    // x del inicio = 100 + 200 = 300. A 15 DIP del tirador todavía se agarra el Inicio.
    let _ = state.press(315.0, track);
    assert_eq!(state.drag, Some(Handle::Start));
    assert_eq!(state.active, Handle::Start);
    assert_eq!((state.start_ms, state.end_ms), (2_000, 8_000));
    state.release();
    // A 15 DIP del fin se agarra el Fin (y pasa a ser el tirador activo).
    let xe = state.x_at_ms(state.end_ms, track);
    let _ = state.press(xe + 15.0, track);
    assert_eq!(state.drag, Some(Handle::End));
    assert_eq!(state.active, Handle::End);
    assert_eq!((state.start_ms, state.end_ms), (2_000, 8_000));
}

/// Prueba manual de la ventana real: abre una ventana ~0,5 s, pinta, pulsa Escape y
/// comprueba que se cierre; después abre otra y la cierra con la X del marco (WM_CLOSE).
/// Se ejecuta con:
/// `cargo test -p dux-preview ventana_real_abre_pinta_y_cierra -- --ignored --nocapture`.
#[test]
#[ignore = "abre una ventana real brevemente"]
fn ventana_real_abre_pinta_y_cierra() {
    use dux_platform::gfx::Device;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, PostMessageW, TranslateMessage, WM_CLOSE,
        WM_KEYDOWN,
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
    assert!(!window.wants_ticks(), "una imagen no necesita ticks");
    window.paint(&device, &theme).expect("primer dibujo");
    // Sin cierres internos ni «Copiar ruta»: solo la X del marco y Escape.
    for gone in ["preview.close", "preview.close_footer", "preview.copy"] {
        assert!(
            find_region(&window.view.hits, gone, None).is_none(),
            "no debe existir la región {gone}"
        );
    }
    assert!(find_region(&window.view.hits, OPEN_ID, None).is_some());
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

    // 2) Ruta autónoma: se cierra con la X del marco (WM_CLOSE → CloseRequested).
    let mut standalone = PreviewWindow::open(request, true).expect("abrir ventana autónoma");
    assert!(standalone.alive());
    standalone.paint(&device, &theme).expect("dibujo autónomo");
    assert!(find_region(&standalone.view.hits, "preview.close", None).is_none());
    assert!(find_region(&standalone.view.hits, "preview.close_footer", None).is_none());
    assert!(!standalone.wants_ticks());
    unsafe {
        let _ = PostMessageW(Some(standalone.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0));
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
        let actions = standalone.handle_events(&theme);
        if actions
            .iter()
            .any(|action| matches!(action, PreviewAction::Close))
        {
            closed = true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(closed, "la X del marco debe devolver PreviewAction::Close");
    assert!(!standalone.alive(), "la ventana debe quedar cerrada");
    drop(controller);
}

/// Genera capturas de la ronda 16 en `capturas-preview-r16/`:
/// `cargo test -p dux-preview snapshot_capturas_r16 -- --ignored --nocapture`.
#[test]
#[ignore = "genera capturas manuales en capturas-preview-r16"]
fn snapshot_capturas_r16() {
    init_com();
    let out_dir = Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-preview-r16");
    fs::create_dir_all(out_dir).expect("carpeta de capturas");
    let dir = tempfile::tempdir().expect("temporal");

    // Imagen 1280×800: visor y recorte.
    let png_path = dir.path().join("paisaje.png");
    write_sample_png(&png_path, 1280, 800);
    let mut viewer = PreviewView::new(
        PreviewRequest::new(PreviewKind::Image, &png_path, "Vista previa de imagen"),
        true,
    )
    .expect("visor de imagen");
    save_render(
        &mut viewer,
        &Theme::dark(),
        &out_dir.join("imagen-visor-oscuro.png"),
    );
    save_render(
        &mut viewer,
        &Theme::light(),
        &out_dir.join("imagen-visor-claro.png"),
    );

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
    save_render(
        &mut crop,
        &Theme::dark(),
        &out_dir.join("imagen-recorte-oscuro.png"),
    );
    save_render(
        &mut crop,
        &Theme::light(),
        &out_dir.join("imagen-recorte-claro.png"),
    );

    // PDF de 8 páginas: Original (excluidas tachadas) y Resultado (orden final y giro).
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
                pages: (0..8).collect(),
            },
        };
        let mut pdf = PreviewView::new(request, true).expect("pdf");
        let theme = Theme::dark();
        let _ = click(&mut pdf, &theme, PDF_PAGE, Some(2)); // excluir página 3
        let _ = click(&mut pdf, &theme, PDF_PAGE, Some(5)); // excluir página 6
        let _ = click(&mut pdf, &theme, PDF_LEFT, Some(4)); // mover la 5 antes de la 4
        let _ = click(&mut pdf, &theme, PDF_ROTATE, Some(1)); // 90°
        let _ = click(&mut pdf, &theme, PDF_ROTATE, Some(1)); // 180°
        let _ = click(&mut pdf, &theme, PDF_ROTATE, Some(6)); // 90°
        save_render(
            &mut pdf,
            &Theme::dark(),
            &out_dir.join("pdf-original-oscuro.png"),
        );
        save_render(
            &mut pdf,
            &Theme::light(),
            &out_dir.join("pdf-original-claro.png"),
        );
        let _ = click(&mut pdf, &Theme::dark(), PDF_MODE_RESULT, None);
        save_render(
            &mut pdf,
            &Theme::dark(),
            &out_dir.join("pdf-resultado-oscuro.png"),
        );
        save_render(
            &mut pdf,
            &Theme::light(),
            &out_dir.join("pdf-resultado-claro.png"),
        );
    }

    // Vídeo de 4 s con reproductor (fotogramas reales de ffmpeg, salida muda para no sonar).
    if need_sidecar("ffmpeg").is_some() && need_sidecar("ffprobe").is_some() {
        let ffmpeg = need_sidecar("ffmpeg").expect("ffmpeg");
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
            match &mut video.content {
                Content::Video(state) => state
                    .inject_playback(Box::new(FfmpegSource), Box::new(SilentOutput { played: 0 })),
                _ => panic!("se esperaba vídeo"),
            }
            let _ = click(&mut video, &Theme::dark(), TIME_PLAY, None);
            assert!(video.tick(), "preparar reproducción");
            std::thread::sleep(Duration::from_millis(260));
            assert!(video.tick());
            save_render(
                &mut video,
                &Theme::dark(),
                &out_dir.join("video-reproductor-oscuro.png"),
            );
            save_render(
                &mut video,
                &Theme::light(),
                &out_dir.join("video-reproductor-claro.png"),
            );
            let _ = video.handle_panel_event(PanelEvent::Escape);

            let mut video_viewer = PreviewView::new(
                PreviewRequest::new(PreviewKind::Video, &video_path, "Ver vídeo"),
                true,
            )
            .expect("visor de vídeo");
            save_render(
                &mut video_viewer,
                &Theme::dark(),
                &out_dir.join("video-visor-oscuro.png"),
            );
        } else {
            eprintln!("[preview] no se pudo generar el vídeo de ejemplo para las capturas");
        }

        // Audio de 4 s con forma de onda y reproductor.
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
        match &mut audio.content {
            Content::Audio(state) => {
                state.inject_playback(Box::new(FfmpegSource), Box::new(SilentOutput { played: 0 }))
            }
            _ => panic!("se esperaba audio"),
        }
        let _ = click(&mut audio, &Theme::dark(), TIME_PLAY, None);
        assert!(audio.tick(), "preparar reproducción de audio");
        std::thread::sleep(Duration::from_millis(180));
        assert!(audio.tick());
        save_render(
            &mut audio,
            &Theme::dark(),
            &out_dir.join("audio-reproductor-oscuro.png"),
        );
        save_render(
            &mut audio,
            &Theme::light(),
            &out_dir.join("audio-reproductor-claro.png"),
        );
        let _ = audio.handle_panel_event(PanelEvent::Escape);
    }
}

/// Genera capturas de la ronda 20 en `capturas-preview-r20/`:
/// `cargo test -p dux-preview snapshot_capturas_r20 -- --ignored --nocapture`.
#[test]
#[ignore = "genera capturas manuales en capturas-preview-r20"]
fn snapshot_capturas_r20() {
    init_com();
    let out_dir = Path::new(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-preview-r20");
    fs::create_dir_all(out_dir).expect("carpeta de capturas");
    let dir = tempfile::tempdir().expect("temporal");
    let dark = Theme::dark();
    let light = Theme::light();

    // Imagen 1280×800: recorte 16:9 en modo Recortar.
    let png_path = dir.path().join("paisaje.png");
    write_sample_png(&png_path, 1280, 800);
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
    let _ = click(&mut crop, &dark, IMAGE_MODE_CROP, None);
    let _ = click(&mut crop, &dark, IMAGE_RATIO, Some(3)); // 16:9
    save_render(&mut crop, &dark, &out_dir.join("imagen-recorte-oscuro.png"));
    save_render(&mut crop, &light, &out_dir.join("imagen-recorte-claro.png"));
    save_render_size(
        &mut crop,
        &dark,
        (780.0, 520.0),
        &out_dir.join("imagen-recorte-780x520-oscuro.png"),
    );

    // PDF de 8 páginas: resultado con excluidas, reordenada y girada.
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
                pages: (0..8).collect(),
            },
        };
        let mut pdf = PreviewView::new(request, true).expect("pdf");
        let _ = click(&mut pdf, &dark, PDF_PAGE, Some(2)); // excluir página 3
        let _ = click(&mut pdf, &dark, PDF_PAGE, Some(5)); // excluir página 6
        let _ = click(&mut pdf, &dark, PDF_LEFT, Some(4)); // mover la 5 antes de la 4
        let _ = click(&mut pdf, &dark, PDF_ROTATE, Some(1)); // 90°
        let _ = click(&mut pdf, &dark, PDF_ROTATE, Some(1)); // 180°
        let _ = click(&mut pdf, &dark, PDF_ROTATE, Some(6)); // 90°
        let _ = click(&mut pdf, &dark, PDF_MODE_RESULT, None);
        save_render(&mut pdf, &dark, &out_dir.join("pdf-resultado-oscuro.png"));
        save_render(&mut pdf, &light, &out_dir.join("pdf-resultado-claro.png"));
    }

    // Vídeo de 4 s: rango editable con tiradores y etiqueta, y reproducción en curso.
    if need_sidecar("ffmpeg").is_some() && need_sidecar("ffprobe").is_some() {
        let ffmpeg = need_sidecar("ffmpeg").expect("ffmpeg");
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
            save_render(&mut video, &dark, &out_dir.join("video-recorte-oscuro.png"));
            save_render(&mut video, &light, &out_dir.join("video-recorte-claro.png"));
            save_render_size(
                &mut video,
                &dark,
                (780.0, 520.0),
                &out_dir.join("video-recorte-780x520-oscuro.png"),
            );
            match &mut video.content {
                Content::Video(state) => state
                    .inject_playback(Box::new(FfmpegSource), Box::new(SilentOutput { played: 0 })),
                _ => panic!("se esperaba vídeo"),
            }
            let _ = click(&mut video, &dark, TIME_PLAY, None);
            assert!(video.tick(), "preparar reproducción");
            std::thread::sleep(Duration::from_millis(260));
            assert!(video.tick());
            save_render(
                &mut video,
                &dark,
                &out_dir.join("video-reproduciendo-oscuro.png"),
            );
            save_render(
                &mut video,
                &light,
                &out_dir.join("video-reproduciendo-claro.png"),
            );
            let _ = video.handle_panel_event(PanelEvent::Escape);

            // Audio de 4 s: rango editable con tiradores y etiqueta.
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
            save_render(&mut audio, &dark, &out_dir.join("audio-recorte-oscuro.png"));
            save_render(&mut audio, &light, &out_dir.join("audio-recorte-claro.png"));
            save_render_size(
                &mut audio,
                &dark,
                (780.0, 520.0),
                &out_dir.join("audio-recorte-780x520-oscuro.png"),
            );
        } else {
            eprintln!("[preview] no se pudo generar el vídeo de ejemplo para las capturas");
        }
    }
}

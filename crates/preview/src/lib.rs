//! Ventanas externas de vista previa visual de DUX (imagen, PDF, vídeo y audio).
//!
//! La ventana es una alternativa visual al formulario de Herramientas: se abre solo por
//! una acción explícita de la app y devuelve valores listos para aplicar al formulario
//! (`PreviewAction::Apply`) o cerrarse. La carga del contenido es síncrona y acotada
//! (60 páginas de PDF, 12 fotogramas de vídeo, 10 minutos de audio) para que `open`
//! devuelva un error claro de inmediato si el archivo o un sidecar no están disponibles.

mod common;
mod image_view;
mod media;
mod pdf_view;
mod timeline;

use std::path::PathBuf;
use std::sync::Arc;

use dux_platform::gfx::Device;
use dux_platform::window::{Panel, PanelEvent};
use dux_ui::painter::{Align, HitMap, Painter, Rect, TextStyle};
use dux_ui::{Theme, widgets};
use windows::Win32::Foundation::HWND;

use crate::common::{FOOTER_H, HEADER_H, PAD_X, fit_text, tr, tr_args};
use crate::image_view::ImageState;
use crate::media::MediaState;
use crate::pdf_view::PdfState;

pub use crate::pdf_view::page_count as pdf_page_count;

/// Tamaño cliente inicial de la ventana en DIPs.
pub const WINDOW_SIZE: (f32, f32) = (1000.0, 640.0);

/// Región del botón cerrar de la cabecera.
pub const CLOSE_ID: &str = "preview.close";
/// Región del botón Cerrar del pie.
pub const CLOSE_FOOTER_ID: &str = "preview.close_footer";
/// Región del botón Aplicar al formulario.
pub const APPLY_ID: &str = "preview.apply";
/// Región del botón Abrir archivo.
pub const OPEN_ID: &str = "preview.open";
/// Región del botón Copiar ruta.
pub const COPY_ID: &str = "preview.copy";

/// Tipo de contenido de la vista previa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Image,
    Pdf,
    Video,
    Audio,
}

/// Valores que la ventana puede devolver para aplicar al formulario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewValues {
    /// Sin valores aplicables (solo vista previa).
    None,
    /// Recorte de imagen en píxeles originales.
    ImageCrop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// Rango de tiempo en milisegundos dentro del archivo.
    TimeRange { start_ms: u64, end_ms: u64 },
    /// Páginas incluidas (índices 0-based) en el orden final deseado.
    PdfPages { pages: Vec<usize> },
}

/// Petición para abrir la ventana de vista previa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRequest {
    pub kind: PreviewKind,
    pub path: PathBuf,
    pub title: String,
    pub initial: PreviewValues,
}

impl PreviewRequest {
    pub fn new(kind: PreviewKind, path: impl Into<PathBuf>, title: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
            title: title.into(),
            initial: PreviewValues::None,
        }
    }
}

/// Acciones que la ventana entrega a la aplicación.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewAction {
    /// Valores listos para volcar en el formulario de Herramientas.
    Apply(PreviewValues),
    /// Copiar un texto (la ruta del archivo de origen).
    Copy(String),
    /// Abrir un destino con la app predeterminada (la ruta del archivo de origen).
    Open(String),
    /// El usuario pidió cerrar (botón Cerrar, X de la ventana o Escape); la ventana ya se cerró.
    Close,
}

enum Content {
    Image(ImageState),
    Pdf(PdfState),
    Video(MediaState),
    Audio(MediaState),
}

impl Content {
    fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        body: Rect,
        hover: Option<(&'static str, u64)>,
    ) -> dux_ui::Result<()> {
        match self {
            Content::Image(state) => state.draw(painter, theme, body, hover),
            Content::Pdf(state) => state.draw(painter, theme, body, hover),
            Content::Video(state) | Content::Audio(state) => {
                state.draw(painter, theme, body, hover)
            }
        }
    }

    fn apply_state(&self) -> Option<bool> {
        match self {
            Content::Image(state) => state.apply_state(),
            Content::Pdf(state) => state.apply_state(),
            Content::Video(state) | Content::Audio(state) => state.apply_state(),
        }
    }

    fn apply(&self) -> Option<PreviewValues> {
        match self {
            Content::Image(state) => state.apply(),
            Content::Pdf(state) => state.apply(),
            Content::Video(state) | Content::Audio(state) => state.apply(),
        }
    }

    fn status(&self) -> (String, bool) {
        match self {
            Content::Image(state) => state.status(),
            Content::Pdf(state) => state.status(),
            Content::Video(state) | Content::Audio(state) => state.status(),
        }
    }

    fn click(&mut self, id: &'static str, extra: u64, x: f32, y: f32) -> bool {
        match self {
            Content::Image(state) => state.click(id, extra, x, y),
            Content::Pdf(state) => state.click(id, extra, x, y),
            Content::Video(state) | Content::Audio(state) => state.click(id, extra, x, y),
        }
    }

    fn pointer_move(&mut self, x: f32, y: f32, held: bool) -> bool {
        match self {
            Content::Image(state) => state.pointer_move(x, y, held),
            Content::Pdf(state) => state.pointer_move(x, y, held),
            Content::Video(state) | Content::Audio(state) => state.pointer_move(x, y, held),
        }
    }

    fn end_drag(&mut self) -> bool {
        match self {
            Content::Image(state) => state.end_drag(),
            Content::Pdf(state) => state.end_drag(),
            Content::Video(state) | Content::Audio(state) => state.end_drag(),
        }
    }

    fn wheel(&mut self, delta: i32, pointer: (f32, f32)) -> bool {
        match self {
            Content::Image(state) => state.wheel(delta, pointer),
            Content::Pdf(state) => state.wheel(delta),
            Content::Video(state) | Content::Audio(state) => state.wheel(delta, pointer),
        }
    }

    fn key(&mut self, vk: u32, shift: bool) -> bool {
        match self {
            Content::Image(state) => state.key(vk, shift),
            Content::Pdf(state) => state.key(vk, shift),
            Content::Video(state) | Content::Audio(state) => state.key(vk, shift),
        }
    }
}

/// Vista sin ventana: toda la lógica de dibujo e interacción de la vista previa.
/// Útil para pruebas y capturas con `BitmapTarget`; la ventana real la envuelve [`PreviewWindow`].
pub struct PreviewView {
    request: PreviewRequest,
    dark: bool,
    subtitle: String,
    content: Content,
    hits: HitMap,
    actions: Vec<PreviewAction>,
    hover: Option<(&'static str, u64)>,
    last_pointer: (f32, f32),
}

impl PreviewView {
    /// Carga el contenido de la petición. Devuelve un error legible si el archivo o un
    /// sidecar (PDFium, ffprobe, ffmpeg) no están disponibles.
    pub fn new(request: PreviewRequest, dark: bool) -> Result<Self, String> {
        let (content, subtitle) = match request.kind {
            PreviewKind::Image => {
                let (state, subtitle) = ImageState::load(&request)?;
                (Content::Image(state), subtitle)
            }
            PreviewKind::Pdf => {
                let (state, subtitle) = PdfState::load(&request)?;
                (Content::Pdf(state), subtitle)
            }
            PreviewKind::Video => {
                let (state, subtitle) = MediaState::load(&request)?;
                (Content::Video(state), subtitle)
            }
            PreviewKind::Audio => {
                let (state, subtitle) = MediaState::load(&request)?;
                (Content::Audio(state), subtitle)
            }
        };
        Ok(Self {
            request,
            dark,
            subtitle,
            content,
            hits: HitMap::default(),
            actions: Vec::new(),
            hover: None,
            last_pointer: (0.0, 0.0),
        })
    }

    pub fn request(&self) -> &PreviewRequest {
        &self.request
    }

    pub fn dark(&self) -> bool {
        self.dark
    }

    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
    }

    /// Guarda el mapa de regiones de la última escena dibujada (para clics y hover).
    pub fn set_hits(&mut self, hits: HitMap) {
        self.hits = hits;
    }

    /// Acciones generadas desde la última llamada (las devueltas por `handle_panel_event`
    /// ya se consumen ahí; `PreviewWindow` usa esta cola).
    pub fn take_actions(&mut self) -> Vec<PreviewAction> {
        std::mem::take(&mut self.actions)
    }

    fn kind_glyph(&self) -> &'static str {
        match self.request.kind {
            PreviewKind::Image => "\u{E8B9}",
            PreviewKind::Pdf => "\u{E7C3}",
            PreviewKind::Video => "\u{E714}",
            PreviewKind::Audio => "\u{E767}",
        }
    }

    /// Dibuja la vista completa (cabecera, tarjeta de contenido y pie) en `size` DIPs.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> dux_ui::Result<()> {
        let w = size.0.max(1.0);
        let h = size.1.max(1.0);
        painter.clear(theme.window);
        let pad = PAD_X;

        // Cabecera: emblema, título, subtítulo y acciones.
        let badge = Rect::new(pad, 14.0, 36.0, 36.0);
        widgets::icon_badge(painter, badge, self.kind_glyph(), theme.text, 18.0)?;
        let close_rect = Rect::new(w - pad - 32.0, 16.0, 32.0, 32.0);
        common::draw_icon_button(
            painter,
            theme,
            CLOSE_ID,
            0,
            close_rect,
            "\u{E711}",
            self.hover == Some((CLOSE_ID, 0)),
        )?;
        let mut right = close_rect.x - 10.0;
        if w >= 720.0 {
            let copy_label = tr("preview.copy_path", "Copiar ruta");
            let copy_w = painter.measure_text(&copy_label, 12.5, 600) + 28.0;
            let copy_rect = Rect::new(right - copy_w, 17.0, copy_w, 30.0);
            common::draw_button(
                painter,
                theme,
                COPY_ID,
                0,
                copy_rect,
                &copy_label,
                false,
                true,
                self.hover == Some((COPY_ID, 0)),
            )?;
            right = copy_rect.x - 8.0;
            let open_label = tr("preview.open_file", "Abrir");
            let open_w = painter.measure_text(&open_label, 12.5, 600) + 28.0;
            let open_rect = Rect::new(right - open_w, 17.0, open_w, 30.0);
            common::draw_button(
                painter,
                theme,
                OPEN_ID,
                0,
                open_rect,
                &open_label,
                false,
                true,
                self.hover == Some((OPEN_ID, 0)),
            )?;
            right = open_rect.x - 8.0;
        }
        let text_x = badge.x + badge.w + 12.0;
        let text_w = (right - text_x).max(0.0);
        if text_w > 12.0 {
            let title_source = if self.request.title.trim().is_empty() {
                common::file_name(&self.request.path)
            } else {
                self.request.title.clone()
            };
            let title = fit_text(painter, &title_source, text_w, 17.5, 700);
            painter.text(
                &title,
                Rect::new(text_x, 10.0, text_w, 26.0),
                TextStyle::new(17.5, 700, theme.text, Align::Left),
            )?;
            let subtitle = fit_text(painter, &self.subtitle, text_w, 11.5, 400);
            painter.text(
                &subtitle,
                Rect::new(text_x, 36.0, text_w, 18.0),
                TextStyle::new(11.5, 400, theme.muted, Align::Left),
            )?;
        }

        // Cuerpo: tarjeta con el modo activo.
        let body = Rect::new(
            pad,
            HEADER_H,
            (w - pad * 2.0).max(0.0),
            (h - HEADER_H - FOOTER_H).max(0.0),
        );
        if body.w > 8.0 && body.h > 8.0 {
            common::draw_card(painter, theme, body)?;
            painter.push_clip(Rect::new(
                body.x + 1.0,
                body.y + 1.0,
                (body.w - 2.0).max(0.0),
                (body.h - 2.0).max(0.0),
            ));
            let result = self.content.draw(painter, theme, body, self.hover);
            painter.pop_clip();
            result?;
        }

        // Pie: estado y acciones.
        let foot_y = h - FOOTER_H;
        painter.hline(pad, foot_y, (w - pad * 2.0).max(0.0), 1.0, theme.line)?;
        let close_label = tr("preview.close", "Cerrar");
        let close_w = (painter.measure_text(&close_label, 12.5, 600) + 36.0).max(88.0);
        let btn_h = 34.0;
        let btn_y = foot_y + (FOOTER_H - btn_h) / 2.0;
        let close_rect = Rect::new(w - pad - close_w, btn_y, close_w, btn_h);
        common::draw_button(
            painter,
            theme,
            CLOSE_FOOTER_ID,
            0,
            close_rect,
            &close_label,
            false,
            true,
            self.hover == Some((CLOSE_FOOTER_ID, 0)),
        )?;
        let mut left_limit = close_rect.x - 12.0;
        if let Some(enabled) = self.content.apply_state() {
            let apply_label = tr("preview.apply", "Aplicar al formulario");
            let apply_w = (painter.measure_text(&apply_label, 12.5, 600) + 40.0).max(150.0);
            let apply_rect = Rect::new(left_limit - apply_w, btn_y, apply_w, btn_h);
            common::draw_button(
                painter,
                theme,
                APPLY_ID,
                0,
                apply_rect,
                &apply_label,
                true,
                enabled,
                self.hover == Some((APPLY_ID, 0)),
            )?;
            left_limit = apply_rect.x - 12.0;
        }
        let (status, warning) = self.content.status();
        let status_w = (left_limit - (pad + 4.0)).max(0.0);
        if status_w > 12.0 {
            let status = fit_text(painter, &status, status_w, 12.0, 500);
            let color = if warning {
                theme.warning()
            } else {
                theme.muted
            };
            painter.text(
                &status,
                Rect::new(pad + 4.0, foot_y, status_w, FOOTER_H),
                TextStyle::new(12.0, 500, color, Align::Left),
            )?;
        }
        Ok(())
    }

    /// Clic en `(x, y)` DIPs usando el último mapa de regiones dibujado.
    fn click(&mut self, x: f32, y: f32) -> bool {
        self.last_pointer = (x, y);
        let Some(region) = self.hits.hit_region(x, y) else {
            return self.content.end_drag();
        };
        let (id, extra) = (region.id, region.extra);
        match id {
            CLOSE_ID | CLOSE_FOOTER_ID => {
                self.actions.push(PreviewAction::Close);
                return false;
            }
            APPLY_ID => {
                if let Some(values) = self.content.apply() {
                    self.actions.push(PreviewAction::Apply(values));
                }
                return false;
            }
            OPEN_ID => {
                self.actions.push(PreviewAction::Open(
                    self.request.path.to_string_lossy().into_owned(),
                ));
                return false;
            }
            COPY_ID => {
                self.actions.push(PreviewAction::Copy(
                    self.request.path.to_string_lossy().into_owned(),
                ));
                return false;
            }
            _ => {}
        }
        let hover_changed = self.hover != Some((id, extra));
        self.hover = Some((id, extra));
        let drag_closed = self.content.end_drag();
        let state_changed = self.content.click(id, extra, x, y);
        hover_changed || drag_closed || state_changed
    }

    /// Movimiento del puntero (`held` = botón izquierdo pulsado ahora mismo).
    fn pointer_move(&mut self, x: f32, y: f32, held: bool) -> bool {
        self.last_pointer = (x, y);
        let hit = self
            .hits
            .hit_region(x, y)
            .map(|region| (region.id, region.extra));
        let mut changed = false;
        let dragging = self.content.pointer_move(x, y, held);
        if dragging {
            changed = true;
        }
        // Mientras se arrastra no se cambia el resaltado para no parpadear.
        if !dragging && self.hover != hit {
            self.hover = hit;
            changed = true;
        }
        changed
    }

    fn wheel(&mut self, delta: i32) -> bool {
        self.content.wheel(delta, self.last_pointer)
    }

    fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if ctrl {
            return false;
        }
        self.content.key(vk, shift)
    }

    /// Procesa un evento de la ventana. Devuelve `true` si hay que repintar.
    pub fn handle_panel_event(&mut self, event: PanelEvent) -> bool {
        match event {
            PanelEvent::Paint | PanelEvent::DpiChanged | PanelEvent::ThemeChanged => true,
            PanelEvent::CloseRequested | PanelEvent::Escape => {
                self.actions.push(PreviewAction::Close);
                false
            }
            PanelEvent::Click { x, y } => self.click(x, y),
            PanelEvent::MouseMove { x, y } => self.pointer_move(x, y, common::left_button_down()),
            PanelEvent::Wheel { delta } => self.wheel(delta),
            PanelEvent::Key { vk, ctrl, shift } => self.key(vk, ctrl, shift),
            PanelEvent::Char(_) => false,
        }
    }
}

/// Ventana externa de vista previa (envuelve un `Panel` Win32 con cromo nativo).
pub struct PreviewWindow {
    panel: Panel,
    // El dispositivo con el que se creó la ventana (el mismo de la app en `open_with_host`).
    device: Arc<Device>,
    view: PreviewView,
    dirty: bool,
}

impl PreviewWindow {
    /// Abre la ventana reutilizando el dispositivo y el `notify` de la app (recomendado
    /// para `main.rs`: los eventos de la ventana llegan como `Event::Panel` al overlay).
    /// Debe llamarse en el hilo de UI. Si la carga falla devuelve `Err` sin crear ventana.
    pub fn open_with_host(
        request: PreviewRequest,
        dark: bool,
        device: Arc<Device>,
        notify: HWND,
    ) -> Result<Self, String> {
        let view = PreviewView::new(request, dark)?;
        let title_source = if view.request.title.trim().is_empty() {
            common::file_name(&view.request.path)
        } else {
            view.request.title.clone()
        };
        let title = format!(
            "{} — {}",
            tr("preview.window_title", "Vista previa"),
            title_source
        );
        let panel = Panel::create(
            Arc::clone(&device),
            notify,
            &title,
            WINDOW_SIZE.0,
            WINDOW_SIZE.1,
        )
        .map_err(|error| {
            tr_args(
                "preview.error.window",
                "No se pudo abrir la ventana de vista previa: {detail}",
                &[("detail", &error.to_string())],
            )
        })?;
        panel.set_dark_title(dark);
        Ok(Self {
            panel,
            device,
            view,
            dirty: true,
        })
    }

    /// Abre la ventana como alternativa autónoma: crea su propio `Device` (requiere el
    /// `DispatcherQueue` del hilo de UI) y no avisa al overlay, así que la app debe
    /// bombear eventos y repintar con su propio temporizador. Prefiere [`Self::open_with_host`].
    pub fn open(request: PreviewRequest, dark: bool) -> Result<Self, String> {
        let device = Device::new().map_err(|error| {
            tr_args(
                "preview.error.device",
                "No se pudo crear el dispositivo gráfico de la vista previa: {detail}",
                &[("detail", &error.to_string())],
            )
        })?;
        Self::open_with_host(request, dark, Arc::new(device), HWND(std::ptr::null_mut()))
    }

    /// Sincroniza el tamaño con la ventana, dibuja la vista en la superficie y guarda
    /// las regiones para los clics. Debe llamarse tras `handle_events` si hubo cambios.
    /// El `device` se acepta por comodidad de la app; el dibujo usa el dispositivo con el
    /// que se creó la ventana (compartido con ella en `open_with_host`).
    pub fn paint(&mut self, _device: &Device, theme: &Theme) -> Result<(), String> {
        self.panel.sync_size().map_err(|error| {
            tr_args(
                "preview.error.paint",
                "No se pudo dibujar la vista previa: {detail}",
                &[("detail", &error.to_string())],
            )
        })?;
        let size = self.panel.size_dip();
        let dark = !theme.is_light;
        if self.view.dark() != dark {
            self.view.set_dark(dark);
            self.panel.set_dark_title(dark);
        }
        let view = &mut self.view;
        let hits = dux_ui::paint(
            self.panel.surface(),
            self.device.dwrite(),
            self.panel.scale(),
            |painter| view.draw(painter, theme, size),
        )
        .map_err(|error| {
            tr_args(
                "preview.error.paint",
                "No se pudo dibujar la vista previa: {detail}",
                &[("detail", &error.to_string())],
            )
        })?;
        self.view.set_hits(hits);
        self.dirty = false;
        Ok(())
    }

    /// Drena los eventos de la ventana, actualiza el estado y devuelve las acciones
    /// nuevas (Aplicar, Copiar, Abrir, Cerrar). Si llega Cerrar/Escape/X, la ventana
    /// ya queda cerrada (`alive()` pasa a `false`).
    pub fn handle_events(&mut self, theme: &Theme) -> Vec<PreviewAction> {
        let events = self.panel.drain_events();
        if events.is_empty() {
            return self.view.take_actions();
        }
        let dark = !theme.is_light;
        if self.view.dark() != dark {
            self.view.set_dark(dark);
            self.panel.set_dark_title(dark);
            self.dirty = true;
        }
        for event in events {
            if self.view.handle_panel_event(event) {
                self.dirty = true;
            }
        }
        let actions = self.view.take_actions();
        if actions
            .iter()
            .any(|action| matches!(action, PreviewAction::Close))
        {
            self.panel.close();
        }
        actions
    }

    /// Acciones pendientes que no se devolvieron por `handle_events`.
    pub fn take_actions(&mut self) -> Vec<PreviewAction> {
        self.view.take_actions()
    }

    /// `true` si hubo cambios desde el último `paint` (para decidir si repintar).
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn alive(&self) -> bool {
        self.panel.alive()
    }

    pub fn close(&self) {
        self.panel.close();
    }

    pub fn focus(&self) {
        self.panel.focus();
    }

    pub fn hwnd(&self) -> HWND {
        self.panel.hwnd()
    }

    pub fn set_dark_title(&self, dark: bool) {
        self.panel.set_dark_title(dark);
    }

    /// Dibuja la vista en un pintor cualquiera (pruebas y capturas con `BitmapTarget`).
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> dux_ui::Result<()> {
        self.view.draw(painter, theme, size)
    }
}

#[cfg(test)]
#[path = "../tests/unit/preview_tests.rs"]
mod tests;

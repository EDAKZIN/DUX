//! Almacenamiento: unidades del equipo con su espacio y uso.
//!
//! Los datos se leen con Win32 (`GetLogicalDriveStringsW`, `GetVolumeInformationW`,
//! `GetDiskFreeSpaceExW` y `DeviceIoControl` para distinguir SSD/HDD y USB). La vista
//! embebida es autónoma: no depende de la vista compacta o extendida de Rendimiento.

use std::ffi::c_void;
use std::mem::size_of;
use std::time::{Duration, Instant};

use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::theme::Rgba;
use dux_ui::widgets;
use dux_ui::{Result, Theme};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeUsb, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_DESCRIPTOR_HEADER, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE,
};
use windows::core::PCWSTR;

/// Región del botón «Actualizar».
pub const STORAGE_REFRESH: &str = "performance.storage.refresh";
/// Región de cada tarjeta de unidad; `extra` es el índice en [`StoragePanel::drives`].
pub const STORAGE_ROW: &str = "performance.storage.row";

/// Cada cuánto se vuelven a leer las unidades con la vista abierta.
pub const STORAGE_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
/// Porcentaje de uso a partir del cual la barra pasa a color de peligro (estrictamente mayor).
pub const STORAGE_ALERT_PERCENT: f32 = 90.0;
/// Alto de cada tarjeta de unidad en DIPs.
const ROW_H: f32 = 58.0;
/// Separación vertical entre tarjetas.
const ROW_GAP: f32 = 8.0;
/// Alto de la fila superior (resumen y botón Actualizar).
const TOP_H: f32 = 26.0;
/// Inicio de la lista bajo la fila superior.
const LIST_TOP: f32 = 34.0;
/// Muescas de rueda por fila: una muesca avanza dos filas.
const WHEEL_ROWS: f32 = 2.0;
/// Margen lateral del área embebida.
const MARGIN: f32 = 14.0;
const SCROLLBAR_SPACE: f32 = 10.0;
const THUMB_WIDTH: f32 = 4.0;
const THUMB_MIN: f32 = 22.0;
const CARD_RADIUS: f32 = 14.0;
const ICON_SIDE: f32 = 40.0;
const REFRESH_W: f32 = 84.0;
/// Glifo de disco duro (Segoe Fluent Icons / Segoe MDL2 Assets).
const DRIVE_GLYPH: &str = "\u{EDA2}";
const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];

/// Tipo de unidad mostrado en la ficha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    Ssd,
    Hdd,
    Usb,
    Removable,
    Network,
    Cd,
    Unknown,
}

impl StorageKind {
    /// Clave i18n del nombre visible.
    pub fn label_key(self) -> &'static str {
        match self {
            StorageKind::Ssd => "performance.storage.kind.ssd",
            StorageKind::Hdd => "performance.storage.kind.hdd",
            StorageKind::Usb => "performance.storage.kind.usb",
            StorageKind::Removable => "performance.storage.kind.removable",
            StorageKind::Network => "performance.storage.kind.network",
            StorageKind::Cd => "performance.storage.kind.cd",
            StorageKind::Unknown => "performance.storage.kind.unknown",
        }
    }

    /// Texto de respaldo si la clave no está en los locales.
    pub fn fallback(self) -> &'static str {
        match self {
            StorageKind::Ssd => "SSD",
            StorageKind::Hdd => "HDD",
            StorageKind::Usb => "USB",
            StorageKind::Removable => "Extraíble",
            StorageKind::Network => "Red",
            StorageKind::Cd => "CD",
            StorageKind::Unknown => "Disco",
        }
    }
}

/// Datos de una unidad de almacenamiento.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageDrive {
    /// Letra de unidad, sin dos puntos (`'C'`).
    pub letter: char,
    /// Etiqueta del volumen; puede estar vacía.
    pub label: String,
    /// Sistema de archivos (NTFS, FAT32, exFAT…); puede estar vacío.
    pub file_system: String,
    pub kind: StorageKind,
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

impl StorageDrive {
    /// Letra con dos puntos (`"C:"`).
    pub fn mount(&self) -> String {
        format!("{}:", self.letter)
    }

    /// Fracción usada `0..=1`.
    pub fn used_fraction(&self) -> f32 {
        used_fraction(self.total, self.used)
    }

    /// Porcentaje usado `0..=100`.
    pub fn used_percent(&self) -> f32 {
        used_percent(self.total, self.used)
    }
}

/// Totales del conjunto de unidades.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StorageSummary {
    pub count: usize,
    pub total: u64,
    pub used: u64,
    pub free: u64,
    pub percent: f32,
}

/// Fracción usada `0..=1`; 0 si el total es 0 y saturada si el usado lo supera.
pub fn used_fraction(total: u64, used: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (used as f64 / total as f64).clamp(0.0, 1.0) as f32
}

/// Porcentaje usado `0..=100`.
pub fn used_percent(total: u64, used: u64) -> f32 {
    used_fraction(total, used) * 100.0
}

/// Color de la barra de uso: `theme.load` normalmente y `theme.danger` por encima del 90 %.
pub fn bar_color(percent: f32, theme: &Theme) -> Rgba {
    if percent.is_finite() && percent > STORAGE_ALERT_PERCENT {
        theme.danger
    } else {
        theme.load
    }
}

/// Tamaño legible en base 1024 con un decimal y coma o punto según `decimal`:
/// `"402,6 GB"`, `"1,0 TB"`. Por debajo de 1 KB se muestran bytes enteros.
pub fn format_storage_bytes(bytes: u64, decimal: char) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let mut rounded = (value * 10.0).round() / 10.0;
    if rounded >= 1024.0 && unit < UNITS.len() - 1 {
        rounded = (rounded / 1024.0 * 10.0).round() / 10.0;
        unit += 1;
    }
    let text = format!("{rounded:.1}").replace('.', &decimal.to_string());
    format!("{text} {}", UNITS[unit])
}

/// Separador decimal del idioma activo: coma en español, punto en el resto.
pub fn decimal_separator() -> char {
    if dux_core::i18n::language() == "es" {
        ','
    } else {
        '.'
    }
}

/// Tamaño legible con el separador decimal del idioma activo.
pub fn format_storage_bytes_localized(bytes: u64) -> String {
    format_storage_bytes(bytes, decimal_separator())
}

/// Porcentaje redondeado sin decimales (`"90 %"`), acotado a `0..=100`.
pub fn format_percent(percent: f32) -> String {
    let percent = if percent.is_finite() {
        percent.clamp(0.0, 100.0)
    } else {
        0.0
    };
    format!("{percent:.0} %")
}

/// Sustituye los marcadores `{clave}` de una plantilla por sus valores.
pub fn fill_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (name, value) in values {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Suma capacidades y uso de todas las unidades. El porcentaje usa el total agregado.
pub fn summarize(drives: &[StorageDrive]) -> StorageSummary {
    let mut summary = StorageSummary {
        count: drives.len(),
        ..StorageSummary::default()
    };
    for drive in drives {
        summary.total = summary.total.saturating_add(drive.total);
        summary.used = summary.used.saturating_add(drive.used);
        summary.free = summary.free.saturating_add(drive.free);
    }
    summary.percent = used_percent(summary.total, summary.used);
    summary
}

/// Línea de resumen con los marcadores `{count}`, `{total}` y `{used}`.
pub fn summary_line(template: &str, summary: &StorageSummary, decimal: char) -> String {
    let count = summary.count.to_string();
    let total = format_storage_bytes(summary.total, decimal);
    let used = format_percent(summary.percent);
    fill_template(
        template,
        &[("count", &count), ("total", &total), ("used", &used)],
    )
}

fn tr(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

fn wide_to_trimmed(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

/// Abre `\\.\X:` solo con permisos de consulta (sin administrador) para los IOCTL de disco.
fn open_device(letter: char) -> Option<HANDLE> {
    let path: Vec<u16> = format!("\\\\.\\{letter}:")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()
}

fn with_device<T>(letter: char, query: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    let handle = open_device(letter)?;
    let result = query(handle);
    // Cerrar el volumen nunca debe invalidar la consulta ya resuelta.
    let _ = unsafe { CloseHandle(handle) };
    result
}

/// `Some(true)` si el dispositivo declara penalización por búsqueda (HDD), `Some(false)` si
/// no (SSD) y `None` si la consulta no está disponible.
fn seek_penalty(letter: char) -> Option<bool> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    with_device(letter, |handle| {
        let mut descriptor = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&query as *const _ as *const c_void),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(&mut descriptor as *mut _ as *mut c_void),
                size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
                Some(&mut returned),
                None,
            )
        }
        .is_ok();
        if ok && returned as usize == size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() {
            Some(descriptor.IncursSeekPenalty != 0)
        } else {
            None
        }
    })
}

/// Tipo de bus del dispositivo (`BusTypeUsb`, `BusTypeSata`, `BusTypeNvme`…).
fn bus_type(letter: char) -> Option<i32> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    with_device(letter, |handle| {
        let mut header = STORAGE_DESCRIPTOR_HEADER::default();
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&query as *const _ as *const c_void),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(&mut header as *mut _ as *mut c_void),
                size_of::<STORAGE_DESCRIPTOR_HEADER>() as u32,
                Some(&mut returned),
                None,
            )
        }
        .ok()?;
        let size = header.Size as usize;
        if size < size_of::<STORAGE_DEVICE_DESCRIPTOR>() || size > 4096 {
            return None;
        }
        let mut buffer = vec![0u8; size];
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&query as *const _ as *const c_void),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(buffer.as_mut_ptr().cast::<c_void>()),
                size as u32,
                Some(&mut returned),
                None,
            )
        }
        .ok()?;
        if (returned as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
            return None;
        }
        // El búfer es de bytes sin alineación garantizada para la estructura.
        let descriptor = unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast()) };
        let descriptor: STORAGE_DEVICE_DESCRIPTOR = descriptor;
        Some(descriptor.BusType.0)
    })
}

fn drive_kind(drive_type: u32, letter: char) -> StorageKind {
    match drive_type {
        DRIVE_FIXED => match seek_penalty(letter) {
            Some(true) => StorageKind::Hdd,
            Some(false) => StorageKind::Ssd,
            None => StorageKind::Unknown,
        },
        DRIVE_REMOVABLE => {
            if bus_type(letter) == Some(BusTypeUsb.0) {
                StorageKind::Usb
            } else {
                StorageKind::Removable
            }
        }
        DRIVE_REMOTE => StorageKind::Network,
        DRIVE_CDROM => StorageKind::Cd,
        _ => StorageKind::Unknown,
    }
}

/// Consulta una raíz `"C:\\"` y devuelve sus datos; `None` si la unidad no está lista o falla.
fn probe_drive(root: &[u16]) -> Option<StorageDrive> {
    let mut root_z = root.to_vec();
    root_z.push(0);
    let root_pc = PCWSTR(root_z.as_ptr());
    let letter = char::from_u32(u32::from(*root.first()?)).filter(|c| c.is_ascii_alphanumeric())?;
    let drive_type = unsafe { GetDriveTypeW(root_pc) };

    let mut label_buf = [0u16; 261];
    let mut fs_buf = [0u16; 64];
    unsafe {
        GetVolumeInformationW(
            root_pc,
            Some(&mut label_buf),
            None,
            None,
            None,
            Some(&mut fs_buf),
        )
    }
    .ok()?;

    let (mut free_to_caller, mut total, mut total_free) = (0u64, 0u64, 0u64);
    unsafe {
        GetDiskFreeSpaceExW(
            root_pc,
            Some(&mut free_to_caller),
            Some(&mut total),
            Some(&mut total_free),
        )
    }
    .ok()?;
    if total == 0 {
        return None;
    }
    // El espacio libre del volumen es el mismo criterio que usa la métrica de disco.
    let free = if total_free > 0 {
        total_free
    } else {
        free_to_caller
    };
    let free = free.min(total);
    let used = total.saturating_sub(free);
    Some(StorageDrive {
        letter,
        label: wide_to_trimmed(&label_buf),
        file_system: wide_to_trimmed(&fs_buf),
        kind: drive_kind(drive_type, letter),
        total,
        used,
        free,
    })
}

/// Enumera las unidades lógicas visibles (locales, extraíbles, de red y CD listos).
pub fn collect_drives() -> Vec<StorageDrive> {
    let needed = unsafe { GetLogicalDriveStringsW(None) };
    if needed == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u16; needed as usize + 1];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) };
    if len == 0 {
        return Vec::new();
    }
    buffer.truncate(len as usize);
    buffer
        .split(|&c| c == 0)
        .filter(|root| !root.is_empty())
        .filter_map(probe_drive)
        .collect()
}

fn ellipsize(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_w {
        return text.to_string();
    }
    let budget = (max_w - painter.measure_text("…", size, weight)).max(0.0);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let byte = chars.get(mid).map_or(text.len(), |(index, _)| *index);
        if painter.measure_text(&text[..byte], size, weight) <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let byte = chars.get(lo).map_or(text.len(), |(index, _)| *index);
    let mut out = text[..byte].trim_end().to_string();
    out.push('…');
    out
}

fn content_height(count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * ROW_H + (count.saturating_sub(1)) as f32 * ROW_GAP
    }
}

fn row_step() -> f32 {
    ROW_H + ROW_GAP
}

/// Pinta una tarjeta de unidad: ficha con icono, letra/etiqueta, tipo, capacidad, barra y libre.
fn draw_drive_card(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    drive: &StorageDrive,
) -> Result<()> {
    widgets::glass_card(painter, theme, rect, CARD_RADIUS, None)?;

    let badge = Rect::new(
        rect.x + 14.0,
        rect.y + (rect.h - ICON_SIDE) / 2.0,
        ICON_SIDE,
        ICON_SIDE,
    );
    painter.rounded_rect(badge, 12.0, theme.glass_strong)?;
    painter.round_rect_stroke(badge, 12.0, 1.0, theme.border)?;
    painter.icon(DRIVE_GLYPH, badge, 19.0, theme.text, Align::Center)?;

    let right_w = (rect.w * 0.42).clamp(150.0, 252.0);
    let left_x = badge.x + ICON_SIDE + 12.0;
    let left_w = (rect.x + rect.w - 14.0 - right_w - 12.0 - left_x).max(0.0);

    let mount = drive.mount();
    let mount_w = painter.measure_text(&mount, 15.5, 700);
    painter.text(
        &mount,
        Rect::new(left_x, rect.y + 12.0, mount_w.min(left_w), 18.0),
        TextStyle::new(15.5, 700, theme.text, Align::Left),
    )?;

    let has_label = !drive.label.trim().is_empty();
    let label_text = if has_label {
        drive.label.clone()
    } else {
        tr("performance.storage.no_label", "Sin etiqueta")
    };
    let label_x = left_x + mount_w.min(left_w) + 7.0;
    let label_w = (left_x + left_w - label_x).max(0.0);
    if label_w > 6.0 {
        let label = ellipsize(painter, &label_text, 12.5, 500, label_w);
        let label_color = if has_label { theme.text } else { theme.muted };
        painter.text(
            &label,
            Rect::new(label_x, rect.y + 12.0, label_w, 18.0),
            TextStyle::new(12.5, 500, label_color, Align::Left),
        )?;
    }

    let kind_text = tr(drive.kind.label_key(), drive.kind.fallback());
    let meta = if drive.file_system.trim().is_empty() {
        kind_text
    } else {
        format!("{} · {}", drive.file_system.trim(), kind_text)
    };
    let meta = ellipsize(painter, &meta, 10.5, 400, left_w);
    painter.text(
        &meta,
        Rect::new(left_x, rect.y + 32.0, left_w, 14.0),
        TextStyle::new(10.5, 400, theme.muted, Align::Left),
    )?;

    let right_x = rect.x + rect.w - 14.0 - right_w;
    let percent = drive.used_percent();
    let percent_text = format_percent(percent);
    let pct_w = 58.0;
    let capacity_text = fill_template(
        &tr("performance.storage.used_of", "{used} de {total}"),
        &[
            ("used", &format_storage_bytes_localized(drive.used)),
            ("total", &format_storage_bytes_localized(drive.total)),
        ],
    );
    let cap_w = (right_w - pct_w - 6.0).max(0.0);
    let capacity = ellipsize(painter, &capacity_text, 11.5, 500, cap_w);
    painter.text(
        &capacity,
        Rect::new(right_x, rect.y + 9.0, cap_w, 18.0),
        TextStyle::new(11.5, 500, theme.text, Align::Left),
    )?;
    painter.text(
        &percent_text,
        Rect::new(right_x + right_w - pct_w, rect.y + 7.0, pct_w, 20.0),
        TextStyle::new(14.5, 700, theme.text, Align::Right),
    )?;

    let bar = Rect::new(right_x, rect.y + 31.0, right_w, 6.0);
    let fraction = drive.used_fraction();
    widgets::progress_colored(
        painter,
        bar,
        Some(fraction),
        0.0,
        theme.track,
        bar_color(percent, theme),
    )?;

    let free_text = fill_template(
        &tr("performance.storage.free", "{free} libres"),
        &[("free", &format_storage_bytes_localized(drive.free))],
    );
    let free_label = ellipsize(painter, &free_text, 10.5, 400, right_w);
    painter.text(
        &free_label,
        Rect::new(right_x, rect.y + 39.0, right_w, 14.0),
        TextStyle::new(10.5, 400, theme.muted, Align::Left),
    )?;
    Ok(())
}

/// Vista de almacenamiento: resumen, botón Actualizar y lista con scroll de unidades.
pub struct StoragePanel {
    drives: Vec<StorageDrive>,
    scroll: f32,
    view_h: f32,
    refresh_rect: Rect,
    hover_refresh: bool,
    last_refresh: Option<Instant>,
    /// Datos inyectados para pruebas o capturas: `tick` no los pisa.
    injected: bool,
}

impl Default for StoragePanel {
    fn default() -> Self {
        Self::new()
    }
}

impl StoragePanel {
    /// Crea la vista y lee las unidades reales del equipo.
    pub fn new() -> Self {
        let mut panel = Self {
            drives: Vec::new(),
            scroll: 0.0,
            view_h: 0.0,
            refresh_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            hover_refresh: false,
            last_refresh: None,
            injected: false,
        };
        panel.refresh();
        panel
    }

    /// Crea la vista con unidades simuladas; `tick` no las reemplaza por las reales.
    pub fn with_drives(drives: Vec<StorageDrive>) -> Self {
        Self {
            drives,
            scroll: 0.0,
            view_h: 0.0,
            refresh_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            hover_refresh: false,
            last_refresh: Some(Instant::now()),
            injected: true,
        }
    }

    /// Unidades de la última lectura.
    pub fn drives(&self) -> &[StorageDrive] {
        &self.drives
    }

    /// Vuelve a leer las unidades reales y conserva el scroll (acotado al dibujar).
    pub fn refresh(&mut self) {
        self.drives = collect_drives();
        self.last_refresh = Some(Instant::now());
        self.injected = false;
    }

    /// Desplazamiento vertical actual de la lista en DIPs.
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    /// Desplazamiento máximo útil con la última geometría dibujada.
    pub fn scroll_max(&self) -> f32 {
        if self.view_h <= 0.0 {
            return 0.0;
        }
        (content_height(self.drives.len()) - self.view_h).max(0.0)
    }

    /// Posición `0..=1` de la barra de scroll (0 arriba, 1 al final; 0 sin desbordamiento).
    pub fn scroll_fraction(&self) -> f32 {
        let max = self.scroll_max();
        if max <= 0.0 {
            0.0
        } else {
            (self.scroll / max).clamp(0.0, 1.0)
        }
    }

    /// Pide repintado periódico mientras la vista está abierta.
    pub fn wants_ticks(&self) -> bool {
        true
    }

    /// Relee las unidades reales cada [`STORAGE_REFRESH_INTERVAL`] (salvo datos inyectados).
    pub fn tick(&mut self) {
        if self.injected {
            return;
        }
        if self
            .last_refresh
            .is_none_or(|instant| instant.elapsed() >= STORAGE_REFRESH_INTERVAL)
        {
            self.refresh();
        }
    }

    /// Clic en coordenadas locales del panel: el botón Actualizar relee las unidades y
    /// devuelve `true` si hubo que repintar. Las tarjetas no tienen acción.
    pub fn click(&mut self, x: f32, y: f32) -> bool {
        if self.refresh_rect.contains(x, y) {
            self.refresh();
            true
        } else {
            false
        }
    }

    /// Resalta el botón Actualizar bajo el puntero; devuelve `true` si cambió el hover.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hover = self.refresh_rect.w > 0.0 && self.refresh_rect.contains(x, y);
        if hover != self.hover_refresh {
            self.hover_refresh = hover;
            true
        } else {
            false
        }
    }

    fn clamp_scroll(&mut self) {
        let max = self.scroll_max();
        self.scroll = if self.scroll.is_finite() {
            self.scroll.clamp(0.0, max)
        } else {
            0.0
        };
    }

    fn scroll_by(&mut self, delta: f32) -> bool {
        let max = self.scroll_max();
        if max <= 0.0 || !delta.is_finite() {
            return false;
        }
        let before = self.scroll;
        let next = if self.scroll.is_finite() {
            self.scroll - delta
        } else {
            0.0
        };
        self.scroll = next.clamp(0.0, max);
        self.scroll != before
    }

    /// Rueda del ratón (convención Win32: `delta` positivo sube). Una muesca avanza dos filas.
    pub fn wheel(&mut self, delta: i32) -> bool {
        let step = delta as f32 / 120.0 * row_step() * WHEEL_ROWS;
        self.scroll_by(step)
    }

    /// Teclado: flechas, RePág/AvPág, Inicio/Fin desplazan la lista. Escape no se consume.
    pub fn key(&mut self, vk: u32, _ctrl: bool, _shift: bool) -> bool {
        const VK_PRIOR: u32 = 0x21;
        const VK_NEXT: u32 = 0x22;
        const VK_END: u32 = 0x23;
        const VK_HOME: u32 = 0x24;
        const VK_UP: u32 = 0x26;
        const VK_DOWN: u32 = 0x28;
        let page = (self.view_h - ROW_H).max(row_step());
        match vk {
            VK_UP => {
                self.scroll_by(row_step());
                true
            }
            VK_DOWN => {
                self.scroll_by(-row_step());
                true
            }
            VK_PRIOR => {
                self.scroll_by(page);
                true
            }
            VK_NEXT => {
                self.scroll_by(-page);
                true
            }
            VK_HOME => {
                self.scroll = 0.0;
                true
            }
            VK_END => {
                self.scroll = self.scroll_max();
                true
            }
            _ => false,
        }
    }

    /// Dibuja la vista embebida en `size` DIPs (área de contenido de Rendimiento). Es
    /// autónoma: no depende de la vista compacta o extendida del panel de Rendimiento.
    ///
    /// Fila superior de 26 DIP: resumen (`{count} unidades · {total} en total · {used} usado`)
    /// a la izquierda y botón Actualizar a la derecha. Debajo, lista de tarjetas de 58 DIP
    /// separadas por 8 DIP; si no caben, scroll con rueda/teclado y barra fina a la derecha.
    /// Registra `STORAGE_REFRESH` y `STORAGE_ROW` (extra = índice de la unidad).
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        let (width, height) = size;
        let inner_w = (width - MARGIN * 2.0).max(0.0);
        if inner_w < 180.0 || height < LIST_TOP + ROW_H {
            return Ok(());
        }

        // Fila superior: resumen y botón Actualizar.
        let refresh_rect = Rect::new(MARGIN + inner_w - REFRESH_W, 0.0, REFRESH_W, TOP_H);
        self.refresh_rect = refresh_rect;
        let summary = summarize(&self.drives);
        if summary.count > 0 {
            let template = if summary.count == 1 {
                tr(
                    "performance.storage.summary_one",
                    "{count} unidad · {total} en total · {used} usado",
                )
            } else {
                tr(
                    "performance.storage.summary",
                    "{count} unidades · {total} en total · {used} usado",
                )
            };
            let line = summary_line(&template, &summary, decimal_separator());
            let summary_w = (refresh_rect.x - 10.0 - MARGIN).max(0.0);
            let line = ellipsize(painter, &line, 11.5, 500, summary_w);
            painter.text(
                &line,
                Rect::new(MARGIN, 0.0, summary_w, TOP_H),
                TextStyle::new(11.5, 500, theme.muted, Align::Left),
            )?;
        }

        let (button_fill, button_color) = if self.hover_refresh {
            (theme.glass_hover, theme.text)
        } else {
            (theme.glass_strong, theme.text)
        };
        painter.rounded_rect(refresh_rect, TOP_H / 2.0, button_fill)?;
        painter.round_rect_stroke(refresh_rect, TOP_H / 2.0, 1.0, theme.border)?;
        let refresh_label = tr("performance.storage.refresh", "Actualizar");
        let refresh_label = ellipsize(
            painter,
            &refresh_label,
            11.5,
            600,
            (REFRESH_W - 16.0).max(0.0),
        );
        painter.text(
            &refresh_label,
            refresh_rect,
            TextStyle::new(11.5, 600, button_color, Align::Center),
        )?;
        painter.region(STORAGE_REFRESH, refresh_rect);

        let list_rect = Rect::new(MARGIN, LIST_TOP, inner_w, (height - LIST_TOP).max(0.0));
        self.view_h = list_rect.h;

        if self.drives.is_empty() {
            self.scroll = 0.0;
            self.draw_empty(painter, theme, list_rect)?;
            return Ok(());
        }

        self.clamp_scroll();
        let content = content_height(self.drives.len());
        let max_scroll = (content - list_rect.h).max(0.0);
        let has_bar = max_scroll > 0.0;
        let row_w = (list_rect.w - if has_bar { SCROLLBAR_SPACE } else { 0.0 }).max(0.0);
        if row_w < 80.0 {
            return Ok(());
        }

        let step = row_step();
        let first = (self.scroll / step).floor().max(0.0) as usize;
        let last = (((self.scroll + list_rect.h) / step).ceil().max(0.0) as usize + 1)
            .min(self.drives.len());
        painter.push_clip(list_rect);
        for index in first..last {
            let top = list_rect.y - self.scroll + index as f32 * step;
            let row = Rect::new(list_rect.x, top, row_w, ROW_H);
            let visible_top = top.max(list_rect.y);
            let visible_bottom = (top + ROW_H).min(list_rect.y + list_rect.h);
            if visible_bottom <= visible_top {
                continue;
            }
            draw_drive_card(painter, theme, row, &self.drives[index])?;
            painter.region_with(
                STORAGE_ROW,
                Rect::new(row.x, visible_top, row.w, visible_bottom - visible_top),
                index as u64,
            );
        }
        painter.pop_clip();

        if has_bar {
            let track_h = list_rect.h;
            let thumb_h = (track_h * track_h / content).clamp(THUMB_MIN.min(track_h), track_h);
            let thumb_y = list_rect.y + (track_h - thumb_h) * (self.scroll / max_scroll);
            let thumb = Rect::new(
                list_rect.x + list_rect.w - THUMB_WIDTH,
                thumb_y,
                THUMB_WIDTH,
                thumb_h,
            );
            painter.rounded_rect(thumb, THUMB_WIDTH / 2.0, theme.muted.with_alpha(110))?;
        }
        Ok(())
    }

    fn draw_empty(&self, painter: &mut Painter<'_>, theme: &Theme, area: Rect) -> Result<()> {
        let title_text = tr("performance.storage.empty", "No se encontraron unidades");
        let hint_text = tr(
            "performance.storage.empty_hint",
            "Conecta una unidad y pulsa Actualizar",
        );
        let icon_side = 40.0;
        let with_icon = area.h >= icon_side + 10.0 + 18.0 + 4.0 + 14.0;
        let block_h = if with_icon { 86.0 } else { 36.0 };
        let mut y = area.y + ((area.h - block_h) / 2.0).max(0.0);
        if with_icon {
            let badge = Rect::new(area.x + (area.w - icon_side) / 2.0, y, icon_side, icon_side);
            painter.rounded_rect(badge, 12.0, theme.glass_strong)?;
            painter.round_rect_stroke(badge, 12.0, 1.0, theme.border)?;
            painter.icon(DRIVE_GLYPH, badge, 19.0, theme.muted, Align::Center)?;
            y += icon_side + 10.0;
        }
        let title = ellipsize(painter, &title_text, 13.0, 600, area.w);
        painter.text(
            &title,
            Rect::new(area.x, y, area.w, 18.0),
            TextStyle::new(13.0, 600, theme.text, Align::Center),
        )?;
        y += 18.0 + 4.0;
        let hint = ellipsize(painter, &hint_text, 11.0, 400, area.w);
        painter.text(
            &hint,
            Rect::new(area.x, y, area.w, 14.0),
            TextStyle::new(11.0, 400, theme.muted, Align::Center),
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/storage_tests.rs"]
mod tests;

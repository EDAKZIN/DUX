//! Fuentes alternativas de iconos para Tiempo de pantalla.
//!
//! Además de los procesos en ejecución, una app puede aparecer en el historial cuando ya
//! está cerrada. Aquí se resuelven rutas de ejecutables desde `App Paths` del registro, los
//! accesos directos del menú Inicio y una búsqueda acotada en carpetas comunes, y se
//! enumeran las apps instaladas de `shell:AppsFolder` (Win32 y UWP) para obtener su icono
//! real. Los índices pesados se construyen una vez por proceso y se guardan en memoria; si
//! la enumeración falla no se guarda el fallo y se reintenta en la siguiente llamada.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapEncoder, IWICBitmapFrameEncode, IWICBitmapScaler, IWICBitmapSource,
    IWICImagingFactory, IWICStream, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, WIN32_FIND_DATAW};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IBindCtx, IPersistFile, STATFLAG_NONAME, STATSTG, STGM_READ,
    STREAM_SEEK_SET,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, ILGetSize, IShellItem, IShellLinkW,
    KF_FLAG_DEFAULT, SHCreateMemStream, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
    SHGetFileInfoW, SHGetIDListFromObject, SHGetKnownFolderItem, SIGDN,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{Interface, PCWSTR};

/// Máximo de accesos directos leídos del menú Inicio.
const MAX_SHORTCUTS: usize = 2000;
/// Máximo de entradas visitadas en la búsqueda acotada de ejecutables.
const MAX_PROGRAM_ENTRIES: usize = 4000;
/// Profundidad máxima de carpetas en `Programs` y `Program Files`.
const MAX_PROGRAM_DEPTH: u8 = 4;

/// Índice de apps de `shell:AppsFolder`; se construye una vez por proceso.
static APPS_FOLDER_INDEX: Mutex<Option<Arc<Vec<InstalledApp>>>> = Mutex::new(None);
/// Índice de accesos directos del menú Inicio; se construye una vez por proceso.
static START_MENU_INDEX: Mutex<Option<Arc<Vec<ShortcutEntry>>>> = Mutex::new(None);
/// Índice de ejecutables de carpetas comunes; se construye una vez por proceso.
static PROGRAM_INDEX: Mutex<Option<Arc<BTreeMap<String, String>>>> = Mutex::new(None);
/// Serializa las consultas a Shell/WIC, igual que en `dux_platform::icons`.
static SHELL_ICON_LOCK: Mutex<()> = Mutex::new(());

/// Grupos de nombres equivalentes: la clave normalizada de una app puede coincidir con
/// cualquiera de los alias (nombre visible en español/inglés, ejecutable o id de paquete).
const ALIAS_GROUPS: &[&[&str]] = &[
    &[
        "calculator",
        "calc",
        "calculadora",
        "calculatorapp",
        "windows calculator",
        "windowscalculator",
        "microsoft.windowscalculator",
    ],
    &[
        "settings",
        "configuracion",
        "systemsettings",
        "windows settings",
        "immersivecontrolpanel",
        "windows.immersivecontrolpanel",
        "microsoft.windows.immersivecontrolpanel",
    ],
    &[
        "photos",
        "fotos",
        "microsoft.photos",
        "windows.photos",
        "windowphotos",
        "microsoft.windows.photos",
    ],
    &[
        "notepad",
        "bloc de notas",
        "windows notepad",
        "windowsnotepad",
        "microsoft.windowsnotepad",
    ],
    &["notepad++", "notepad plus plus"],
    &[
        "explorer",
        "file explorer",
        "explorador",
        "explorador de archivos",
        "windows explorer",
    ],
    &[
        "chrome",
        "google chrome",
        "googlechrome",
        "google chrome beta",
    ],
    &["msedge", "edge", "microsoft edge", "microsoftedge"],
    &[
        "code",
        "visual studio code",
        "vscode",
        "vs code",
        "microsoft visual studio code",
    ],
    &[
        "code - insiders",
        "code insiders",
        "visual studio code insiders",
        "code-insiders",
    ],
    &["spotify"],
    &[
        "windowsterminal",
        "wt",
        "terminal",
        "windows terminal",
        "microsoft.windowsterminal",
        "microsoft windows terminal",
    ],
    &[
        "powershell",
        "windows powershell",
        "windowspowershell",
        "pwsh",
        "microsoft.powershell",
    ],
    &[
        "cmd",
        "command prompt",
        "simbolo del sistema",
        "windows command processor",
    ],
    &["taskmgr", "task manager", "administrador de tareas"],
    &[
        "mspaint",
        "paint",
        "paint app",
        "paintapp",
        "microsoft.paint",
        "pbrush",
    ],
    &[
        "wmplayer",
        "mediaplayer",
        "media player",
        "windows media player",
        "reproductor multimedia",
        "microsoft.zunemusic",
        "zunemusic",
        "groove music",
    ],
    &[
        "store",
        "microsoft store",
        "microsoftstore",
        "tienda",
        "windows store",
        "windowsstore",
        "microsoft.windowsstore",
        "winstore",
        "winstore app",
        "winstoreapp",
    ],
    &[
        "snippingtool",
        "snipping tool",
        "recortes",
        "herramienta recortes",
        "screensketch",
        "microsoft.screensketch",
    ],
    &[
        "clock",
        "reloj",
        "windows clock",
        "windowsclock",
        "microsoft.windowsclock",
    ],
    &[
        "camera",
        "camara",
        "windows camera",
        "windowscamera",
        "microsoft.windowscamera",
    ],
    &[
        "calendar",
        "calendario",
        "windows calendar",
        "windowscommunicationsapps",
        "microsoft.windowscommunicationsapps",
    ],
    &[
        "mail",
        "correo",
        "outlook",
        "olk",
        "outlookforwindows",
        "microsoft.outlookforwindows",
    ],
    &["winword", "word", "microsoft word"],
    &["excel", "microsoft excel"],
    &["powerpnt", "powerpoint", "microsoft powerpoint"],
    &["onenote", "microsoft onenote"],
    &["firefox", "mozilla firefox"],
    &["opera", "opera gx", "navegador opera gx"],
    &["brave", "brave browser"],
    &["vivaldi"],
    &["steam"],
    &["discord"],
    &["telegram"],
    &["whatsapp"],
    &["zoom", "zoom workplace", "zoom meetings"],
    &[
        "teams",
        "microsoft teams",
        "msteams",
        "ms-teams",
        "newmicrosoftteams",
    ],
    &["control", "control panel", "panel de control"],
    &["regedit", "editor del registro"],
    &["onedrive", "microsoft onedrive"],
    &["winrar"],
    &["vlc", "vlc media player", "videolan"],
    &["obs64", "obs32", "obs", "obs studio"],
    &["antigravity", "antigravity ide"],
    &["cursor"],
    &["githubdesktop", "github desktop"],
    &["postman"],
    &["blender"],
    &["opencode", "ai.opencode.desktop"],
    &[
        "robloxplayer",
        "robloxplayerbeta",
        "roblox player",
        "robloxplayerlauncher",
    ],
    &["robloxstudio", "robloxstudiobeta", "roblox studio"],
    &["audacity"],
    &["gimp"],
    &["krita"],
    &["inkscape"],
    &["thunderbird"],
    &["qbittorrent", "qbittorrent.exe"],
    &["everything", "everything.exe"],
];

/// Normaliza un nombre de app: minúsculas, sin acentos, solo alfanuméricos (más `+` y `#`)
/// y espacios simples entre palabras. `Configuración` y `configuracion.` coinciden, y
/// `Notepad++` conserva sus signos para no confundirlo con `Notepad`.
pub(crate) fn normalize_name(name: &str) -> String {
    let trimmed = name.trim();
    let bytes = trimmed.as_bytes();
    let base = if bytes.len() > 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    let mut out = String::with_capacity(base.len());
    let mut pending_space = false;
    for ch in base.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let mapped = match lower {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        };
        if mapped.is_ascii_alphanumeric() || mapped == '+' || mapped == '#' {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(mapped);
        } else {
            pending_space = true;
        }
    }
    out
}

/// Igual que [`normalize_name`] pero sin espacios, para comparar con ids de paquete,
/// nombres de ejecutable y variantes compactas.
pub(crate) fn compact_name(name: &str) -> String {
    normalize_name(name).replace(' ', "")
}

/// Nombres normalizados (incluida la propia clave y sus alias) con los que puede aparecer
/// una app en el menú Inicio, `shell:AppsFolder` o el registro.
pub(crate) fn icon_sources_for_app(key: &str) -> Vec<String> {
    let norm_key = normalize_name(key);
    let mut out: Vec<String> = Vec::new();
    if norm_key.is_empty() {
        return out;
    }
    out.push(norm_key.clone());
    for group in ALIAS_GROUPS {
        if group.iter().any(|alias| normalize_name(alias) == norm_key) {
            for alias in group.iter() {
                let normalized = normalize_name(alias);
                if !normalized.is_empty() && !out.contains(&normalized) {
                    out.push(normalized);
                }
            }
        }
    }
    let compact_variants: Vec<String> = out
        .iter()
        .map(|source| source.replace(' ', ""))
        .filter(|compact| !compact.is_empty() && !out.contains(compact))
        .collect();
    for compact in compact_variants {
        if !out.contains(&compact) {
            out.push(compact);
        }
    }
    out
}

/// Nombres candidatos de una entrada instalada: nombre visible normalizado y compacto, y
/// tokens utiles del id de paquete/ruta (por ejemplo `windowscalculator` en el AUMID de
/// Calculadora o `chrome` en la ruta del ejecutable).
pub(crate) fn installed_candidate_names(display: &str, parsing: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |value: &str| {
        let normalized = normalize_name(value);
        if normalized.is_empty() {
            return;
        }
        if !out.contains(&normalized) {
            out.push(normalized.clone());
        }
        let compact = normalized.replace(' ', "");
        if !compact.is_empty() && !out.contains(&compact) {
            out.push(compact);
        }
    };
    push(display);
    let trimmed = parsing.trim();
    if trimmed.is_empty() {
        return out;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return out;
    }
    if trimmed.contains('\\') || trimmed.contains('/') {
        // Ruta de archivo: basta el nombre del ejecutable.
        let file = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
        let stem = Path::new(file)
            .file_stem()
            .and_then(OsStr::to_str)
            .unwrap_or(file);
        push(stem);
        return out;
    }
    // AUMID o id de paquete (`Microsoft.WindowsCalculator_...!App`): tokens por separado.
    for token in trimmed.split(|ch: char| !(ch.is_alphanumeric() || ch == '+' || ch == '#')) {
        if token.chars().count() >= 3 {
            push(token);
        }
    }
    out
}

fn match_score_with_sources(key_norm: &str, sources: &[String], candidate: &str) -> Option<u8> {
    let cand = normalize_name(candidate);
    if key_norm.is_empty() || cand.is_empty() {
        return None;
    }
    let cand_compact = cand.replace(' ', "");
    if cand == key_norm {
        return Some(0);
    }
    if sources.iter().any(|source| source == &cand) {
        return Some(1);
    }
    if sources
        .iter()
        .any(|source| source.replace(' ', "") == cand_compact)
    {
        return Some(2);
    }
    let cand_words: Vec<&str> = cand.split(' ').collect();
    let mut token_match = false;
    let mut prefix_match = false;
    for source in sources {
        let source_words: Vec<&str> = source.split(' ').collect();
        let meaningful: Vec<&str> = source_words
            .iter()
            .copied()
            .filter(|word| word.chars().count() >= 3)
            .collect();
        if !meaningful.is_empty()
            && meaningful.len() == source_words.len()
            && meaningful.iter().all(|word| cand_words.contains(word))
        {
            token_match = true;
        }
        let source_compact = source.replace(' ', "");
        if source_compact.chars().count() >= 4
            && cand_compact.chars().count() >= 4
            && (cand_compact.starts_with(&source_compact)
                || (source_compact.starts_with(&cand_compact) && cand_compact.chars().count() >= 5))
        {
            prefix_match = true;
        }
    }
    if token_match {
        Some(3)
    } else if prefix_match {
        Some(4)
    } else {
        None
    }
}

/// Puntúa la coincidencia entre una clave de app y un nombre candidato (0 es exacta).
#[cfg(test)]
pub(crate) fn installed_match_score(key: &str, candidate: &str) -> Option<u8> {
    let key_norm = normalize_name(key);
    let sources = icon_sources_for_app(&key_norm);
    match_score_with_sources(&key_norm, &sources, candidate)
}

/// App instalada de `shell:AppsFolder` con su PIDL serializada (sin punteros COM).
#[derive(Clone, Debug)]
pub(crate) struct InstalledApp {
    /// Nombre visible que muestra Windows (por ejemplo "Calculadora").
    pub(crate) display: String,
    /// Nombres normalizados para emparejar (nombre visible y tokens del AUMID/ruta).
    pub(crate) names: Vec<String>,
    /// PIDL absoluto copiado a palabras de 16 bits; sirve para pedir el icono a Shell.
    pidl: Vec<u16>,
}

/// Devuelve el índice de la app instalada que mejor corresponde a `key`.
pub(crate) fn match_installed_app(key: &str, entries: &[InstalledApp]) -> Option<usize> {
    let key_norm = normalize_name(key);
    if key_norm.is_empty() {
        return None;
    }
    let sources = icon_sources_for_app(&key_norm);
    let mut best: Option<(u8, usize, usize)> = None;
    for (index, entry) in entries.iter().enumerate() {
        let mut entry_score: Option<u8> = None;
        for name in &entry.names {
            if let Some(score) = match_score_with_sources(&key_norm, &sources, name) {
                entry_score = Some(entry_score.map_or(score, |best| best.min(score)));
            }
        }
        let Some(score) = entry_score else { continue };
        let rank = (score, entry.display.chars().count(), index);
        if best.is_none_or(|current| (rank.0, rank.1, rank.2) < (current.0, current.1, current.2)) {
            best = Some(rank);
        }
    }
    best.map(|(_, _, index)| index)
}

/// Igual que [`match_installed_app`] sobre una lista de nombres candidatos; útil para
/// pruebas puras de alias y coincidencias.
#[cfg(test)]
pub(crate) fn match_installed_name(key: &str, names: &[String]) -> Option<usize> {
    let key_norm = normalize_name(key);
    if key_norm.is_empty() {
        return None;
    }
    let sources = icon_sources_for_app(&key_norm);
    names
        .iter()
        .enumerate()
        .filter_map(|(index, name)| {
            match_score_with_sources(&key_norm, &sources, name).map(|score| (score, index))
        })
        .min_by_key(|&(score, index)| (score, index))
        .map(|(_, index)| index)
}

/// Limpia el valor por defecto de `App Paths`: quita comillas y argumentos tras `.exe`.
pub(crate) fn clean_executable_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest).trim().to_string();
    }
    let lower = trimmed.to_lowercase();
    if let Some(position) = lower.find(".exe") {
        return trimmed[..position + 4].trim().to_string();
    }
    trimmed.to_string()
}

/// Inicializa COM (STA) en el hilo actual y lo libera al salir si fue este quien lo hizo.
struct ComGuard {
    owned: bool,
}

impl ComGuard {
    fn new() -> Self {
        // SAFETY: sin punteros; se equilibra con CoUninitialize en Drop si tomó posesión.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self { owned: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: solo se libera si CoInitializeEx tuvo éxito en este hilo.
            unsafe { CoUninitialize() };
        }
    }
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_os_null(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// Ruta de una app en `App Paths` (usuario y equipo, 64 y 32 bits).
pub(crate) fn app_paths_path_for(key: &str) -> Option<String> {
    let stems: Vec<String> = icon_sources_for_app(key)
        .into_iter()
        .map(|source| source.replace(' ', ""))
        .filter(|stem| !stem.is_empty())
        .take(8)
        .collect();
    if stems.is_empty() {
        return None;
    }
    const PREFIXES: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
    ];
    for stem in &stems {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for prefix in PREFIXES {
                let subkey = format!(r"{prefix}\{stem}.exe");
                if let Some(path) = read_app_path(root, &subkey)
                    && Path::new(&path).is_file()
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn read_app_path(root: HKEY, subkey: &str) -> Option<String> {
    let wide = wide_null(subkey);
    // SAFETY: la subclave está terminada en cero; el handle se cierra en todos los caminos.
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return None;
        }
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let status = RegQueryValueExW(
            key,
            PCWSTR::null(),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        );
        if status != ERROR_SUCCESS || size == 0 || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        let status = RegQueryValueExW(
            key,
            PCWSTR::null(),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        if status != ERROR_SUCCESS {
            return None;
        }
        let len = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        let text = String::from_utf16_lossy(&buffer[..len.min(buffer.len())]);
        let expanded = if kind == REG_EXPAND_SZ {
            expand_environment(&text).unwrap_or(text)
        } else {
            text
        };
        let path = clean_executable_path(&expanded);
        (!path.is_empty()).then_some(path)
    }
}

fn expand_environment(text: &str) -> Option<String> {
    let wide = wide_null(text);
    // SAFETY: la cadena está terminada en cero; se consulta el tamaño y luego se rellena.
    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), None);
        if needed == 0 {
            return None;
        }
        let mut buffer = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buffer));
        if written == 0 || written > buffer.len() as u32 {
            return None;
        }
        let len = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

/// Acceso directo del menú Inicio con destino resuelto.
#[derive(Clone, Debug)]
struct ShortcutEntry {
    lnk_name: String,
    target_stem: String,
    path: String,
}

fn start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(programdata) = std::env::var_os("PROGRAMDATA") {
        dirs.push(
            PathBuf::from(programdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    dirs
}

fn collect_shortcuts(dir: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_SHORTCUTS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_SHORTCUTS {
            return;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            collect_shortcuts(&path, out);
        } else if path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            out.push(path);
        }
    }
}

fn resolve_shortcut(path: &Path) -> Option<String> {
    let wide = wide_os_null(path.as_os_str());
    // SAFETY: punteros locales válidos; los objetos COM se liberan al salir.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(
            &ShellLink,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buffer = [0u16; 1024];
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        link.GetPath(&mut buffer, &mut data, 0).ok()?;
        let len = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        if len == 0 {
            return None;
        }
        let target = String::from_utf16_lossy(&buffer[..len]);
        let trimmed = target.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }
}

fn build_start_menu_index() -> Option<Vec<ShortcutEntry>> {
    let mut links = Vec::new();
    for dir in start_menu_dirs() {
        collect_shortcuts(&dir, &mut links);
    }
    if links.is_empty() {
        return None;
    }
    let _com = ComGuard::new();
    let mut entries = Vec::new();
    for link in links {
        let Some(stem) = link.file_stem().and_then(OsStr::to_str) else {
            continue;
        };
        let lnk_name = normalize_name(stem);
        if lnk_name.is_empty() {
            continue;
        }
        let Some(target) = resolve_shortcut(&link) else {
            continue;
        };
        if !Path::new(&target).is_file() {
            continue;
        }
        let file = target.rsplit(['\\', '/']).next().unwrap_or(&target);
        let target_stem = normalize_name(
            Path::new(file)
                .file_stem()
                .and_then(OsStr::to_str)
                .unwrap_or(file),
        );
        if target_stem.is_empty() {
            continue;
        }
        entries.push(ShortcutEntry {
            lnk_name,
            target_stem,
            path: target,
        });
    }
    (!entries.is_empty()).then_some(entries)
}

fn ensure_start_menu_index() -> Option<Arc<Vec<ShortcutEntry>>> {
    let mut guard = START_MENU_INDEX
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if guard.is_none()
        && let Some(entries) = build_start_menu_index()
    {
        *guard = Some(Arc::new(entries));
    }
    guard.clone()
}

/// Ruta de un ejecutable instalado encontrada en los accesos directos del menú Inicio.
pub(crate) fn start_menu_path_for(key: &str) -> Option<String> {
    let index = ensure_start_menu_index()?;
    let sources = icon_sources_for_app(key);
    let compact_sources: Vec<String> = sources.iter().map(|source| compact_name(source)).collect();
    for entry in index.iter() {
        let target_compact = compact_name(&entry.target_stem);
        if sources.iter().any(|source| source == &entry.target_stem)
            || compact_sources
                .iter()
                .any(|source| source == &target_compact)
        {
            return Some(entry.path.clone());
        }
    }
    let key_is_explorer = sources.iter().any(|source| {
        matches!(
            source.as_str(),
            "explorer" | "explorador" | "explorador de archivos" | "file explorer"
        )
    });
    for entry in index.iter() {
        if compact_name(&entry.target_stem) == "explorer" && !key_is_explorer {
            continue;
        }
        let lnk_compact = compact_name(&entry.lnk_name);
        if sources.iter().any(|source| source == &entry.lnk_name)
            || compact_sources.iter().any(|source| source == &lnk_compact)
        {
            return Some(entry.path.clone());
        }
    }
    None
}

/// Entrada de `shell:AppsFolder` con su icono resuelto a PNG.
pub(crate) fn apps_folder_icon(key: &str, size: u32) -> Option<Vec<u8>> {
    let index = apps_folder_snapshot()?;
    let found = match_installed_app(key, &index)?;
    icon_from_pidl(&index[found].pidl, size)
}

/// Copia del índice de apps instaladas si ya se construyó (no lo construye).
pub(crate) fn apps_folder_snapshot() -> Option<Arc<Vec<InstalledApp>>> {
    APPS_FOLDER_INDEX
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

/// Construye el índice de `shell:AppsFolder` si aún no existe. Si la enumeración falla o
/// vuelve vacía no guarda el fallo para reintentar en escaneos posteriores.
pub(crate) fn ensure_apps_folder_index() -> bool {
    let mut guard = APPS_FOLDER_INDEX
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if guard.is_some() {
        return true;
    }
    match enumerate_apps_folder() {
        Some(entries) => {
            *guard = Some(Arc::new(entries));
            true
        }
        None => false,
    }
}

fn is_application_entry(parsing: &str) -> bool {
    let trimmed = parsing.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return false;
    }
    let file = lower.rsplit(['\\', '/']).next().unwrap_or(&lower);
    ![".html", ".htm", ".url", ".chm", ".pdf", ".txt", ".rtf"]
        .iter()
        .any(|ext| file.ends_with(ext))
}

fn shell_display_name(item: &IShellItem, sigdn: SIGDN) -> Option<String> {
    // SAFETY: el puntero devuelto pertenece a CoTaskMemAlloc y se libera tras copiarlo.
    unsafe {
        let ptr = item.GetDisplayName(sigdn).ok()?;
        if ptr.0.is_null() {
            return None;
        }
        let text = ptr.to_string().ok();
        CoTaskMemFree(Some(ptr.0 as *const std::ffi::c_void));
        text.filter(|value| !value.trim().is_empty())
    }
}

fn copy_pidl(ptr: *mut ITEMIDLIST) -> Vec<u16> {
    // SAFETY: `ptr` es un PIDL válido; ILGetSize devuelve su tamaño en bytes.
    unsafe {
        let size = ILGetSize(Some(ptr)) as usize;
        if size == 0 || ptr.is_null() {
            return Vec::new();
        }
        let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), size);
        let mut words = Vec::with_capacity(size.div_ceil(2));
        let mut index = 0usize;
        while index < size {
            let low = u16::from(bytes[index]);
            let high = if index + 1 < size {
                u16::from(bytes[index + 1])
            } else {
                0
            };
            words.push(low | (high << 8));
            index += 2;
        }
        words
    }
}

fn enumerate_apps_folder() -> Option<Vec<InstalledApp>> {
    let _com = ComGuard::new();
    // SAFETY: objetos COM locales; los nombres y PIDL se copian antes de liberarlos.
    unsafe {
        let folder: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None).ok()?;
        let enumerator: IEnumShellItems = folder
            .BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)
            .ok()?;
        let mut out = Vec::new();
        loop {
            let mut items: [Option<IShellItem>; 1] = [None];
            let mut fetched = 0u32;
            let next = enumerator.Next(&mut items, Some(&mut fetched));
            if next.is_err() || fetched == 0 {
                break;
            }
            let Some(item) = items[0].take() else {
                break;
            };
            let Some(display) = shell_display_name(&item, SIGDN_NORMALDISPLAY) else {
                continue;
            };
            let parsing =
                shell_display_name(&item, SIGDN_DESKTOPABSOLUTEPARSING).unwrap_or_default();
            if !is_application_entry(&parsing) {
                continue;
            }
            let Ok(pidl_ptr) = SHGetIDListFromObject(&item) else {
                continue;
            };
            let pidl = copy_pidl(pidl_ptr);
            CoTaskMemFree(Some(pidl_ptr as *const std::ffi::c_void));
            if pidl.is_empty() {
                continue;
            }
            let names = installed_candidate_names(&display, &parsing);
            if names.is_empty() {
                continue;
            }
            out.push(InstalledApp {
                display: display.trim().to_string(),
                names,
                pidl,
            });
        }
        (!out.is_empty()).then_some(out)
    }
}

fn shell_icon_from_pidl(pidl: &[u16]) -> Option<HICON> {
    if pidl.is_empty() {
        return None;
    }
    let _guard = SHELL_ICON_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let mut info = SHFILEINFOW::default();
    // SAFETY: con SHGFI_PIDL se pasa el PIDL (alineado a 16 bits) y la estructura local.
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(pidl.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    (ok != 0 && !info.hIcon.0.is_null()).then_some(info.hIcon)
}

/// Convierte el icono de Shell de un PIDL a PNG del tamaño pedido.
pub(crate) fn icon_from_pidl(pidl: &[u16], size: u32) -> Option<Vec<u8>> {
    let _com = ComGuard::new();
    let icon = shell_icon_from_pidl(pidl)?;
    // SAFETY: el HICON es nuestro (no compartido) y se destruye tras convertirlo.
    let png = unsafe { icon_to_png(icon, size) };
    // SAFETY: el HICON ya no se usa.
    let _ = unsafe { DestroyIcon(icon) };
    png
}

/// Convierte un HICON en PNG RGBA con WIC (misma conversión que `dux_platform::icons`).
unsafe fn icon_to_png(icon: HICON, size: u32) -> Option<Vec<u8>> {
    // SAFETY: COM inicializado en el hilo; los objetos WIC son locales y válidos.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = factory.CreateBitmapFromHICON(icon).ok()?;
        let source = scale_bitmap(&factory, &bitmap, size)?;
        let png = encode_png(&factory, &source)?;
        (!png.is_empty()).then_some(png)
    }
}

unsafe fn scale_bitmap(
    factory: &IWICImagingFactory,
    bitmap: &windows::Win32::Graphics::Imaging::IWICBitmap,
    size: u32,
) -> Option<IWICBitmapSource> {
    // SAFETY: los objetos WIC son locales y válidos mientras viven las fuentes.
    unsafe {
        let (mut width, mut height) = (0u32, 0u32);
        bitmap.GetSize(&mut width, &mut height).ok()?;
        if size == 0 || (width, height) == (size, size) {
            return bitmap.cast().ok();
        }
        let scaler: IWICBitmapScaler = factory.CreateBitmapScaler().ok()?;
        if scaler
            .Initialize(bitmap, size, size, WICBitmapInterpolationModeFant)
            .is_err()
        {
            return bitmap.cast().ok();
        }
        scaler.cast().ok()
    }
}

unsafe fn encode_png(factory: &IWICImagingFactory, source: &IWICBitmapSource) -> Option<Vec<u8>> {
    // SAFETY: el flujo de memoria y el codificador son locales; los tamaños se validan.
    unsafe {
        let stream = SHCreateMemStream(None)?;
        let wic_stream: IWICStream = factory.CreateStream().ok()?;
        wic_stream.InitializeFromIStream(&stream).ok()?;
        let encoder: IWICBitmapEncoder = factory
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .ok()?;
        encoder
            .Initialize(&wic_stream, WICBitmapEncoderNoCache)
            .ok()?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        encoder
            .CreateNewFrame(&mut frame, std::ptr::null_mut())
            .ok()?;
        let frame = frame?;
        frame.Initialize(None::<&IPropertyBag2>).ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        source.GetSize(&mut width, &mut height).ok()?;
        frame.SetSize(width, height).ok()?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format).ok()?;
        frame.WriteSource(source, std::ptr::null()).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()?;
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        let length = usize::try_from(stat.cbSize).ok()?;
        if length == 0 {
            return None;
        }
        let mut bytes = vec![0u8; length];
        let mut read = 0u32;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                u32::try_from(length).ok()?,
                Some(&mut read),
            )
            .ok()
            .ok()?;
        bytes.truncate(read as usize);
        (!bytes.is_empty()).then_some(bytes)
    }
}

fn build_program_index() -> BTreeMap<String, String> {
    let mut index = BTreeMap::new();
    let mut budget = MAX_PROGRAM_ENTRIES;
    let mut roots: Vec<(PathBuf, u8)> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        roots.push((local.join("Programs"), MAX_PROGRAM_DEPTH));
        roots.push((local.join("Microsoft").join("WindowsApps"), 0));
    }
    for variable in ["PROGRAMFILES", "ProgramFiles(x86)"] {
        if let Some(dir) = std::env::var_os(variable) {
            roots.push((PathBuf::from(dir), MAX_PROGRAM_DEPTH));
        }
    }
    for (root, depth) in roots {
        walk_programs(&root, 0, depth, &mut budget, &mut index);
    }
    index
}

fn walk_programs(
    dir: &Path,
    depth: u8,
    max_depth: u8,
    budget: &mut usize,
    index: &mut BTreeMap<String, String>,
) {
    if *budget == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *budget == 0 {
            return;
        }
        *budget = budget.saturating_sub(1);
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if depth < max_depth {
                walk_programs(&path, depth + 1, max_depth, budget, index);
            }
        } else if path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            && let Some(stem) = path.file_stem().and_then(OsStr::to_str)
        {
            let key = compact_name(stem);
            if !key.is_empty() {
                index
                    .entry(key)
                    .or_insert_with(|| path.to_string_lossy().into_owned());
            }
        }
    }
}

fn ensure_program_index() -> Option<Arc<BTreeMap<String, String>>> {
    let mut guard = PROGRAM_INDEX
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if guard.is_none() {
        let index = build_program_index();
        if !index.is_empty() {
            *guard = Some(Arc::new(index));
        }
    }
    guard.clone()
}

/// Ruta de un ejecutable encontrado en las carpetas comunes (incluidos los alias de
/// `WindowsApps`), por nombre de ejecutable o alias conocidos de la app.
pub(crate) fn program_index_path_for(key: &str) -> Option<String> {
    let index = ensure_program_index()?;
    for source in icon_sources_for_app(key) {
        let compact = compact_name(&source);
        if let Some(path) = index.get(&compact) {
            return Some(path.clone());
        }
    }
    None
}

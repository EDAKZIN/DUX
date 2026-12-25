//! Herramientas de archivos: dividir, unir, renombrar en masa y cambiar extensiones.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use dux_contracts::tool::{
    Category, Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;

const CATEGORIES: &[Category] = &[Category::Files];
const COPY_BUFFER: usize = 64 * 1024;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(FileSplit),
        Box::new(FileJoin),
        Box::new(BulkRename),
        Box::new(ChangeExtension),
    ]
}

fn required_path(input: &ToolInput, key: &str, message: &str) -> Result<PathBuf, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Err(ToolError::invalid(message));
    }
    Ok(PathBuf::from(raw))
}

// ---------------------------------------------------------------------------
// Dividir archivos
// ---------------------------------------------------------------------------

const SPLIT_UNITS: &[Choice] = &[
    Choice {
        value: "kb",
        label_key: "tools.files.split.opt.kb",
    },
    Choice {
        value: "mb",
        label_key: "tools.files.split.opt.mb",
    },
];

struct FileSplit;

impl Tool for FileSplit {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "files.split",
            name_key: "tools.files.split.title",
            description_key: "tools.files.split.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("file", FieldKind::File(&[]), "tools.files.split.field.file")
                        .required(),
                    ToolField::new(
                        "part_size",
                        FieldKind::Integer,
                        "tools.files.split.field.part_size",
                    )
                    .required()
                    .placeholder("tools.files.split.field.part_size.placeholder")
                    .hint("tools.files.split.field.part_size.hint"),
                    ToolField::new(
                        "unit",
                        FieldKind::Choice(SPLIT_UNITS),
                        "tools.files.split.field.unit",
                    )
                    .default_value("mb"),
                    ToolField::new(
                        "output_folder",
                        FieldKind::Folder,
                        "tools.files.split.field.output_folder",
                    )
                    .hint("tools.files.split.field.output_folder.hint"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let file = required_path(input, "file", "selecciona un archivo para dividir")?;
        let metadata = fs::metadata(&file).map_err(|error| {
            ToolError::invalid(format!("no se puede leer '{}': {error}", file.display()))
        })?;
        if !metadata.is_file() {
            return Err(ToolError::invalid(format!(
                "'{}' no es un archivo",
                file.display()
            )));
        }
        let total = metadata.len();
        if total == 0 {
            return Err(ToolError::invalid(
                "el archivo está vacío; no hay nada que dividir",
            ));
        }
        if input.text("part_size").trim().is_empty() {
            return Err(ToolError::invalid("indica el tamaño de cada parte"));
        }
        let part_size = input.integer("part_size")?;
        if part_size <= 0 {
            return Err(ToolError::invalid(
                "el tamaño de cada parte debe ser mayor que 0",
            ));
        }
        let multiplier: u64 = match input.choice("unit").unwrap_or("mb") {
            "kb" => 1024,
            "mb" => 1024 * 1024,
            other => return Err(ToolError::invalid(format!("unidad no válida: {other}"))),
        };
        let part_bytes = (part_size as u64)
            .checked_mul(multiplier)
            .ok_or_else(|| ToolError::invalid("el tamaño de cada parte es demasiado grande"))?;
        let folder = if input.text("output_folder").trim().is_empty() {
            file.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."))
        } else {
            PathBuf::from(input.text("output_folder").trim())
        };
        fs::create_dir_all(&folder).map_err(|error| {
            ToolError::failed(format!(
                "no se pudo crear la carpeta '{}': {error}",
                folder.display()
            ))
        })?;
        let file_name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| ToolError::invalid("el nombre del archivo no es válido"))?;
        let message = t("tools.files.split.progress");
        let mut source = File::open(&file).map_err(|error| {
            ToolError::failed(format!("no se pudo abrir '{}': {error}", file.display()))
        })?;
        let mut created: Vec<PathBuf> = Vec::new();

        let result = (|| -> Result<(), ToolError> {
            let mut buffer = vec![0u8; COPY_BUFFER];
            let mut remaining_total = total;
            let mut copied = 0u64;
            let mut index = 1u32;
            while remaining_total > 0 {
                if ctx.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                let target = folder.join(format!("{file_name}.part{index:03}"));
                let file_out = File::create(&target).map_err(|error| {
                    ToolError::failed(format!("no se pudo crear '{}': {error}", target.display()))
                })?;
                created.push(target.clone());
                let mut writer = BufWriter::new(file_out);
                let mut remaining_part = part_bytes;
                while remaining_part > 0 && remaining_total > 0 {
                    if ctx.is_cancelled() {
                        return Err(ToolError::Cancelled);
                    }
                    let want =
                        remaining_part.min(remaining_total).min(buffer.len() as u64) as usize;
                    let read = source.read(&mut buffer[..want]).map_err(|error| {
                        ToolError::failed(format!("error al leer '{}': {error}", file.display()))
                    })?;
                    if read == 0 {
                        break;
                    }
                    writer.write_all(&buffer[..read]).map_err(|error| {
                        ToolError::failed(format!(
                            "error al escribir '{}': {error}",
                            target.display()
                        ))
                    })?;
                    remaining_part -= read as u64;
                    remaining_total -= read as u64;
                    copied += read as u64;
                    ctx.progress(copied as f32 / total as f32, &message);
                }
                writer.flush().map_err(|error| {
                    ToolError::failed(format!("error al cerrar '{}': {error}", target.display()))
                })?;
                index += 1;
            }
            Ok(())
        })();

        if let Err(error) = result {
            for path in &created {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        ctx.progress(1.0, &message);
        let lines: Vec<String> = created
            .iter()
            .map(|path| {
                let size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("{name} ({})", human_bytes(size))
            })
            .collect();
        Ok(ToolOutput::mixed(
            Some(lines.join("\n")),
            created,
            Some(folder),
        ))
    }
}

// ---------------------------------------------------------------------------
// Unir archivos
// ---------------------------------------------------------------------------

struct FileJoin;

impl Tool for FileJoin {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "files.join",
            name_key: "tools.files.join.title",
            description_key: "tools.files.join.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "files",
                        FieldKind::Files(&[]),
                        "tools.files.join.field.files",
                    )
                    .hint("tools.files.join.field.files.hint"),
                    ToolField::new("folder", FieldKind::Folder, "tools.files.join.field.folder")
                        .hint("tools.files.join.field.folder.hint"),
                    ToolField::new(
                        "output",
                        FieldKind::SaveFile(&[]),
                        "tools.files.join.field.output",
                    )
                    .required(),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw_files: Vec<PathBuf> = input
            .text("files")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect();
        let folder_text = input.text("folder").trim();
        let output = required_path(input, "output", "indica el archivo de salida")?;
        if !raw_files.is_empty() && !folder_text.is_empty() {
            return Err(ToolError::invalid(
                "indica los archivos o una carpeta, no ambos",
            ));
        }
        let inputs: Vec<PathBuf> = if !raw_files.is_empty() {
            for path in &raw_files {
                let metadata = fs::metadata(path).map_err(|error| {
                    ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
                })?;
                if !metadata.is_file() {
                    return Err(ToolError::invalid(format!(
                        "'{}' no es un archivo",
                        path.display()
                    )));
                }
            }
            raw_files
        } else if !folder_text.is_empty() {
            let folder = PathBuf::from(folder_text);
            let entries = fs::read_dir(&folder).map_err(|error| {
                ToolError::invalid(format!(
                    "no se puede abrir la carpeta '{}': {error}",
                    folder.display()
                ))
            })?;
            let mut parts: Vec<(u64, PathBuf)> = Vec::new();
            for entry in entries {
                let entry = entry.map_err(|error| {
                    ToolError::failed(format!("error al leer la carpeta: {error}"))
                })?;
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some((_, suffix)) = name.rsplit_once(".part")
                    && !suffix.is_empty()
                    && suffix.chars().all(|ch| ch.is_ascii_digit())
                {
                    let number: u64 = suffix.parse().map_err(|_| {
                        ToolError::invalid(format!("número de parte no válido en '{name}'"))
                    })?;
                    parts.push((number, path));
                }
            }
            if parts.is_empty() {
                return Err(ToolError::invalid(format!(
                    "la carpeta '{}' no contiene archivos .partNNN",
                    folder.display()
                )));
            }
            parts.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
            parts.into_iter().map(|(_, path)| path).collect()
        } else {
            return Err(ToolError::invalid(
                "indica los archivos a unir o una carpeta con partes .partNNN",
            ));
        };

        if output.file_name().is_none() {
            return Err(ToolError::invalid("indica un archivo de salida válido"));
        }
        if let Some(parent) = output
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| {
                ToolError::failed(format!(
                    "no se pudo crear la carpeta '{}': {error}",
                    parent.display()
                ))
            })?;
        }
        let output_abs = absolute_path(&output).map_err(|error| {
            ToolError::failed(format!(
                "no se pudo resolver la ruta de salida '{}': {error}",
                output.display()
            ))
        })?;
        let mut total = 0u64;
        for path in &inputs {
            let absolute = fs::canonicalize(path).map_err(|error| {
                ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
            })?;
            if absolute == output_abs {
                return Err(ToolError::invalid(
                    "la salida no puede ser uno de los archivos de entrada",
                ));
            }
            total += fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        }

        let message = t("tools.files.join.progress");
        let mut writer = BufWriter::new(File::create(&output).map_err(|error| {
            ToolError::failed(format!("no se pudo crear '{}': {error}", output.display()))
        })?);
        let result = (|| -> Result<(), ToolError> {
            let mut buffer = vec![0u8; COPY_BUFFER];
            let mut copied = 0u64;
            for path in &inputs {
                let mut source = File::open(path).map_err(|error| {
                    ToolError::failed(format!("no se pudo abrir '{}': {error}", path.display()))
                })?;
                loop {
                    if ctx.is_cancelled() {
                        return Err(ToolError::Cancelled);
                    }
                    let read = source.read(&mut buffer).map_err(|error| {
                        ToolError::failed(format!("error al leer '{}': {error}", path.display()))
                    })?;
                    if read == 0 {
                        break;
                    }
                    writer.write_all(&buffer[..read]).map_err(|error| {
                        ToolError::failed(format!(
                            "error al escribir '{}': {error}",
                            output.display()
                        ))
                    })?;
                    copied += read as u64;
                    let fraction = if total == 0 {
                        1.0
                    } else {
                        copied as f32 / total as f32
                    };
                    ctx.progress(fraction, &message);
                }
            }
            writer.flush().map_err(|error| {
                ToolError::failed(format!("error al cerrar '{}': {error}", output.display()))
            })?;
            Ok(())
        })();
        if let Err(error) = result {
            drop(writer);
            let _ = fs::remove_file(&output);
            return Err(error);
        }
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.files.join.out.output"),
            output.display(),
            t("tools.files.join.out.files"),
            inputs.len()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output.clone()], None))
    }
}

/// Ruta absoluta aunque el archivo todavía no exista (resuelve la carpeta padre).
fn absolute_path(path: &Path) -> std::io::Result<PathBuf> {
    if let Ok(canonical) = fs::canonicalize(path) {
        return Ok(canonical);
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "ruta sin nombre"))?;
    Ok(fs::canonicalize(parent)?.join(name))
}

// ---------------------------------------------------------------------------
// Plan común de renombrado en dos fases (temporales -> destino)
// ---------------------------------------------------------------------------

fn apply_rename_plan(folder: &Path, plan: &[(String, String)]) -> Result<(), ToolError> {
    let mut moved: Vec<(String, PathBuf, String)> = Vec::with_capacity(plan.len());
    for (index, (old_name, new_name)) in plan.iter().enumerate() {
        let source = folder.join(old_name);
        let temp = folder.join(format!(".dux-rename-{}-{index}.tmp", std::process::id()));
        if let Err(error) = fs::rename(&source, &temp) {
            for (previous_old, previous_temp, _) in moved.iter().rev() {
                let _ = fs::rename(previous_temp, folder.join(previous_old));
            }
            return Err(ToolError::failed(format!(
                "no se pudo renombrar '{old_name}': {error}"
            )));
        }
        moved.push((old_name.clone(), temp, new_name.clone()));
    }
    for (index, (_, temp, new_name)) in moved.iter().enumerate() {
        if let Err(error) = fs::rename(temp, folder.join(new_name)) {
            for (applied_old, _temp, applied_new) in moved.iter().take(index) {
                let _ = fs::rename(folder.join(applied_new), folder.join(applied_old));
            }
            for (rest_old, rest_temp, _) in moved.iter().skip(index) {
                let _ = fs::rename(rest_temp, folder.join(rest_old));
            }
            return Err(ToolError::failed(format!(
                "no se pudo renombrar a '{new_name}': {error}"
            )));
        }
    }
    Ok(())
}

/// Lee una carpeta: todos los nombres (archivos y carpetas) y los archivos ordenados.
fn read_folder(folder: &Path) -> Result<(HashSet<String>, Vec<String>), ToolError> {
    let entries = fs::read_dir(folder).map_err(|error| {
        ToolError::invalid(format!(
            "no se puede abrir la carpeta '{}': {error}",
            folder.display()
        ))
    })?;
    let mut existing = HashSet::new();
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| ToolError::failed(format!("error al leer la carpeta: {error}")))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        existing.insert(name.to_lowercase());
        let file_type = entry
            .file_type()
            .map_err(|error| ToolError::failed(format!("error al leer '{name}': {error}")))?;
        if file_type.is_file() {
            files.push(name);
        }
    }
    files.sort_by(|left, right| {
        left.to_lowercase()
            .cmp(&right.to_lowercase())
            .then_with(|| left.cmp(right))
    });
    Ok((existing, files))
}

fn validate_generated_name(name: &str) -> Result<(), ToolError> {
    let invalid = name.is_empty()
        || name.trim().is_empty()
        || name == "."
        || name == ".."
        || name.ends_with(' ')
        || name.ends_with('.')
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.chars().any(char::is_control);
    if invalid {
        return Err(ToolError::invalid(format!(
            "nombre de archivo no válido: '{name}'"
        )));
    }
    Ok(())
}

fn is_valid_extension(extension: &str) -> bool {
    !extension.is_empty()
        && !extension.chars().any(|ch| {
            ch.is_whitespace()
                || ch.is_control()
                || matches!(
                    ch,
                    '.' | '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
}

// ---------------------------------------------------------------------------
// Renombrador masivo
// ---------------------------------------------------------------------------

fn expand_pattern(pattern: &str, name: &str, number: i64) -> Result<String, ToolError> {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err(ToolError::invalid(format!(
                "marcador sin cerrar en el patrón: {}",
                &rest[open..]
            )));
        };
        match &after[..close] {
            "n" => out.push_str(&number.to_string()),
            "name" => out.push_str(name),
            other => {
                return Err(ToolError::invalid(format!(
                    "marcador desconocido en el patrón: {{{other}}} (usa {{n}} o {{name}})"
                )));
            }
        }
        rest = &after[close + 1..];
    }
    if rest.contains('}') {
        return Err(ToolError::invalid(
            "hay una llave de cierre sin abrir en el patrón",
        ));
    }
    out.push_str(rest);
    Ok(out)
}

struct BulkRename;

impl Tool for BulkRename {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "files.bulk_rename",
            name_key: "tools.files.bulk_rename.title",
            description_key: "tools.files.bulk_rename.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "folder",
                        FieldKind::Folder,
                        "tools.files.bulk_rename.field.folder",
                    )
                    .required(),
                    ToolField::new(
                        "pattern",
                        FieldKind::Text,
                        "tools.files.bulk_rename.field.pattern",
                    )
                    .required()
                    .placeholder("tools.files.bulk_rename.placeholder.pattern")
                    .hint("tools.files.bulk_rename.hint.pattern"),
                    ToolField::new(
                        "start",
                        FieldKind::Integer,
                        "tools.files.bulk_rename.field.start",
                    )
                    .default_value("1")
                    .hint("tools.files.bulk_rename.field.start.hint"),
                    ToolField::new(
                        "extension",
                        FieldKind::Text,
                        "tools.files.bulk_rename.field.extension",
                    )
                    .placeholder("tools.files.bulk_rename.field.extension.placeholder")
                    .hint("tools.files.bulk_rename.field.extension.hint"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let folder = required_path(input, "folder", "selecciona una carpeta")?;
        let pattern = input.text("pattern").trim();
        if pattern.is_empty() {
            return Err(ToolError::invalid("indica el patrón de renombrado"));
        }
        let start = if input.text("start").trim().is_empty() {
            1
        } else {
            input.integer("start")?
        };
        if start < 0 {
            return Err(ToolError::invalid(
                "el número inicial no puede ser negativo",
            ));
        }
        let extension = input
            .text("extension")
            .trim()
            .trim_start_matches('.')
            .to_string();
        if !extension.is_empty() && !is_valid_extension(&extension) {
            return Err(ToolError::invalid(format!(
                "extensión no válida: {extension}"
            )));
        }
        let metadata = fs::metadata(&folder).map_err(|error| {
            ToolError::invalid(format!(
                "no se puede abrir la carpeta '{}': {error}",
                folder.display()
            ))
        })?;
        if !metadata.is_dir() {
            return Err(ToolError::invalid(format!(
                "'{}' no es una carpeta",
                folder.display()
            )));
        }
        let (existing, files) = read_folder(&folder)?;
        if files.is_empty() {
            return Ok(ToolOutput::mixed(
                Some(t("tools.files.bulk_rename.out.no_changes")),
                Vec::new(),
                Some(folder),
            ));
        }
        let mut plan: Vec<(String, String)> = Vec::new();
        let mut targets: HashSet<String> = HashSet::new();
        for (index, old_name) in files.iter().enumerate() {
            let number = start
                .checked_add(index as i64)
                .ok_or_else(|| ToolError::invalid("el número inicial es demasiado grande"))?;
            let stem = Path::new(old_name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let original_extension = Path::new(old_name)
                .extension()
                .map(|ext| ext.to_string_lossy().into_owned());
            let expanded = expand_pattern(pattern, &stem, number)?;
            let new_name = if !extension.is_empty() {
                format!("{expanded}.{extension}")
            } else if let Some(original) = original_extension {
                format!("{expanded}.{original}")
            } else {
                expanded
            };
            validate_generated_name(&new_name)?;
            if new_name == *old_name {
                continue;
            }
            let old_lower = old_name.to_lowercase();
            let new_lower = new_name.to_lowercase();
            if !targets.insert(new_lower.clone()) {
                return Err(ToolError::invalid(format!(
                    "el renombrado produce nombres duplicados: '{new_name}'"
                )));
            }
            if existing.contains(&new_lower) && new_lower != old_lower {
                return Err(ToolError::invalid(format!(
                    "ya existe un archivo o carpeta llamado '{new_name}'; no se cambió nada"
                )));
            }
            plan.push((old_name.clone(), new_name));
        }
        if plan.is_empty() {
            return Ok(ToolOutput::mixed(
                Some(t("tools.files.bulk_rename.out.no_changes")),
                Vec::new(),
                Some(folder),
            ));
        }
        apply_rename_plan(&folder, &plan)?;
        let preview = plan
            .iter()
            .map(|(old_name, new_name)| format!("{old_name} -> {new_name}"))
            .collect::<Vec<_>>()
            .join("\n");
        let outputs: Vec<PathBuf> = plan
            .iter()
            .map(|(_, new_name)| folder.join(new_name))
            .collect();
        Ok(ToolOutput::mixed(Some(preview), outputs, Some(folder)))
    }
}

// ---------------------------------------------------------------------------
// Cambiar extensiones en masa
// ---------------------------------------------------------------------------

struct ChangeExtension;

impl Tool for ChangeExtension {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "files.change_extension",
            name_key: "tools.files.change_extension.title",
            description_key: "tools.files.change_extension.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "folder",
                        FieldKind::Folder,
                        "tools.files.change_extension.field.folder",
                    )
                    .required(),
                    ToolField::new(
                        "from_ext",
                        FieldKind::Text,
                        "tools.files.change_extension.field.from_ext",
                    )
                    .required()
                    .placeholder("tools.files.change_extension.field.from_ext.placeholder")
                    .hint("tools.files.change_extension.hint.from_ext"),
                    ToolField::new(
                        "to_ext",
                        FieldKind::Text,
                        "tools.files.change_extension.field.to_ext",
                    )
                    .placeholder("tools.files.change_extension.field.to_ext.placeholder")
                    .hint("tools.files.change_extension.hint.to_ext"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let folder = required_path(input, "folder", "selecciona una carpeta")?;
        let from_ext = input
            .text("from_ext")
            .trim()
            .trim_start_matches('.')
            .to_string();
        if from_ext.is_empty() {
            return Err(ToolError::invalid("indica la extensión de origen"));
        }
        if !is_valid_extension(&from_ext) {
            return Err(ToolError::invalid(format!(
                "extensión de origen no válida: {from_ext}"
            )));
        }
        let to_ext = input
            .text("to_ext")
            .trim()
            .trim_start_matches('.')
            .to_string();
        if !to_ext.is_empty() && !is_valid_extension(&to_ext) {
            return Err(ToolError::invalid(format!(
                "extensión de destino no válida: {to_ext}"
            )));
        }
        let (existing, files) = read_folder(&folder)?;
        let from_lower = from_ext.to_lowercase();
        let mut plan: Vec<(String, String)> = Vec::new();
        let mut targets: HashSet<String> = HashSet::new();
        for old_name in &files {
            let path = Path::new(old_name);
            let Some(file_ext) = path
                .extension()
                .map(|ext| ext.to_string_lossy().into_owned())
            else {
                continue;
            };
            if file_ext.to_lowercase() != from_lower {
                continue;
            }
            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let new_name = if to_ext.is_empty() {
                stem
            } else {
                format!("{stem}.{to_ext}")
            };
            validate_generated_name(&new_name)?;
            if new_name == *old_name {
                continue;
            }
            let old_lower = old_name.to_lowercase();
            let new_lower = new_name.to_lowercase();
            if !targets.insert(new_lower.clone()) {
                return Err(ToolError::invalid(format!(
                    "varios archivos acabarían con el mismo nombre: '{new_name}'; no se cambió nada"
                )));
            }
            if existing.contains(&new_lower) && new_lower != old_lower {
                return Err(ToolError::invalid(format!(
                    "ya existe un archivo o carpeta llamado '{new_name}'; no se cambió nada"
                )));
            }
            plan.push((old_name.clone(), new_name));
        }
        let label = t("tools.files.change_extension.out.renamed");
        if plan.is_empty() {
            return Ok(ToolOutput::mixed(
                Some(format!("{label}: 0")),
                Vec::new(),
                Some(folder),
            ));
        }
        apply_rename_plan(&folder, &plan)?;
        let mut text = format!("{label}: {}", plan.len());
        text.push('\n');
        text.push_str(
            &plan
                .iter()
                .map(|(old_name, new_name)| format!("{old_name} -> {new_name}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let outputs: Vec<PathBuf> = plan
            .iter()
            .map(|(_, new_name)| folder.join(new_name))
            .collect();
        Ok(ToolOutput::mixed(Some(text), outputs, Some(folder)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimpleContext;

    /// Carpeta temporal propia de cada test; se borra al soltar.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("dux-tools-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        tool.run(&input, &ctx)
    }

    fn file_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn dividir_en_partes_y_reconstruir() {
        let dir = TempDir::new("split");
        let source = dir.path.join("grande.bin");
        let data: Vec<u8> = (0..10_000u32).map(|value| (value % 251) as u8).collect();
        fs::write(&source, &data).unwrap();
        let output_folder = dir.path.join("partes");
        let tool = FileSplit;
        let input = ToolInput::new()
            .with("file", source.to_string_lossy())
            .with("part_size", "4")
            .with("unit", "kb")
            .with("output_folder", output_folder.to_string_lossy());
        let ctx = SimpleContext::new(&dir.path);
        let output = tool.run(&input, &ctx).unwrap();
        let parts: Vec<String> = output
            .files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            parts,
            vec![
                "grande.bin.part001",
                "grande.bin.part002",
                "grande.bin.part003"
            ]
        );
        assert_eq!(output.folder.as_deref(), Some(output_folder.as_path()));
        let sizes: Vec<u64> = output
            .files
            .iter()
            .map(|path| fs::metadata(path).unwrap().len())
            .collect();
        assert_eq!(sizes, vec![4096, 4096, 1808]);
        let joined: Vec<u8> = output
            .files
            .iter()
            .flat_map(|path| fs::read(path).unwrap())
            .collect();
        assert_eq!(joined, data);
        assert!(output.text.unwrap().contains("grande.bin.part001"));
        let events = ctx.events();
        assert!(!events.is_empty());
        assert_eq!(events.last().unwrap().fraction, Some(1.0));

        // Errores: tamaño 0, archivo inexistente y unidad inválida.
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("file", source.to_string_lossy())
                    .with("part_size", "0")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("file", dir.path.join("no-existe.bin").to_string_lossy())
                    .with("part_size", "1")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("file", source.to_string_lossy())
                    .with("part_size", "1")
                    .with("unit", "gb")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn dividir_cancelado_no_deja_partes_y_vacio_falla() {
        let dir = TempDir::new("split-cancel");
        let source = dir.path.join("datos.bin");
        fs::write(&source, vec![7u8; 3000]).unwrap();
        let tool = FileSplit;
        let input = ToolInput::new()
            .with("file", source.to_string_lossy())
            .with("part_size", "1")
            .with("unit", "kb")
            .with("output_folder", dir.path.to_string_lossy());
        let ctx = SimpleContext::new(&dir.path);
        ctx.cancel_token().cancel();
        assert!(matches!(tool.run(&input, &ctx), Err(ToolError::Cancelled)));
        assert_eq!(file_names(&dir.path), vec!["datos.bin"]);

        let empty = dir.path.join("vacio.bin");
        fs::write(&empty, b"").unwrap();
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("file", empty.to_string_lossy())
                    .with("part_size", "1")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn unir_por_lista_y_por_carpeta_ordenando_numeros() {
        let dir = TempDir::new("join");
        let folder = dir.path.join("partes");
        fs::create_dir_all(&folder).unwrap();
        // Nombres con ceros a la izquierda y un archivo ajeno que se ignora.
        fs::write(folder.join("foto.jpg.part001"), b"uno-").unwrap();
        fs::write(folder.join("foto.jpg.part002"), b"dos-").unwrap();
        fs::write(folder.join("foto.jpg.part010"), b"diez").unwrap();
        fs::write(folder.join("notas.txt"), b"ajeno").unwrap();

        let tool = FileJoin;
        let output_folder = dir.path.join("salida");
        let output_file = output_folder.join("unido.jpg");
        let ctx = SimpleContext::new(&dir.path);
        let result = tool
            .run(
                &ToolInput::new()
                    .with("folder", folder.to_string_lossy())
                    .with("output", output_file.to_string_lossy()),
                &ctx,
            )
            .unwrap();
        assert_eq!(fs::read(&output_file).unwrap(), b"uno-dos-diez");
        assert_eq!(result.files, vec![output_file.clone()]);
        assert!(result.text.unwrap().contains("3"));
        assert_eq!(ctx.events().last().unwrap().fraction, Some(1.0));

        // Lista explícita en el orden dado (un archivo por línea).
        let a = dir.path.join("a.bin");
        let b = dir.path.join("b.bin");
        fs::write(&a, b"AA").unwrap();
        fs::write(&b, b"BB").unwrap();
        let explicit = dir.path.join("explicito.bin");
        tool.run(
            &ToolInput::new()
                .with("files", format!("{}\n{}", b.display(), a.display()))
                .with("output", explicit.to_string_lossy()),
            &ctx,
        )
        .unwrap();
        assert_eq!(fs::read(&explicit).unwrap(), b"BBAA");

        // Errores: archivo inexistente, nada indicado, ambos a la vez y salida igual a entrada.
        let missing = dir.path.join("no-existe.bin");
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("files", missing.to_string_lossy())
                    .with("output", dir.path.join("x.bin").to_string_lossy())
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new().with("output", dir.path.join("x.bin").to_string_lossy())
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("files", a.to_string_lossy())
                    .with("folder", folder.to_string_lossy())
                    .with("output", dir.path.join("x.bin").to_string_lossy())
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("files", a.to_string_lossy())
                    .with("output", a.to_string_lossy())
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn unir_cancelado_limpia_la_salida() {
        let dir = TempDir::new("join-cancel");
        let a = dir.path.join("a.bin");
        fs::write(&a, vec![1u8; 4096]).unwrap();
        let output = dir.path.join("salida.bin");
        let tool = FileJoin;
        let ctx = SimpleContext::new(&dir.path);
        ctx.cancel_token().cancel();
        let result = tool.run(
            &ToolInput::new()
                .with("files", a.to_string_lossy())
                .with("output", output.to_string_lossy()),
            &ctx,
        );
        assert!(matches!(result, Err(ToolError::Cancelled)));
        assert!(!output.exists());
    }

    #[test]
    fn renombrador_masivo_con_patron_y_extension() {
        let dir = TempDir::new("bulk-rename");
        for name in ["c.txt", "a.txt", "b.txt"] {
            fs::write(dir.path.join(name), name).unwrap();
        }
        let tool = BulkRename;
        let output = run(
            &tool,
            ToolInput::new()
                .with("folder", dir.path.to_string_lossy())
                .with("pattern", "foto_{n}")
                .with("start", "2"),
        )
        .unwrap();
        assert_eq!(
            file_names(&dir.path),
            vec!["foto_2.txt", "foto_3.txt", "foto_4.txt"]
        );
        let text = output.text.unwrap();
        assert!(text.contains("a.txt -> foto_2.txt"));
        assert!(text.contains("b.txt -> foto_3.txt"));
        assert!(text.contains("c.txt -> foto_4.txt"));
        assert_eq!(output.files.len(), 3);

        // Patrón con {name} y extensión destino.
        let renames = dir.path.join("renames");
        fs::create_dir_all(&renames).unwrap();
        for name in ["uno.txt", "dos.txt"] {
            fs::write(renames.join(name), name).unwrap();
        }
        run(
            &tool,
            ToolInput::new()
                .with("folder", renames.to_string_lossy())
                .with("pattern", "doc_{name}")
                .with("extension", ".md"),
        )
        .unwrap();
        assert_eq!(file_names(&renames), vec!["doc_dos.md", "doc_uno.md"]);

        // Mismo nombre generado para todos: conflicto y no se toca nada.
        let conflict = dir.path.join("conflict");
        fs::create_dir_all(&conflict).unwrap();
        fs::write(conflict.join("x.txt"), "x").unwrap();
        fs::write(conflict.join("y.txt"), "y").unwrap();
        let error = run(
            &tool,
            ToolInput::new()
                .with("folder", conflict.to_string_lossy())
                .with("pattern", "igual"),
        )
        .unwrap_err();
        assert!(matches!(error, ToolError::Invalid(_)));
        assert_eq!(file_names(&conflict), vec!["x.txt", "y.txt"]);

        // Colisión con una carpeta existente: aborta antes de renombrar.
        let blocked = dir.path.join("blocked");
        fs::create_dir_all(blocked.join("foto_1.txt")).unwrap();
        fs::write(blocked.join("a.txt"), "a").unwrap();
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("folder", blocked.to_string_lossy())
                    .with("pattern", "foto_{n}"),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert_eq!(file_names(&blocked), vec!["a.txt", "foto_1.txt"]);

        // Patrón inválido y carpeta inexistente.
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("folder", conflict.to_string_lossy())
                    .with("pattern", "foto_{x}"),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("folder", dir.path.join("no-existe").to_string_lossy())
                    .with("pattern", "foto_{n}"),
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn cambiar_extensiones_en_masa() {
        let dir = TempDir::new("change-ext");
        for name in ["a.jpg", "b.JPG", "c.png", "d.txt"] {
            fs::write(dir.path.join(name), name).unwrap();
        }
        let tool = ChangeExtension;
        let output = run(
            &tool,
            ToolInput::new()
                .with("folder", dir.path.to_string_lossy())
                .with("from_ext", ".jpg")
                .with("to_ext", "jpeg"),
        )
        .unwrap();
        assert_eq!(
            file_names(&dir.path),
            vec!["a.jpeg", "b.jpeg", "c.png", "d.txt"]
        );
        let text = output.text.unwrap();
        assert!(text.starts_with(&format!(
            "{}: 2",
            dux_core::i18n::translate("es", "tools.files.change_extension.out.renamed")
        )));

        // Quitar extensión dejando el destino vacío.
        let strip = dir.path.join("strip");
        fs::create_dir_all(&strip).unwrap();
        fs::write(strip.join("nota.txt"), "n").unwrap();
        fs::write(strip.join("otra.txt"), "o").unwrap();
        run(
            &tool,
            ToolInput::new()
                .with("folder", strip.to_string_lossy())
                .with("from_ext", "txt"),
        )
        .unwrap();
        assert_eq!(file_names(&strip), vec!["nota", "otra"]);

        // Destino ya existente: aborta sin tocar nada.
        let blocked = dir.path.join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        fs::write(blocked.join("foto.jpg"), "j").unwrap();
        fs::write(blocked.join("foto.png"), "p").unwrap();
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("folder", blocked.to_string_lossy())
                    .with("from_ext", "jpg")
                    .with("to_ext", "png"),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert_eq!(file_names(&blocked), vec!["foto.jpg", "foto.png"]);

        // Sin coincidencias: cuenta 0; extensión de origen vacía: error.
        let empty = dir.path.join("empty");
        fs::create_dir_all(&empty).unwrap();
        fs::write(empty.join("a.txt"), "a").unwrap();
        let none = run(
            &tool,
            ToolInput::new()
                .with("folder", empty.to_string_lossy())
                .with("from_ext", "jpg")
                .with("to_ext", "png"),
        )
        .unwrap();
        assert!(none.text.unwrap().ends_with(": 0"));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("folder", empty.to_string_lossy())
                    .with("from_ext", "  "),
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("folder", empty.to_string_lossy())
                    .with("from_ext", "txt")
                    .with("to_ext", "p/g"),
            ),
            Err(ToolError::Invalid(_))
        ));
    }
}

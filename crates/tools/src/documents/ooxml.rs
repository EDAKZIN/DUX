//! Empaquetado mínimo de libros OOXML (XLSX/PPTX) con zip.

use std::io::{Cursor, Write};

use dux_contracts::tool::ToolError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Declaración XML común a todas las partes generadas.
pub(crate) const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";

/// Comprime las partes XML y guarda las imágenes JPEG sin recomprimir.
pub(crate) fn package_zip(
    entries: Vec<(String, Vec<u8>)>,
    what: &str,
) -> Result<Vec<u8>, ToolError> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        let method = if name.to_ascii_lowercase().ends_with(".jpg") {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        writer
            .start_file(name.as_str(), options)
            .map_err(|error| ToolError::failed(format!("no se pudo crear el {what}: {error}")))?;
        writer
            .write_all(&data)
            .map_err(|error| ToolError::failed(format!("no se pudo crear el {what}: {error}")))?;
    }
    let cursor = writer
        .finish()
        .map_err(|error| ToolError::failed(format!("no se pudo cerrar el {what}: {error}")))?;
    Ok(cursor.into_inner())
}

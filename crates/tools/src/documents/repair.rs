//! Reparación de PDF dañado: carga tolerante de lopdf, reconstrucción de la tabla de
//! referencias cruzadas escaneando objetos y re-guardado limpio.
//!
//! No recupera contenido cuyo stream esté corrupto (texto/imágenes ilegibles), solo la
//! estructura del documento: xref/startxref/trailer ausentes o con desplazamientos erróneos,
//! objetos huérfanos y catálogo o árbol de páginas localizables por escaneo.

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use dux_core::logging;
use lopdf::xref::XrefRecovery;
use lopdf::{Document, LoadOptions};

use super::{
    FILTER_PDF, descriptor, read_bytes, required_path, resolve_output, stats_view, write_bytes,
};

const REPAIR_FAILED: &str = "No se pudo reparar el PDF.";
const REPAIR_ENCRYPTED: &str = "No se puede reparar un PDF protegido con contraseña.";

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(RepairPdf)]
}

fn encrypted_error() -> ToolError {
    ToolError::failed(REPAIR_ENCRYPTED)
}

fn looks_encrypted(bytes: &[u8]) -> bool {
    bytes
        .windows(b"/Encrypt".len())
        .any(|window| window == b"/Encrypt")
}

fn usable(doc: &Document) -> bool {
    !doc.get_pages().is_empty() && doc.catalog().is_ok()
}

/// Obtiene un documento utilizable: primero carga tolerante normal y, si falla o queda
/// inservible, reconstruye la tabla escaneando el archivo. Devuelve si hubo reconstrucción.
fn load_repaired(bytes: &[u8]) -> Result<(Document, bool), ToolError> {
    let normal = Document::load_mem(bytes);
    if let Ok(doc) = &normal
        && doc.is_encrypted()
    {
        return Err(encrypted_error());
    }
    let need_rebuild = match &normal {
        Ok(doc) => doc.xref_recovery.is_some() || !usable(doc),
        Err(_) => true,
    };
    if need_rebuild {
        let options = LoadOptions {
            force_reconstruct: true,
            ..LoadOptions::default()
        };
        match Document::load_mem_with_options(bytes, options) {
            Ok(rebuilt) if rebuilt.is_encrypted() => return Err(encrypted_error()),
            Ok(rebuilt) if rebuilt.xref_recovery == Some(XrefRecovery::Reconstructed) => {
                let pages = rebuilt.get_pages().len();
                let normal_pages = normal
                    .as_ref()
                    .ok()
                    .map(|doc| doc.get_pages().len())
                    .unwrap_or(0);
                if usable(&rebuilt) && pages >= normal_pages {
                    return Ok((rebuilt, true));
                }
                logging::warn(&format!(
                    "repair: la reconstrucción quedó inservible ({pages} páginas)"
                ));
            }
            Ok(_) => {}
            Err(error) => logging::warn(&format!("repair: falló la reconstrucción: {error}")),
        }
    }
    match normal {
        Ok(doc) if usable(&doc) => Ok((doc, false)),
        Ok(_) => {
            logging::warn("repair: el PDF no tiene catálogo o páginas legibles");
            Err(ToolError::failed(REPAIR_FAILED))
        }
        Err(error) => {
            logging::warn(&format!("repair: no se pudo cargar el PDF: {error}"));
            if looks_encrypted(bytes) {
                Err(encrypted_error())
            } else {
                Err(ToolError::failed(REPAIR_FAILED))
            }
        }
    }
}

struct RepairPdf;

impl Tool for RepairPdf {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.repair", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.repair.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.repair.field.output",
                )
                .hint("tools.pdf.repair.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let bytes = read_bytes(&source)?;
        let message = t("tools.pdf.repair.progress");
        ctx.progress(0.2, &message);
        if !bytes.windows(5).any(|window| window == b"%PDF-") {
            logging::warn("repair: el archivo no contiene cabecera %PDF-");
            return Err(ToolError::failed(REPAIR_FAILED));
        }
        let (mut doc, rebuilt) = load_repaired(&bytes)?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let pages = doc.get_pages().len();
        let objects = doc.objects.len();
        let mut clean = Vec::new();
        doc.save_to(&mut clean).map_err(|error| {
            logging::warn(&format!("repair: no se pudo guardar el PDF: {error}"));
            ToolError::failed(REPAIR_FAILED)
        })?;
        let output = resolve_output(&source, input.text("output"), "pdf", "-reparado")?;
        write_bytes(&output, &clean)?;
        ctx.progress(1.0, &message);

        let repaired_label = t("tools.pdf.repair.out.repaired");
        let pages_unit = t("tools.pdf.repair.unit.pages");
        let objects_unit = t("tools.pdf.repair.unit.objects");
        let rebuilt_label = t("tools.pdf.repair.out.rebuilt");
        let rebuilt_value = if rebuilt {
            t("tools.pdf.repair.out.yes")
        } else {
            t("tools.pdf.repair.out.no")
        };
        let output_label = t("tools.pdf.repair.out.output");
        let text = format!(
            "{repaired_label}: {pages} {pages_unit} · {objects} {objects_unit} · {rebuilt_label}: {rebuilt_value} · {output_label}: {}",
            output.display()
        );
        let view = stats_view(
            StatItem::new(t("tools.pdf.repair.out.pages"), pages.to_string())
                .unit(pages_unit)
                .hero(),
            vec![
                StatItem::new(t("tools.pdf.repair.out.objects"), objects.to_string())
                    .unit(objects_unit),
                StatItem::new(rebuilt_label, rebuilt_value),
            ],
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

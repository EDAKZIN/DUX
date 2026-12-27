//! Conversión de PDF a PowerPoint (PPTX OOXML propio): una diapositiva por página con la
//! página renderizada como imagen JPEG a tamaño completo. El tamaño de diapositiva toma la
//! proporción de la primera página renderizada (ancho 13,333 in = 12 192 000 EMU); si las
//! demás páginas tienen otra proporción, su imagen se estira para llenar la diapositiva.

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use dux_core::logging;
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;

use super::ooxml::{XML_DECL, package_zip};
use super::pdf_tools::load_pdf_bytes;
use super::pdfium;
use super::pdfutil::parse_page_selection;
use super::{
    FILTER_PDF, FILTER_PPTX, descriptor, required_path, resolve_output, stats_view, write_bytes,
};

/// Resolución de renderizado de cada página (ppp); suficiente para pantalla y proyector.
const RENDER_DPI: u32 = 150;
/// Ancho de diapositiva en EMU (13,333 in, relación 16:9 si la página es 16:9).
const SLIDE_WIDTH_EMU: i64 = 12_192_000;

const SLIDE_RELS_NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(PdfToPowerpoint)]
}

/// Imagen ya codificada de una diapositiva.
#[derive(Clone, Debug)]
pub(crate) struct SlideImage {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub number: u32,
}

fn encode_jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>, ToolError> {
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
    encoder.encode_image(image).map_err(|error| {
        ToolError::failed(format!("no se pudo codificar la imagen JPG: {error}"))
    })?;
    Ok(out)
}

fn empty_sp_tree() -> &'static str {
    "<p:spTree>\
<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>\
</p:spTree>"
}

fn slide_xml(slide: &SlideImage, slide_height: i64) -> String {
    let name = format!(
        "{} {}",
        t("tools.pdf.pdf_to_powerpoint.slide"),
        slide.number
    );
    format!(
        "{XML_DECL}<p:sld {SLIDE_RELS_NS}><p:cSld><p:spTree>\
<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>\
<p:pic>\
<p:nvPicPr><p:cNvPr id=\"2\" name=\"{}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
<p:blipFill><a:blip r:embed=\"rId2\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
<p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{SLIDE_WIDTH_EMU}\" cy=\"{slide_height}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>\
</p:pic>\
</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>",
        super::docxutil::xml_escape(&name)
    )
}

fn slide_rels(index: usize) -> String {
    format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/image{index}.jpg\"/>\
</Relationships>"
    )
}

fn slide_master_xml() -> String {
    format!(
        "{XML_DECL}<p:sldMaster {SLIDE_RELS_NS}>\
<p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{}</p:cSld>\
<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>\
<p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>\
<p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles>\
</p:sldMaster>",
        empty_sp_tree()
    )
}

fn slide_layout_xml() -> String {
    format!(
        "{XML_DECL}<p:sldLayout {SLIDE_RELS_NS} type=\"blank\" preserve=\"1\">\
<p:cSld name=\"Blank\">{}</p:cSld>\
<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>\
</p:sldLayout>",
        empty_sp_tree()
    )
}

fn slide_master_rels() -> String {
    format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme1.xml\"/>\
</Relationships>"
    )
}

fn slide_layout_rels() -> String {
    format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/>\
</Relationships>"
    )
}

fn theme_xml() -> String {
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = "<a:ln w=\"6350\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:prstDash val=\"solid\"/><a:miter lim=\"800000\"/></a:ln>";
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "{XML_DECL}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"DUX\">\
<a:themeElements>\
<a:clrScheme name=\"DUX\">\
<a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1>\
<a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1>\
<a:dk2><a:srgbClr val=\"1F2937\"/></a:dk2>\
<a:lt2><a:srgbClr val=\"E5E7EB\"/></a:lt2>\
<a:accent1><a:srgbClr val=\"2563EB\"/></a:accent1>\
<a:accent2><a:srgbClr val=\"0EA5E9\"/></a:accent2>\
<a:accent3><a:srgbClr val=\"10B981\"/></a:accent3>\
<a:accent4><a:srgbClr val=\"F59E0B\"/></a:accent4>\
<a:accent5><a:srgbClr val=\"EF4444\"/></a:accent5>\
<a:accent6><a:srgbClr val=\"8B5CF6\"/></a:accent6>\
<a:hlink><a:srgbClr val=\"0563C1\"/></a:hlink>\
<a:folHlink><a:srgbClr val=\"954F72\"/></a:folHlink>\
</a:clrScheme>\
<a:fontScheme name=\"DUX\">\
<a:majorFont><a:latin typeface=\"Calibri Light\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:majorFont>\
<a:minorFont><a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:minorFont>\
</a:fontScheme>\
<a:fmtScheme name=\"DUX\">\
<a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst>\
<a:lnStyleLst>{line}{line}{line}</a:lnStyleLst>\
<a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst>\
<a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst>\
</a:fmtScheme>\
</a:themeElements>\
</a:theme>"
    )
}

/// Alto de diapositiva según la proporción de la primera imagen.
fn slide_height(slides: &[SlideImage]) -> i64 {
    let first = &slides[0];
    let height = (SLIDE_WIDTH_EMU as f64) * f64::from(first.height) / f64::from(first.width.max(1));
    (height.round() as i64).max(1)
}

/// Genera el paquete PPTX completo y devuelve sus bytes.
pub(crate) fn build_pptx(slides: &[SlideImage]) -> Result<Vec<u8>, ToolError> {
    if slides.is_empty() {
        return Err(ToolError::invalid("no hay páginas para crear diapositivas"));
    }
    let count = slides.len();
    let height = slide_height(slides);

    let mut overrides = String::new();
    for index in 1..=count {
        overrides.push_str(&format!(
            "<Override PartName=\"/ppt/slides/slide{index}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"
        ));
    }
    let content_types = format!(
        "{XML_DECL}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>\
<Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/>\
<Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/>\
<Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/>\
<Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>\
{overrides}</Types>"
    );
    let root_rels = format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/>\
</Relationships>"
    );

    let mut slide_ids = String::new();
    let mut presentation_rels = String::from(
        "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>",
    );
    for index in 1..=count {
        slide_ids.push_str(&format!(
            "<p:sldId id=\"{}\" r:id=\"rId{}\"/>",
            255 + index,
            index + 1
        ));
        presentation_rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{index}.xml\"/>",
            index + 1
        ));
    }
    let theme_rel_id = count + 2;
    presentation_rels.push_str(&format!(
        "<Relationship Id=\"rId{theme_rel_id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/>"
    ));
    let presentation = format!(
        "{XML_DECL}<p:presentation {SLIDE_RELS_NS}>\
<p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>\
<p:sldIdLst>{slide_ids}</p:sldIdLst>\
<p:sldSz cx=\"{SLIDE_WIDTH_EMU}\" cy=\"{height}\"/>\
<p:notesSz cx=\"6858000\" cy=\"9144000\"/>\
</p:presentation>"
    );
    let presentation_rels = format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{presentation_rels}</Relationships>"
    );

    let mut entries: Vec<(String, Vec<u8>)> = vec![
        (
            "[Content_Types].xml".to_string(),
            content_types.into_bytes(),
        ),
        ("_rels/.rels".to_string(), root_rels.into_bytes()),
        (
            "ppt/presentation.xml".to_string(),
            presentation.into_bytes(),
        ),
        (
            "ppt/_rels/presentation.xml.rels".to_string(),
            presentation_rels.into_bytes(),
        ),
        (
            "ppt/slideMasters/slideMaster1.xml".to_string(),
            slide_master_xml().into_bytes(),
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".to_string(),
            slide_master_rels().into_bytes(),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".to_string(),
            slide_layout_xml().into_bytes(),
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_string(),
            slide_layout_rels().into_bytes(),
        ),
        ("ppt/theme/theme1.xml".to_string(), theme_xml().into_bytes()),
    ];
    for (index, slide) in slides.iter().enumerate() {
        let number = index + 1;
        entries.push((
            format!("ppt/slides/slide{number}.xml"),
            slide_xml(slide, height).into_bytes(),
        ));
        entries.push((
            format!("ppt/slides/_rels/slide{number}.xml.rels"),
            slide_rels(number).into_bytes(),
        ));
        entries.push((format!("ppt/media/image{number}.jpg"), slide.jpeg.clone()));
    }
    package_zip(entries, "PPTX")
}

struct PdfToPowerpoint;

impl Tool for PdfToPowerpoint {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.pdf_to_powerpoint", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.pdf_to_powerpoint.field.file",
                )
                .required(),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.pdf_to_powerpoint.field.pages",
                )
                .placeholder("tools.pdf.pdf_to_powerpoint.field.pages.placeholder")
                .hint("tools.pdf.pdf_to_powerpoint.field.pages.hint"),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.pdf.pdf_to_powerpoint.field.quality",
                )
                .default_value("85")
                .hint("tools.pdf.pdf_to_powerpoint.field.quality.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PPTX),
                    "tools.pdf.pdf_to_powerpoint.field.output",
                )
                .hint("tools.pdf.pdf_to_powerpoint.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let (bytes, _doc, total) = load_pdf_bytes(&source)?;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let quality_raw = input.text("quality").trim();
        let quality: u8 = if quality_raw.is_empty() {
            85
        } else {
            let value = input.number("quality")?;
            if !(1.0..=100.0).contains(&value) {
                return Err(ToolError::invalid(
                    "la calidad JPG debe estar entre 1 y 100",
                ));
            }
            value.round() as u8
        };
        let message = t("tools.pdf.pdf_to_powerpoint.progress");
        let count = selected.len();
        let mut slides: Vec<SlideImage> = Vec::with_capacity(count);
        let mut skipped = 0usize;
        let mut last_error: Option<String> = None;

        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(0.9 * index as f32 / count.max(1) as f32, &message);
            let rendered = pdfium::render_pages(&bytes, &[number], RENDER_DPI, |_, _| {
                if ctx.is_cancelled() {
                    Err(ToolError::Cancelled)
                } else {
                    Ok(())
                }
            });
            match rendered {
                Ok(mut pages) => {
                    let Some((_, image)) = pages.pop() else {
                        skipped += 1;
                        logging::warn(&format!(
                            "pdf_to_powerpoint: PDFium no devolvió imagen para la página {number}"
                        ));
                        continue;
                    };
                    let jpeg = encode_jpeg(&image, quality)?;
                    slides.push(SlideImage {
                        jpeg,
                        width: image.width(),
                        height: image.height(),
                        number,
                    });
                }
                Err(ToolError::Cancelled) => return Err(ToolError::Cancelled),
                Err(error) => {
                    skipped += 1;
                    let detail = error.to_string();
                    logging::warn(&format!(
                        "pdf_to_powerpoint: se omite la página {number}: {detail}"
                    ));
                    last_error = Some(detail);
                }
            }
        }
        if slides.is_empty() {
            let detail = last_error.unwrap_or_else(|| "no se renderizó ninguna página".to_string());
            return Err(ToolError::failed(format!(
                "no se pudo crear el PowerPoint: {detail}"
            )));
        }
        let package = build_pptx(&slides)?;
        let output = resolve_output(&source, input.text("output"), "pptx", "-convertido")?;
        write_bytes(&output, &package)?;
        ctx.progress(1.0, &message);

        let slides_label = t("tools.pdf.pdf_to_powerpoint.out.slides");
        let output_label = t("tools.pdf.pdf_to_powerpoint.out.output");
        let mut text = format!(
            "{slides_label}: {} · {output_label}: {}",
            slides.len(),
            output.display()
        );
        if skipped > 0 {
            text.push_str(&format!(
                " · {}: {skipped}",
                t("tools.pdf.pdf_to_powerpoint.out.skipped")
            ));
        }
        let mut extras = Vec::new();
        if skipped > 0 {
            extras.push(StatItem::new(
                t("tools.pdf.pdf_to_powerpoint.out.skipped"),
                skipped.to_string(),
            ));
        }
        let view = stats_view(
            StatItem::new(slides_label, slides.len().to_string()).hero(),
            extras,
        );
        let files = vec![output.clone()];
        Ok(ToolOutput::mixed(Some(text), files, None).with_view(view))
    }
}

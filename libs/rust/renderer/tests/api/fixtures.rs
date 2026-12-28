use std::fmt::Write as _;

use anyhow::Result;

use crate::helpers::image_output;

pub const DECK_FODP: &[u8] = include_bytes!("../fixtures/deck.fodp");
pub const DOCUMENT_FODT: &[u8] = include_bytes!("../fixtures/document.fodt");
pub const HIDDEN_SLIDE_FODP: &[u8] = include_bytes!("../fixtures/hidden-slide.fodp");
pub const LIVE_CELLS_FODS: &[u8] = include_bytes!("../fixtures/live-cells.fods");
pub const LIVE_FIELDS_FODT: &[u8] = include_bytes!("../fixtures/live-fields.fodt");
pub const OWN_BOOKMARKS_FODT: &[u8] = include_bytes!("../fixtures/own-bookmarks.fodt");
pub const SHEET_FODS: &[u8] = include_bytes!("../fixtures/sheet.fods");
pub const TALL_FODS: &[u8] = include_bytes!("../fixtures/tall.fods");
pub const TRACKED_FODT: &[u8] = include_bytes!("../fixtures/tracked.fodt");

/// A flat ODT, with `document.fodt`'s namespaces, whose text body holds `paragraphs`.
pub fn flat_text(paragraphs: &str) -> String {
    format!("{FLAT_TEXT_HEAD}{paragraphs}{FLAT_TEXT_TAIL}")
}

/// Converts a flat ODT with the image's own LibreOffice to the format its `extension` names, such as `docx` or `doc`.
pub async fn fodt_as(fodt: &[u8], extension: &str) -> Result<Vec<u8>> {
    let script = format!(
        "cat > d.fodt && {SOFFICE_CONVERT} {extension} --outdir out d.fodt >/dev/null 2>&1 \
         && cat out/d.{extension}"
    );
    image_output(&script, fodt).await
}

pub fn two_page_pdf() -> Result<Vec<u8>> {
    let stream = format!(
        "<< /Length {} >>\nstream\n{PAGE_CONTENT}endstream",
        PAGE_CONTENT.len()
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] /Resources << /Font << /F1 6 0 R >> >> >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 1000 792] /Contents 5 0 R >>",
        &stream,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut entries = String::from("0000000000 65535 f \n");
    for (index, object) in objects.iter().enumerate() {
        writeln!(entries, "{:010} 00000 n ", pdf.len())?;
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1)?;
    }
    let xref_offset = pdf.len();
    let entry_count = objects.len() + 1;
    writeln!(
        pdf,
        "xref\n0 {entry_count}\n{entries}trailer\n<< /Size {entry_count} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF"
    )?;
    Ok(pdf.into_bytes())
}

const FLAT_TEXT_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
  office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text">
  <office:body><office:text>"#;
const FLAT_TEXT_TAIL: &str = "</office:text></office:body></office:document>\n";
const PAGE_CONTENT: &str = "BT /F1 24 Tf 72 720 Td (Hello) Tj ET\n";
const SOFFICE_CONVERT: &str =
    "soffice --headless --norestore -env:UserInstallation=file:///scratch/office --convert-to";

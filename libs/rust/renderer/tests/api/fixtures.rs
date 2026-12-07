use std::fmt::Write as _;
use std::io::{Cursor, Write};

use anyhow::Result;
use cfb::CompoundFile;

use crate::helpers::image_output;

pub const DECK_FODP: &[u8] = include_bytes!("../fixtures/deck.fodp");
pub const DOCUMENT_FODT: &[u8] = include_bytes!("../fixtures/document.fodt");
pub const HIDDEN_SLIDE_FODP: &[u8] = include_bytes!("../fixtures/hidden-slide.fodp");
pub const LIVE_CELLS_FODS: &[u8] = include_bytes!("../fixtures/live-cells.fods");
pub const LIVE_FIELDS_FODT: &[u8] = include_bytes!("../fixtures/live-fields.fodt");
pub const LOCKED_PDF: &[u8] = include_bytes!("../fixtures/locked.pdf");
pub const OWN_BOOKMARKS_FODT: &[u8] = include_bytes!("../fixtures/own-bookmarks.fodt");
pub const SHEET_FODS: &[u8] = include_bytes!("../fixtures/sheet.fods");
pub const TALL_FODS: &[u8] = include_bytes!("../fixtures/tall.fods");
pub const TRACKED_FODT: &[u8] = include_bytes!("../fixtures/tracked.fodt");

/// A flat ODS whose spreadsheet body holds `tables`.
pub fn flat_sheet(tables: &str) -> String {
    format!("{FLAT_SHEET_HEAD}{tables}{FLAT_SHEET_TAIL}")
}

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

/// An OLE compound file holding the two streams an encrypted OOXML file carries in place of its package.
pub fn locked_docx() -> Result<Vec<u8>> {
    let mut file = CompoundFile::create(Cursor::new(Vec::new()))?;
    add_stream(&mut file, ENCRYPTION_INFO_STREAM, &ENCRYPTION_INFO)?;
    add_stream(
        &mut file,
        ENCRYPTED_PACKAGE_STREAM,
        &[0; ENCRYPTED_PACKAGE_LENGTH],
    )?;
    file.flush()?;
    Ok(file.into_inner().into_inner())
}

/// A zipped ODF text whose manifest gives its content encryption data, as a password-protected `.odt`'s does, zipped
/// by the image's own bsdtar, which deflates each entry.
pub async fn locked_odt() -> Result<Vec<u8>> {
    image_output(LOCKED_ODT_SCRIPT, LOCKED_MANIFEST.as_bytes()).await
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

const ENCRYPTED_PACKAGE_LENGTH: usize = 64;
const ENCRYPTED_PACKAGE_STREAM: &str = "/EncryptedPackage";
// Version 4.4, the agile encryption Office writes, with its flags.
const ENCRYPTION_INFO: [u8; 8] = [4, 0, 4, 0, 0x40, 0, 0, 0];
const ENCRYPTION_INFO_STREAM: &str = "/EncryptionInfo";
const FLAT_SHEET_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.spreadsheet">
  <office:body><office:spreadsheet>"#;
const FLAT_SHEET_TAIL: &str = "</office:spreadsheet></office:body></office:document>\n";
const FLAT_TEXT_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
  office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text">
  <office:body><office:text>"#;
const FLAT_TEXT_TAIL: &str = "</office:text></office:body></office:document>\n";
const LOCKED_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">
 <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml" manifest:size="1024">
  <manifest:encryption-data manifest:checksum-type="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#sha256-1k"
    manifest:checksum="AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=">
   <manifest:algorithm manifest:algorithm-name="http://www.w3.org/2001/04/xmlenc#aes256-cbc"
     manifest:initialisation-vector="AAAAAAAAAAAAAAAAAAAAAA=="/>
   <manifest:key-derivation manifest:key-derivation-name="PBKDF2" manifest:key-size="32"
     manifest:iteration-count="100000" manifest:salt="AAAAAAAAAAAAAAAAAAAAAA=="/>
  </manifest:encryption-data>
 </manifest:file-entry>
</manifest:manifest>
"#;
const LOCKED_ODT_SCRIPT: &str = "set -e; mkdir META-INF; cat > META-INF/manifest.xml; \
    printf %s application/vnd.oasis.opendocument.text > mimetype; \
    bsdtar --format zip -cf - mimetype META-INF/manifest.xml";
const PAGE_CONTENT: &str = "BT /F1 24 Tf 72 720 Td (Hello) Tj ET\n";
const SOFFICE_CONVERT: &str =
    "soffice --headless --norestore -env:UserInstallation=file:///scratch/office --convert-to";

fn add_stream(file: &mut CompoundFile<Cursor<Vec<u8>>>, path: &str, bytes: &[u8]) -> Result<()> {
    let mut stream = file.create_stream(path)?;
    stream.write_all(bytes)?;
    Ok(stream.flush()?)
}

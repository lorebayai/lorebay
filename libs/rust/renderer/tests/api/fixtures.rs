use std::fmt::Write;

use anyhow::Result;

pub const LOCKED_PDF: &[u8] = include_bytes!("../fixtures/locked.pdf");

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

const PAGE_CONTENT: &str = "BT /F1 24 Tf 72 720 Td (Hello) Tj ET\n";

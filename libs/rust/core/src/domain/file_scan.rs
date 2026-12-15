use std::str;

use lopdf::{Document, Error, LoadOptions};

use super::AgentFileError;
use crate::text_safety::find_first_secret;

pub enum ScanPath {
    Inline,
    Unscanned,
}

pub enum Verdict {
    CannotScan(Reason),
    Clean,
    Secret(Place),
}

pub enum Place {
    Line(usize),
    Page(usize),
}

pub enum Reason {
    Encrypted,
    NotUtf8,
    TextLayerUnreadable,
}

impl Verdict {
    pub fn refusal(&self, file_name: &str) -> Option<AgentFileError> {
        match self {
            Self::Clean => None,
            Self::Secret(place) => {
                let place = match place {
                    Place::Line(n) => format!("line {n}"),
                    Place::Page(n) => format!("page {n}"),
                };
                Some(AgentFileError::SecretFound {
                    detail: format!(
                        "{file_name} holds a secret on {place}; remove it and store again."
                    ),
                })
            }
            Self::CannotScan(reason) => Some(AgentFileError::ScanUnfinished {
                detail: match reason {
                    Reason::Encrypted => format!(
                        "{file_name} is encrypted, so Lorebay can't check it for secrets; store it unencrypted or record a link."
                    ),
                    Reason::NotUtf8 => format!(
                        "{file_name} isn't valid UTF-8, so Lorebay can't check it for secrets; store it as UTF-8 or record a link."
                    ),
                    Reason::TextLayerUnreadable => format!(
                        "Lorebay couldn't read {file_name}'s text layer to check it for secrets; store it again or record a link."
                    ),
                },
            }),
        }
    }
}

pub fn scan_path(file_name: &str) -> ScanPath {
    match classify_file_kind(file_name) {
        "markdown" | "plain_text" | "csv" | "json" | "code" | "pdf" => ScanPath::Inline,
        _ => ScanPath::Unscanned,
    }
}

/// Extracts and checks raw text; callers run this CPU-bound work on a blocking thread.
pub fn scan(file_name: &str, bytes: &[u8]) -> Verdict {
    if classify_file_kind(file_name) == "pdf" {
        return scan_pdf(bytes);
    }
    if matches!(scan_path(file_name), ScanPath::Unscanned) {
        return Verdict::Clean;
    }
    let Ok(text) = str::from_utf8(bytes) else {
        return Verdict::CannotScan(Reason::NotUtf8);
    };
    find_first_secret(text).map_or(Verdict::Clean, |secret| {
        Verdict::Secret(Place::Line(secret.line))
    })
}

pub fn classify_file_kind(file_name: &str) -> &'static str {
    let base = file_name.rsplit('/').next().unwrap_or(file_name);
    let name = base.to_ascii_lowercase();
    if name == ".env" || name.starts_with(".env.") {
        return "code";
    }
    let extension = base
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "avif"
        | "heic" => "image",
        "svg" => "svg",
        "pdf" => "pdf",
        "md" | "markdown" | "mdx" => "markdown",
        "txt" | "log" => "plain_text",
        "csv" | "tsv" => "csv",
        "json" => "json",
        "doc" | "docx" | "odt" | "fodt" | "rtf" => "document",
        "ppt" | "pptx" | "odp" | "fodp" => "slides",
        "xls" | "xlsx" | "ods" | "fods" => "spreadsheet",
        "mp4" | "mov" | "webm" | "mkv" | "avi" => "video",
        "mp3" | "wav" | "ogg" | "m4a" | "flac" | "aac" => "audio",
        "html" | "htm" => "page",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" => "archive",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "rb" | "php" | "sh" | "bash" | "zsh" | "sql" | "yaml" | "yml" | "toml"
        | "xml" | "css" | "scss" | "env" | "ini" | "cfg" | "conf" | "properties" => "code",
        _ => "other",
    }
}

// Upload scanning must bound inflated object and cross-reference streams before extraction.
const MAX_PDF_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;
// Joined page text stays within a single in-memory scanning budget.
const MAX_PDF_TEXT_BYTES: usize = 16 * 1024 * 1024;
// lopdf rebuilds the page tree per extraction call, so cap that quadratic work.
const MAX_PDF_PAGES: usize = 1024;

fn scan_pdf(bytes: &[u8]) -> Verdict {
    let document = match Document::load_mem_with_options(
        bytes,
        LoadOptions::with_max_decompressed_size(MAX_PDF_DECOMPRESSED_BYTES),
    ) {
        Ok(document) => document,
        Err(Error::Decryption(_)) => return Verdict::CannotScan(Reason::Encrypted),
        Err(_) => return Verdict::CannotScan(Reason::TextLayerUnreadable),
    };
    if document.is_encrypted() {
        return Verdict::CannotScan(Reason::Encrypted);
    }
    let pages = document.get_pages();
    if pages.is_empty() || pages.len() > MAX_PDF_PAGES {
        return Verdict::CannotScan(Reason::TextLayerUnreadable);
    }
    let mut text = String::new();
    let mut page_starts = Vec::new();
    for page in pages.keys() {
        if !page_starts.is_empty() {
            text.push('\n');
        }
        page_starts.push(text.len());
        let Some(remaining) = MAX_PDF_TEXT_BYTES.checked_sub(text.len()) else {
            return Verdict::CannotScan(Reason::TextLayerUnreadable);
        };
        let Ok(page_text) = document.extract_text_with_limit(&[*page], remaining) else {
            return Verdict::CannotScan(Reason::TextLayerUnreadable);
        };
        if page_text.len() > remaining {
            return Verdict::CannotScan(Reason::TextLayerUnreadable);
        }
        text.push_str(&page_text);
    }
    find_first_secret(&text).map_or(Verdict::Clean, |secret| {
        Verdict::Secret(Place::Page(
            page_starts.partition_point(|start| *start <= secret.range.start),
        ))
    })
}

#[cfg(test)]
mod tests {
    use std::iter::repeat_n;

    use lopdf::{Document, Stream, dictionary};

    use super::{classify_file_kind, scan};

    #[test]
    fn scan_attributes_raw_secrets_and_explains_unreadable_text() {
        let budget_pdf = pdf_over_text_budget();
        let cases: &[(&str, &[u8], &str, &str)] = &[
            ("large.pdf", &budget_pdf, "file.scan_unfinished", "text layer"),
            (
                "deploy/.env.production",
                b"password=secret12",
                "file.secret_found",
                "line 1",
            ),
            (
                "broken.pdf",
                b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\nxref\n0 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n38\n%%EOF\n",
                "file.scan_unfinished",
                "text layer",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/first-secret.pdf"),
                "file.secret_found",
                "page 1",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/secret.pdf"),
                "file.secret_found",
                "page 2",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/after-empty.pdf"),
                "file.secret_found",
                "page 2",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/spanning.pdf"),
                "file.secret_found",
                "page 2",
            ),
        ];
        for (name, bytes, code, place) in cases {
            let refusal = scan(name, bytes).refusal(name);
            let error = refusal.unwrap_or_else(|| panic!("{name} was accepted"));
            assert_eq!(error.code(), *code);
            assert!(error.to_string().contains(place), "{error}");
            assert!(!error.to_string().contains("secret12"));
        }
        assert_eq!(classify_file_kind("deploy/.env.production"), "code");
    }

    fn pdf_over_text_budget() -> Vec<u8> {
        let mut document =
            Document::load_mem(include_bytes!("../../tests/fixtures/spanning.pdf")).unwrap();
        let mut content = b"BT /F1 12 Tf (".to_vec();
        content.extend(repeat_n(b'x', 9 * 1024 * 1024));
        content.extend_from_slice(b") Tj ET");
        let mut stream = Stream::new(dictionary! {}, content);
        stream.compress().unwrap();
        let content_id = document.add_object(stream);
        for page_id in document.get_pages().values() {
            document
                .get_dictionary_mut(*page_id)
                .unwrap()
                .set("Contents", content_id);
        }
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }
}

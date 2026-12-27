use std::ops::Range;

use axum::http::header::{self, InvalidHeaderValue};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use lorebay_types::shown_characters;

pub(crate) fn download_headers(
    file_name: &str,
    size: u64,
) -> Result<HeaderMap, InvalidHeaderValue> {
    let disposition = "attachment";
    let file_name = shown_characters(file_name.chars());
    let content_type = content_type(&file_name);
    let file_name = if matches!(file_name.trim(), "" | "." | "..") {
        "_".to_owned()
    } else {
        file_name
    };
    let fallback: String = file_name
        .chars()
        .map(
            |character| {
                if character.is_ascii() { character } else { '_' }
            },
        )
        .collect();
    let fallback = fallback.replace('\\', "\\\\").replace('"', "\\\"");
    let disposition = format!(
        "{disposition}; filename=\"{fallback}\"; filename*=UTF-8''{}",
        encode_file_name(&file_name)
    );
    Ok(HeaderMap::from_iter([
        (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
        (header::CONTENT_LENGTH, HeaderValue::from(size)),
        (
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&disposition)?,
        ),
    ]))
}

/// Adds what says ranges are taken and which `range` of `size` bytes is sent, and gives the answer's status.
pub(crate) fn range_headers(
    headers: &mut HeaderMap,
    range: Option<&Range<u64>>,
    size: u64,
) -> Result<StatusCode, InvalidHeaderValue> {
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let Some(range) = range else {
        return Ok(StatusCode::OK);
    };
    let sent = format!("bytes {}-{}/{size}", range.start, range.end - 1);
    headers.insert(header::CONTENT_RANGE, HeaderValue::from_str(&sent)?);
    Ok(StatusCode::PARTIAL_CONTENT)
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn encode_file_name(file_name: &str) -> String {
    let mut encoded = String::new();
    for byte in file_name.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    encoded
}

fn content_type(file_name: &str) -> &'static str {
    match file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("gif") => "image/gif",
        Some("jpeg" | "jpg") => "image/jpeg",
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_headers_strip_hidden_characters_and_dots() {
        let headers = download_headers("report.pdf\u{202e}\u{200b}txt", 5).unwrap();
        assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
        let want = "attachment; filename=\"report.pdftxt\"; filename*=UTF-8''report.pdftxt";
        assert_eq!(headers[header::CONTENT_DISPOSITION], want);
        for raw in ["", ".", "..", "\u{200b}..\u{202e}"] {
            let headers = download_headers(raw, 5).unwrap();
            assert_eq!(
                headers[header::CONTENT_DISPOSITION],
                "attachment; filename=\"_\"; filename*=UTF-8''_"
            );
        }
    }
}

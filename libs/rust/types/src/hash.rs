use aws_lc_rs::digest::{SHA256, digest};

/// Returns the lowercase hexadecimal SHA-256 of the string's UTF-8 bytes.
pub fn sha256_hex(value: &str) -> String {
    digest(&SHA256, value.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

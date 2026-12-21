/// Parses the decimal selector of a stored file version.
pub fn parse_file_version(text: &str) -> Option<i64> {
    let (b'1'..=b'9', digits) = text.as_bytes().split_first()? else {
        return None;
    };
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    text.parse().ok()
}

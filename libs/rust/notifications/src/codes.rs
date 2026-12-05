/// Normalizes 4–8 Crockford base32 characters to a lowercase `up_` code.
/// Accepts surrounding whitespace, an optional prefix, and the aliases `o`, `i` and `l`.
/// Inbox operations must validate their stricter input grammar before normalization.
pub fn parse_update_code(input: &str) -> Option<String> {
    let input = input.trim().as_bytes();
    let code = match input.split_at_checked(CODE_PREFIX.len()) {
        Some((prefix, suffix)) if prefix.eq_ignore_ascii_case(CODE_PREFIX.as_bytes()) => suffix,
        _ => input,
    };
    if !(4..=8).contains(&code.len()) {
        return None;
    }

    let mut canonical = String::with_capacity(CODE_PREFIX.len() + code.len());
    canonical.push_str(CODE_PREFIX);
    for byte in code {
        let normalized = match byte.to_ascii_lowercase() {
            b'o' => b'0',
            b'i' | b'l' => b'1',
            byte if CODE_ALPHABET.contains(&byte) => byte,
            _ => return None,
        };
        canonical.push(char::from(normalized));
    }
    Some(canonical)
}

pub(super) const CODE_ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
pub(super) const CODE_PREFIX: &str = "up_";

#[cfg(test)]
mod tests {
    use super::parse_update_code;

    #[test]
    fn parse_update_code_normalizes_valid_codes() {
        let cases = [
            ("UP_7K2M", Some("up_7k2m")),
            ("7k2m", Some("up_7k2m")),
            ("up_oil1", Some("up_0111")),
            ("up_7k2", None),
            ("up_7k2m9x4q1", None),
            ("up_7k2u", None),
            (" up_7k2m ", Some("up_7k2m")),
            ("up_7k2m9x4q", Some("up_7k2m9x4q")),
            ("up_7k-m", None),
            ("up_7k🦀", None),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_update_code(input).as_deref(), expected);
        }
    }
}

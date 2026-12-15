use std::cmp::Reverse;
use std::iter::from_fn;
use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Regex};

#[derive(Clone, Debug)]
pub struct SecretMatch {
    /// UTF-8 byte offsets of the secret value, excluding any surrounding assignment.
    pub range: Range<usize>,
    /// One-based line number of the secret's first byte.
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TextSanitizer {
    removals: Vec<(String, usize)>,
}

impl TextSanitizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clean(&mut self, text: &mut String, location: &str) {
        if find_first_secret(text).is_none() {
            return;
        }
        let original = text.as_str();
        let mut ranges: Vec<_> = rules()
            .flat_map(|(matcher, span)| secret_ranges(matcher, original, span))
            .collect();
        ranges.sort_unstable_by_key(|(range, origin)| (range.start, *origin, Reverse(range.end)));
        ranges.dedup_by(|(next, _), (previous, _)| {
            if next.start < previous.end {
                previous.end = previous.end.max(next.end);
                true
            } else {
                false
            }
        });
        if ranges.is_empty() {
            return;
        }
        let count = ranges.len();
        let mut cleaned = String::with_capacity(text.len());
        let mut start = 0;
        for (range, _) in ranges {
            cleaned.push_str(&text[start..range.start]);
            cleaned.push_str(PLACEHOLDER);
            start = range.end;
        }
        cleaned.push_str(&text[start..]);
        *text = cleaned;
        if let Some((_, total)) = self.removals.iter_mut().find(|(name, _)| name == location) {
            *total += count;
        } else {
            self.removals.push((location.to_owned(), count));
        }
    }

    pub fn clean_optional(&mut self, text: &mut Option<String>, location: &str) {
        if let Some(text) = text {
            self.clean(text, location);
        }
    }

    pub fn into_removals(self) -> Vec<String> {
        self.removals
            .into_iter()
            .map(|(location, count)| {
                let (noun, pronoun) = if count == 1 {
                    ("secret", "it")
                } else {
                    ("secrets", "them")
                };
                format!("{count} {noun} removed from {location}; rotate {pronoun}.")
            })
            .collect()
    }
}

/// Stops at the first secret; never returns the secret's text.
pub fn find_first_secret(text: &str) -> Option<SecretMatch> {
    let (range, _) = rules()
        .filter_map(|(matcher, span)| secret_ranges(matcher, text, span).next())
        .min_by_key(|(range, origin)| (range.start, *origin, Reverse(range.end)))?;
    let line = text[..range.start]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
        + 1;
    Some(SecretMatch { range, line })
}

const PLACEHOLDER: &str = "[secret removed by Lorebay]";
const RULES: &[(&str, &str, Span)] = &[
    ("aws", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", Span::Whole),
    ("sk", r"\bsk-[A-Za-z0-9_-]{16,}", Span::Whole),
    (
        "stripe",
        r"\b(?:(?:sk|rk)_(?:live|test)_|whsec_)[A-Za-z0-9]{16,}\b",
        Span::Whole,
    ),
    ("github", r"\bgh[pousr]_[A-Za-z0-9_]{20,}\b", Span::Whole),
    (
        "github_pat",
        r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
        Span::Whole,
    ),
    ("gitlab", r"\bglpat-[A-Za-z0-9_-]{20,}", Span::Whole),
    ("slack", r"\bxox[baprs]-[A-Za-z0-9-]{10,}", Span::Whole),
    ("google", r"\bAIza[0-9A-Za-z_-]{35}", Span::Whole),
    ("npm", r"\bnpm_[A-Za-z0-9]{36}\b", Span::Whole),
    ("pypi", r"\bpypi-[A-Za-z0-9_-]{16,}", Span::Whole),
    ("hugging_face", r"\bhf_[A-Za-z0-9]{30,}\b", Span::Whole),
    (
        "sendgrid",
        r"\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}",
        Span::Whole,
    ),
    (
        "bearer",
        r"(?i:\bBearer)[ \t]+(?P<value>[A-Za-z0-9._~+/=-]{16,})",
        Span::Value,
    ),
    (
        "jwt",
        r"\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+",
        Span::Whole,
    ),
    (
        "pem",
        r"-----BEGIN (?P<label>[A-Z0-9 ]*PRIVATE KEY)-----",
        Span::Block,
    ),
    (
        "pgp",
        r"-----BEGIN (?P<label>PGP PRIVATE KEY BLOCK)-----",
        Span::Block,
    ),
    (
        "password",
        r#"(?i:\b(?:[a-z_][a-z0-9_]*(?:password|passwd|passphrase|pwd)|password|passwd|passphrase|pwd))['"]?\s*[=:]\s*(?P<value>"(?:[^"\\\r\n]|\\[^\r\n])*"|'(?:[^'\\\r\n]|\\[^\r\n])*'|\[secret removed by Lorebay\]|<[^>\r\n]*>|[^\s,;'"}]+)"#,
        Span::Password,
    ),
    (
        "userinfo",
        r"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s/:@?#]+:(?P<value>[^\s/@?#]+)@",
        Span::Value,
    ),
];
static MATCHERS: LazyLock<Result<Vec<Regex>, regex::Error>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|(_, pattern, _)| Regex::new(pattern))
        .collect()
});

#[derive(Clone, Copy)]
enum Span {
    Block,
    Password,
    Value,
    Whole,
}

fn rules() -> impl Iterator<Item = (&'static Regex, Span)> {
    MATCHERS
        .as_ref()
        .ok()
        .into_iter()
        .flatten()
        .zip(RULES)
        .map(|(matcher, (_, _, span))| (matcher, *span))
}

fn secret_ranges<'a>(
    matcher: &'a Regex,
    text: &'a str,
    span: Span,
) -> impl Iterator<Item = (Range<usize>, usize)> + 'a {
    let mut cursor = 0;
    from_fn(move || {
        loop {
            let found = matcher.captures_at(text, cursor)?;
            let range = secret_range(text, &found, span);
            cursor = range
                .as_ref()
                .map_or(found.get(0)?.end(), |range| range.end);
            if let Some(range) = range {
                return Some((range, found.get(0)?.start()));
            }
        }
    })
}

fn secret_range(text: &str, found: &Captures<'_>, span: Span) -> Option<Range<usize>> {
    let matched = found.get(0)?;
    if matches!(span, Span::Block) {
        let closing = format!("-----END {}-----", found.name("label")?.as_str());
        let tail = &text[matched.end()..];
        let window = tail.find("-----BEGIN ").map_or(tail, |pos| &tail[..pos]);
        let end = window.find(&closing).map_or_else(
            || {
                let lf = window.find("\n\n").unwrap_or(window.len());
                window[..lf].find("\r\n\r\n").unwrap_or(lf)
            },
            |start| start + closing.len(),
        );
        return Some(matched.start()..matched.end() + end);
    }
    let value = if matches!(span, Span::Whole) {
        matched
    } else {
        found.name("value")?
    };
    let mut range = value.range();
    let value = value.as_str();
    if matches!(span, Span::Password) && (value.starts_with('"') || value.starts_with('\'')) {
        range.start += 1;
        range.end -= 1;
    }
    let value = &text[range.clone()];
    if value == PLACEHOLDER
        || placeholder(value)
        || (matches!(span, Span::Password) && value.chars().count() < 6)
    {
        return None;
    }
    Some(range)
}

fn placeholder(value: &str) -> bool {
    value.starts_with('$')
        || (value.starts_with('<') && value.ends_with('>'))
        || ["redacted", "true", "false", "null"]
            .iter()
            .any(|word| value.eq_ignore_ascii_case(word))
        || (!value.is_empty()
            && (value.bytes().all(|b| b == b'*')
                || value.bytes().all(|b| b.eq_ignore_ascii_case(&b'x'))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OVERLAPPING_CREDENTIALS: &[&str] = &[
        "\u{754c}\nBearer sk-",
        "1234567890abcdefghijkl postgres://db_password:secret12@db/test",
    ];

    const BLOCK_CASES: &[(&[&str], usize)] = &[
        (&["-----BEGIN ", "PRIVATE KEY-----\nmaterial"], 1),
        (&["-----BEGIN ", "PGP PRIVATE KEY BLOCK-----\nmaterial"], 1),
        (
            &["-----BEGIN ", "PRIVATE KEY-----\nmaterial\n\npublic tail"],
            1,
        ),
        (
            &[
                "-----BEGIN ",
                "PRIVATE KEY-----\r\nmaterial\r\n\r\npublic tail",
            ],
            1,
        ),
        (
            &[
                "-----BEGIN ",
                "PRIVATE KEY-----\ntruncated-body\n\n",
                "Public documentation that must stay.\n\n",
                "-----BEGIN ",
                "PRIVATE KEY-----\nsecond-body\n",
                "-----END PRIVATE KEY-----",
            ],
            2,
        ),
    ];

    const CASES: &[(&str, &[&str], &str, &str)] = &[
        (
            "aws",
            &["AKIA", "0123456789ABCDEF"],
            PLACEHOLDER,
            "AKIA0123456789ABCDE",
        ),
        (
            "sk",
            &["sk-", "proj-0123456789abcdefgh"],
            PLACEHOLDER,
            "sk-short",
        ),
        (
            "stripe",
            &["sk_live_", "0123456789abcdef"],
            PLACEHOLDER,
            "sk_live_short",
        ),
        (
            "github",
            &["ghp_", "0123456789abcdefghij"],
            PLACEHOLDER,
            "ghp_short",
        ),
        (
            "github_pat",
            &["github_pat_", "0123456789abcdefghijkl"],
            PLACEHOLDER,
            "github_pat_short",
        ),
        (
            "gitlab",
            &["glpat-", "0123456789abcdefghij"],
            PLACEHOLDER,
            "glpat-short",
        ),
        ("slack", &["xoxb-", "0123456789"], PLACEHOLDER, "xoxb-short"),
        (
            "google",
            &["AIza", "0123456789abcdefghijklmnopqrstuvwx-"],
            PLACEHOLDER,
            "AIza0123456789",
        ),
        (
            "npm",
            &["npm_", "0123456789abcdefghijklmnopqrstuvwxyz"],
            PLACEHOLDER,
            "npm_short",
        ),
        (
            "pypi",
            &["pypi-", "0123456789abcdef"],
            PLACEHOLDER,
            "pypi-short",
        ),
        (
            "hugging_face",
            &["hf_", "0123456789abcdefghijklmnopqrst"],
            PLACEHOLDER,
            "hf_short",
        ),
        (
            "sendgrid",
            &[
                "SG.",
                "0123456789abcdefghijkl.0123456789abcdefghijklmnopqrstuvwxyzABCDEF-",
            ],
            PLACEHOLDER,
            "SG.short.short",
        ),
        (
            "bearer",
            &["bEaReR ", "abcdefghijklmnop"],
            "bEaReR [secret removed by Lorebay]",
            "Bearer short",
        ),
        (
            "jwt",
            &["eyJ", "hbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.signature"],
            PLACEHOLDER,
            "eyJhbGciOiJIUzI1NiJ9.payload",
        ),
        (
            "pem",
            &[
                "-----BEGIN ",
                "RSA PRIVATE KEY-----\nmaterial\n-----END RSA PRIVATE KEY-----",
            ],
            PLACEHOLDER,
            "-----BEGIN PUBLIC KEY-----\npublic\n-----END PUBLIC KEY-----",
        ),
        (
            "pgp",
            &[
                "-----BEGIN ",
                "PGP PRIVATE KEY BLOCK-----\nVersion: example\n\nmaterial\n-----END PGP PRIVATE KEY BLOCK-----",
            ],
            PLACEHOLDER,
            "-----BEGIN PGP PUBLIC KEY BLOCK-----",
        ),
        (
            "password",
            &["\"db_password\":\n  \"secret12\""],
            "\"db_password\":\n  \"[secret removed by Lorebay]\"",
            "password=short",
        ),
        (
            "password",
            &[
                "password=-----BEGIN ",
                "PRIVATE KEY-----\nmaterial\n-----END PRIVATE KEY-----\npublic tail",
            ],
            "password=[secret removed by Lorebay]\npublic tail",
            "password=short",
        ),
        (
            "password escaped double quote, short prefix",
            &[r#""password": "ab\"cdefgh""#],
            r#""password": "[secret removed by Lorebay]""#,
            r#""password": "ab\"c""#,
        ),
        (
            "password escaped double quote, long prefix",
            &[r#""password": "abcdef\"gh""#],
            r#""password": "[secret removed by Lorebay]""#,
            r#""password": "ab\"c""#,
        ),
        (
            "password escaped single quote",
            &[r"password='ab\'cdefgh'"],
            "password='[secret removed by Lorebay]'",
            r"password='ab\'c'",
        ),
        (
            "password escaped backslash",
            &[r#"password="abcdef\\" public tail"#],
            r#"password="[secret removed by Lorebay]" public tail"#,
            r#"password="ab\\" public tail"#,
        ),
        (
            "userinfo",
            &["postgres://alice:secret12@db/test?sslmode=require"],
            "postgres://alice:[secret removed by Lorebay]@db/test?sslmode=require",
            "postgres://alice@db/test",
        ),
    ];

    const CLEAN_CASES: &[&str] = &[
        "password=[secret removed by Lorebay]",
        "password=\"[secret removed by Lorebay]\"",
        "password=$PASSWORD",
        "password=${PASSWORD}",
        "password=<your password>",
        "password=REDACTED",
        "password=true",
        "password=false",
        "password=null",
        "password=********",
        "password=xxxxxxxx",
        "password=XXXXXXXX",
        "https://api.example.com:8443?email=alice@example.com",
        "http://localhost:3000#user@host",
    ];

    #[test]
    fn clean_replaces_known_secrets_and_keeps_placeholders() {
        assert_eq!(MATCHERS.as_ref().unwrap().len(), RULES.len());
        for (rule, ..) in RULES {
            assert!(CASES.iter().any(|(case, ..)| case == rule), "{rule}");
        }
        for (name, input, expected, clean) in CASES {
            let mut sanitizer = TextSanitizer::new();
            let mut text = input.join("");
            sanitizer.clean(&mut text, "T-1's checkpoint");
            assert_eq!(text, *expected, "{name}");
            assert_eq!(
                sanitizer.into_removals(),
                ["1 secret removed from T-1's checkpoint; rotate it."]
            );
            assert!(find_first_secret(clean).is_none(), "{name}");
            assert!(find_first_secret(&text).is_none(), "{name}");
        }
        for &(input, count) in BLOCK_CASES {
            let input = input.join("");
            let mut text = input.clone();
            let mut sanitizer = TextSanitizer::new();
            sanitizer.clean(&mut text, "key");
            assert!(text.starts_with(PLACEHOLDER));
            assert_eq!(text.contains("public tail"), input.contains("public tail"));
            assert_eq!(
                text.contains("Public documentation that must stay."),
                count == 2
            );
            assert_eq!(
                sanitizer.into_removals(),
                [if count == 1 {
                    "1 secret removed from key; rotate it."
                } else {
                    "2 secrets removed from key; rotate them."
                }]
            );
            assert!(find_first_secret(&text).is_none());
        }
        for input in CLEAN_CASES {
            assert!(find_first_secret(input).is_none(), "{input}");
        }
        assert!(find_first_secret("password=\"[secret removed by Lorebay] secret12\"").is_some());
        let mut text = OVERLAPPING_CREDENTIALS.join("");
        let first = find_first_secret(&text).unwrap();
        assert_eq!(first.range, 11..36);
        assert_eq!(first.line, 2);
        let mut sanitizer = TextSanitizer::new();
        sanitizer.clean(&mut text, "record");
        let mut second = Some("password=secret34".to_owned());
        sanitizer.clean_optional(&mut second, "record");
        assert_eq!(
            text,
            "\u{754c}\nBearer [secret removed by Lorebay] postgres://db_password:[secret removed by Lorebay]"
        );
        assert_eq!(
            sanitizer.into_removals(),
            ["3 secrets removed from record; rotate them."]
        );
        assert!(find_first_secret(&text).is_none());
        assert!(find_first_secret(second.as_ref().unwrap()).is_none());
    }
}

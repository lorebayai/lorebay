use std::cmp::Reverse;
use std::iter::from_fn;
use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use typed_builder::TypedBuilder;

use lorebay_types::{HiddenTextKind, hidden_chars, html_comment_length};

#[derive(Clone, Debug)]
pub struct SecretMatch {
    /// UTF-8 byte offsets of the secret value, excluding any surrounding assignment.
    pub range: Range<usize>,
    /// One-based line number of the secret's first byte.
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TextSanitizer {
    removals: Vec<(String, RemovalCounts)>,
}

impl TextSanitizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clean(&mut self, text: &mut String, location: &str) {
        let mut counts = RemovalCounts::default();
        strip_hidden_chars(text, &mut counts);
        strip_html_comments(text, &mut counts);
        let replaced = replace_secrets(text);
        counts.secrets += replaced;
        if replaced > 0 {
            strip_hidden_chars(text, &mut counts);
        }
        if counts.secrets == 0 && !counts.has_hidden() {
            return;
        }
        if let Some((_, total)) = self.removals.iter_mut().find(|(name, _)| name == location) {
            total.secrets += counts.secrets;
            total.bidi += counts.bidi;
            total.zero_width += counts.zero_width;
            total.html_comments += counts.html_comments;
        } else {
            self.removals.push((location.to_owned(), counts));
        }
    }

    pub fn clean_optional(&mut self, text: &mut Option<String>, location: &str) {
        if let Some(text) = text {
            self.clean(text, location);
        }
    }

    pub fn into_removals(self) -> Vec<String> {
        let mut removals = Vec::new();
        for (location, counts) in self.removals {
            if counts.secrets > 0 {
                let count = counts.secrets;
                let (noun, pronoun) = if count == 1 {
                    ("secret", "it")
                } else {
                    ("secrets", "them")
                };
                removals.push(format!(
                    "{count} {noun} removed from {location}; rotate {pronoun}."
                ));
            }
            if counts.has_hidden() {
                removals.push(format!(
                    "Hidden text removed from {location}: {}.",
                    counts.hidden_sentence()
                ));
            }
        }
        removals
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

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RemovalCounts {
    secrets: usize,
    bidi: usize,
    zero_width: usize,
    html_comments: usize,
}

impl RemovalCounts {
    fn has_hidden(&self) -> bool {
        self.bidi + self.zero_width + self.html_comments > 0
    }

    fn hidden_sentence(&self) -> String {
        [
            (self.bidi, "bidirectional control"),
            (self.zero_width, "zero-width character"),
            (self.html_comments, "HTML comment"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, noun)| format!("{count} {noun}{}", if count == 1 { "" } else { "s" }))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

fn replace_secrets(text: &mut String) -> usize {
    let ranges = merged_secret_ranges(text);
    if ranges.is_empty() {
        return 0;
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
    count
}

fn merged_secret_ranges(text: &str) -> Vec<(Range<usize>, usize)> {
    if find_first_secret(text).is_none() {
        return Vec::new();
    }
    let mut ranges: Vec<_> = rules()
        .flat_map(|(matcher, span)| secret_ranges(matcher, text, span))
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
    ranges
}

fn strip_hidden_chars(text: &mut String, counts: &mut RemovalCounts) {
    let mut ranges = hidden_chars(text).peekable();
    if ranges.peek().is_none() {
        return;
    }
    let mut cleaned = String::with_capacity(text.len());
    let mut start = 0;
    for (range, kind) in ranges {
        cleaned.push_str(&text[start..range.start]);
        start = range.end;
        match kind {
            HiddenTextKind::BidiControl => counts.bidi += 1,
            HiddenTextKind::ZeroWidth => counts.zero_width += 1,
        }
    }
    cleaned.push_str(&text[start..]);
    *text = cleaned;
}

fn strip_html_comments(text: &mut String, counts: &mut RemovalCounts) {
    if !text.contains(COMMENT_OPEN) {
        return;
    }
    let mut cleaned = String::with_capacity(text.len());
    let mut remaining = text.as_str();
    while !remaining.is_empty() {
        if let Some((left, right)) = COMMENT_SPLIT_OPENERS
            .iter()
            .find(|(left, right)| cleaned.ends_with(left) && remaining.starts_with(right))
        {
            cleaned.truncate(cleaned.len() - left.len());
            remaining = &remaining[right.len()..];
        } else if let Some(open) = remaining.find(COMMENT_OPEN) {
            cleaned.push_str(&remaining[..open]);
            remaining = &remaining[open + COMMENT_OPEN.len()..];
        } else {
            cleaned.push_str(remaining);
            break;
        }
        let length = html_comment_length(remaining);
        let body = &remaining[..length];
        counts.secrets += merged_secret_ranges(body.trim_end_matches(['-', '!', '>'])).len();
        remaining = &remaining[length..];
        counts.html_comments += 1;
    }
    *text = cleaned;
}

const COMMENT_OPEN: &str = "<!--";
const COMMENT_SPLIT_OPENERS: [(&str, &str); 3] = [("<!-", "-"), ("<!", "--"), ("<", "!--")];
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
        (
            "password containing comment closer",
            &["password=secret12-->tail99"],
            "password=[secret removed by Lorebay]",
            "password=short",
        ),
        (
            "password with short prefix before comment closer",
            &["password=ab-->secret123456"],
            "password=[secret removed by Lorebay]",
            "password=short",
        ),
        (
            "pgp header containing comment closer",
            &[
                "-----BEGIN ",
                "PGP PRIVATE KEY BLOCK-----\nComment: team --> prod\n\nmaterial\n-----END PGP PRIVATE KEY BLOCK-----",
            ],
            PLACEHOLDER,
            "-----BEGIN PGP PUBLIC KEY BLOCK-----",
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

    const HIDDEN_CASES: &[(&[&str], &str, &[&str])] = &[
        (
            &["sk-proj-1234567890abcdefghijkl\u{200D}mn"],
            "[secret removed by Lorebay]mn",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 zero-width character.",
            ],
        ),
        (
            &["<!-- Bearer 12345678901234-->"],
            "",
            &["Hidden text removed from record: 1 HTML comment."],
        ),
        (
            &["<!-- password=abc-->"],
            "",
            &["Hidden text removed from record: 1 HTML comment."],
        ),
        (
            &["<!-- password=example123-->public"],
            "public",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["<!-- password=example123--!>public"],
            "public",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["<!-- Bearer 12345678901234567890 -->"],
            "",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["<!-- password=example123; Bearer 12345678901234567890 -->"],
            "",
            &[
                "2 secrets removed from record; rotate them.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["password=secret12<!--x-->tail99"],
            "password=[secret removed by Lorebay]",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["postgres://alice:secret12<!--x-->tail99@db/test"],
            "postgres://alice:[secret removed by Lorebay]@db/test",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &[
                "-----BEGIN ",
                "PGP PRIVATE KEY BLOCK-----\nComment: a <!-- b --> c\n\nmaterial\n-----END PGP PRIVATE KEY BLOCK-----",
            ],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["sk-proj-123456<!--x-->7890abcdefghijkl"],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["a<!-- x -->b"],
            "ab",
            &["Hidden text removed from record: 1 HTML comment."],
        ),
        (
            &["<!-<!--x-->- y -->"],
            "",
            &["Hidden text removed from record: 2 HTML comments."],
        ),
        (
            &["<!\u{200B}-- x -->"],
            "",
            &["Hidden text removed from record: 1 zero-width character, 1 HTML comment."],
        ),
        (
            &["Note <!-- sk-", "proj-1234567890abcdefghijkl -->"],
            "Note ",
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 HTML comment.",
            ],
        ),
        (
            &["sk-\u{200B}", "proj-1234567890abcdefghijkl"],
            PLACEHOLDER,
            &[
                "1 secret removed from record; rotate it.",
                "Hidden text removed from record: 1 zero-width character.",
            ],
        ),
        (
            &["<!-- \u{200B} -->"],
            "",
            &["Hidden text removed from record: 1 zero-width character, 1 HTML comment."],
        ),
        (
            &["a\u{202E}b"],
            "ab",
            &["Hidden text removed from record: 1 bidirectional control."],
        ),
        (
            &["a\u{202E}\u{202C}\u{200B}\u{2060}<!-- x --><!-- y -->b"],
            "ab",
            &[
                "Hidden text removed from record: 2 bidirectional controls, 2 zero-width characters, 2 HTML comments.",
            ],
        ),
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

    #[test]
    fn clean_strips_hidden_text_and_reports_counts() {
        let actual: Vec<_> = HIDDEN_CASES
            .iter()
            .map(|(input, _, _)| {
                let mut text = input.join("");
                let mut sanitizer = TextSanitizer::new();
                sanitizer.clean(&mut text, "record");
                let mut second = TextSanitizer::new();
                let mut repeated = text.clone();
                second.clean(&mut repeated, "record");
                assert!(second.into_removals().is_empty());
                assert_eq!(repeated, text);
                (text, sanitizer.into_removals())
            })
            .collect();
        let expected: Vec<_> = HIDDEN_CASES
            .iter()
            .map(|(_, text, notices)| {
                (
                    text.to_string(),
                    notices.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn clean_strips_repeated_comments_and_reports_counts() {
        let cases = [
            ("password=123456<!--", 2, 1),
            ("<!---->password=123456", 1, 50_000),
        ];
        let actual: Vec<_> = cases
            .iter()
            .map(|(input, _, _)| {
                let mut text = input.repeat(50_000);
                let mut sanitizer = TextSanitizer::new();
                sanitizer.clean(&mut text, "record");
                (text, sanitizer.into_removals())
            })
            .collect();
        let expected: Vec<_> = cases
            .iter()
            .map(|(_, secrets, comments)| {
                (
                    format!("password={PLACEHOLDER}"),
                    vec![
                        if *secrets == 1 {
                            "1 secret removed from record; rotate it.".to_owned()
                        } else {
                            "2 secrets removed from record; rotate them.".to_owned()
                        },
                        format!(
                            "Hidden text removed from record: {comments} HTML comment{}.",
                            if *comments == 1 { "" } else { "s" }
                        ),
                    ],
                )
            })
            .collect();
        assert_eq!(actual, expected);
    }
}

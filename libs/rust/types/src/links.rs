use percent_encoding::percent_decode_str;
use typed_builder::TypedBuilder;
use url::{Host, Url};

/// Short-link path letters reserved across all link kinds.
const SHORT_LINK_KINDS: [&str; 9] = ["c", "f", "g", "k", "n", "r", "s", "t", "u"];
/// Space section path segments recognized on a space address.
pub const SPACE_LINK_SECTIONS: [&str; 7] = [
    "feed",
    "files",
    "goals",
    "knowledge",
    "members",
    "settings",
    "tasks",
];

/// A parsed Lorebay link relative to a server's web base.
#[derive(Clone, Debug)]
pub enum ParsedLink {
    Address(ParsedAddress),
    Short(ParsedShortLink),
}

/// A parsed canonical web address under a server's web base.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ParsedAddress {
    pub segments: Vec<String>,
    pub query: Vec<(String, String)>,
}

/// A parsed `/<kind>/<token>` short link under a server's web base.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ParsedShortLink {
    pub kind: String,
    pub token: String,
    pub query: Vec<(String, String)>,
}

/// Error returned when a link candidate is syntactically invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("invalid link")]
pub struct InvalidLink;

/// Parses a link candidate with an `http` or `https` scheme, or a host without one.
/// Returns `Ok(None)` when `input` has no host or scheme (such as a `#key` reference).
pub fn parse_link_url(input: &str) -> Result<Option<Url>, InvalidLink> {
    let head = input.split(['/', '?', '#']).next().unwrap_or_default();
    let text = if input.contains(SCHEME_SEPARATOR) {
        input.to_owned()
    } else if head.contains(['.', ':'])
        || head.starts_with('[')
        || head.eq_ignore_ascii_case(LOCALHOST)
    {
        format!("https://{input}")
    } else {
        return Ok(None);
    };
    let url = Url::parse(&text).map_err(|_| InvalidLink)?;
    let named = match url.host() {
        Some(Host::Domain(domain)) => valid_domain(domain),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => true,
        None => false,
    };
    if !named
        || !matches!(url.scheme(), "http" | "https")
        || raw_authority(input).contains('@')
        || url.fragment().is_some()
    {
        return Err(InvalidLink);
    }
    Ok(Some(url))
}

/// Resolves a link printed with or without a scheme against `web`'s scheme, host, port and path prefix.
pub fn parse_link_on_server(raw: &str, url: &Url, web: &Url) -> Option<ParsedLink> {
    let url = if raw.contains(SCHEME_SEPARATOR) {
        url.clone()
    } else {
        // A link printed without a scheme takes the web base's, so `:80` and `:443` read as its defaults.
        Url::parse(&format!("{}://{raw}", web.scheme())).ok()?
    };
    if (url.host_str(), url.port()) != (web.host_str(), web.port()) {
        return None;
    }
    let mut parts: Vec<&str> = url.path_segments()?.collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    let base: Vec<&str> = web
        .path_segments()
        .map(|segments| segments.filter(|segment| !segment.is_empty()).collect())
        .unwrap_or_default();
    let rest = parts.strip_prefix(base.as_slice())?;
    let segments = rest
        .iter()
        .map(|part| decode_link_segment(part))
        .collect::<Option<Vec<_>>>()?;
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    Some(match segments.as_slice() {
        // Every one- and two-letter word is a reserved slug, so `/<kind>/<token>` never names a namespace.
        [kind, token] if SHORT_LINK_KINDS.contains(&kind.as_str()) => ParsedLink::Short(
            ParsedShortLink::builder()
                .kind(kind.clone())
                .token(token.clone())
                .query(query)
                .build(),
        ),
        _ => ParsedLink::Address(
            ParsedAddress::builder()
                .segments(segments)
                .query(query)
                .build(),
        ),
    })
}

/// Builds a web address with each segment percent-encoded under `base`.
pub fn encoded_record_url(base: &str, prefix: &[&str], path: &[&str]) -> Option<String> {
    let mut url = Url::parse(base).ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(prefix.iter().copied())
        .extend(path.iter().copied());
    Some(url.into())
}

/// Returns `LETTER-<number>` when `text` matches a positive key for `letter`, case-insensitively.
pub fn canonical_link_key(text: &str, letter: char) -> Option<String> {
    let (prefix, number) = text.split_once('-')?;
    let matches = prefix.len() == 1 && prefix.eq_ignore_ascii_case(&letter.to_string());
    positive_link_number(number)
        .filter(|_| matches)
        .map(|number| format!("{letter}-{number}"))
}

/// Parses a positive integer without leading zeros.
pub fn positive_link_number(text: &str) -> Option<i64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits || text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

/// Percent-decodes one path segment and rejects empty, `.`, `..`, `/` or NUL.
fn decode_link_segment(part: &str) -> Option<String> {
    let text = percent_decode_str(part).decode_utf8().ok()?;
    if matches!(text.as_ref(), "" | "." | "..") || text.contains(['/', '\0']) {
        return None;
    }
    Some(text.into_owned())
}

/// Returns the authority slice of `input` before `/`, `?` or `#`.
fn raw_authority(input: &str) -> &str {
    let rest = input
        .split_once(SCHEME_SEPARATOR)
        .map_or(input, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

const LOCALHOST: &str = "localhost";
const SCHEME_SEPARATOR: &str = "://";

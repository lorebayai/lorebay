use percent_encoding::percent_decode_str;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::constants::{CLI_LOGIN_REQUIRED, CLI_USAGE};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::login_address;

#[derive(Clone, Debug)]
pub(crate) enum Given<'a> {
    Link { raw: &'a str, url: Url },
    Reference(&'a str),
}

#[derive(Clone, Debug)]
pub(crate) enum Link {
    Address(Address),
    Short(ShortLink),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Address {
    pub segments: Vec<String>,
    pub query: Vec<(String, String)>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ShortLink {
    pub kind: String,
    pub token: String,
    pub query: Vec<(String, String)>,
}

/// Reads the argument as a link when it has a scheme or starts with a host, otherwise as a reference.
pub(crate) fn given(input: &str) -> Result<Given<'_>> {
    let head = input.split(['/', '?', '#']).next().unwrap_or_default();
    let text = if input.contains(SCHEME_SEPARATOR) {
        input.to_owned()
    } else if head.contains(['.', ':'])
        || head.starts_with('[')
        || head.eq_ignore_ascii_case(LOCALHOST)
    {
        format!("https://{input}")
    } else {
        return Ok(Given::Reference(input));
    };
    let url = Url::parse(&text).map_err(|_| not_a_link(input))?;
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
        return Err(not_a_link(input));
    }
    Ok(Given::Link { raw: input, url })
}

/// Checks a link against the current web base and returns its API base and parsed route.
pub(crate) fn on_server(
    store: &Store,
    raw: &str,
    url: &Url,
    expected_api: Option<&str>,
) -> Result<(String, Link)> {
    let (api, web) = current_bases(store)?;
    if expected_api.is_some_and(|expected| api != expected) {
        return Err(Failure::login_required());
    }
    let url = if raw.contains(SCHEME_SEPARATOR) {
        url.clone()
    } else {
        // A link printed without a scheme takes the web base's, so `:80` and `:443` read as its defaults.
        Url::parse(&format!("{}://{raw}", web.scheme())).map_err(|_| not_a_link(raw))?
    };
    if (url.host_str(), url.port()) != (web.host_str(), web.port()) {
        let host = authority(&url);
        let detail = if store.agent.is_some() {
            format!(
                "This link is for {host}, and this CLI is signed in to {}.",
                authority(&web)
            )
        } else {
            let address = login_address(&url);
            format!(
                "This link is for {host}, and this CLI is signed in to {}. Run lorebay login --server {address} first.",
                authority(&web)
            )
        };
        return Err(Failure::local(CLI_LOGIN_REQUIRED, detail));
    }
    let mut parts: Vec<&str> = url
        .path_segments()
        .map(Iterator::collect)
        .unwrap_or_default();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    let base: Vec<&str> = web
        .path_segments()
        .map(|segments| segments.filter(|segment| !segment.is_empty()).collect())
        .unwrap_or_default();
    let rest = parts
        .strip_prefix(base.as_slice())
        .ok_or_else(Failure::not_found)?;
    let segments = rest
        .iter()
        .map(|part| decode(part))
        .collect::<Result<Vec<_>>>()?;
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let link = match segments.as_slice() {
        // Every one- and two-letter word is a reserved slug, so `/<kind>/<token>` never names a namespace.
        [kind, token] if SHORT_KINDS.contains(&kind.as_str()) => Link::Short(
            ShortLink::builder()
                .kind(kind.clone())
                .token(token.clone())
                .query(query)
                .build(),
        ),
        _ => Link::Address(Address::builder().segments(segments).query(query).build()),
    };
    Ok((api, link))
}

pub(crate) fn authority(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    url.port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"))
}

const LOCALHOST: &str = "localhost";
const SCHEME_SEPARATOR: &str = "://";
const SHORT_KINDS: [&str; 9] = ["c", "f", "g", "k", "n", "r", "s", "t", "u"];

fn current_bases(store: &Store) -> Result<(String, Url)> {
    if let Some(agent) = &store.agent {
        let web = Url::parse(&agent.bases.web).map_err(|_| Failure::login_required())?;
        return Ok((agent.bases.api.clone(), web));
    }
    let saved = store.read()?;
    // Any sign-in has the server's bases, so a link opens while none is current.
    let entries = saved.on_current_server();
    let sign_in = entries.first().ok_or_else(Failure::login_required)?;
    let web = Url::parse(&sign_in.bases.web).map_err(|_| Failure::login_required())?;
    Ok((sign_in.bases.api.clone(), web))
}

fn decode(part: &str) -> Result<String> {
    let text = percent_decode_str(part)
        .decode_utf8()
        .map_err(|_| Failure::not_found())?;
    if matches!(text.as_ref(), "" | "." | "..") || text.contains(['/', '\0']) {
        return Err(Failure::not_found());
    }
    Ok(text.into_owned())
}

fn not_a_link(input: &str) -> Failure {
    Failure::local(
        CLI_USAGE,
        format!("Not a Lorebay link or reference: {input}."),
    )
}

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

use lorebay_types::{parse_link_on_server, parse_link_url};
use url::Url;

use crate::constants::{CLI_LOGIN_REQUIRED, CLI_USAGE};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::login_address;

pub(crate) use lorebay_types::{
    ParsedAddress as Address, ParsedLink as Link, ParsedShortLink as ShortLink,
};

#[derive(Clone, Debug)]
pub(crate) enum Given<'a> {
    Link { raw: &'a str, url: Url },
    Reference(&'a str),
}

/// Reads the argument as a link when it has a scheme or starts with a host, otherwise as a reference.
pub(crate) fn given(input: &str) -> Result<Given<'_>> {
    match parse_link_url(input).map_err(|_| not_a_link(input))? {
        Some(url) => Ok(Given::Link { raw: input, url }),
        None => Ok(Given::Reference(input)),
    }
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
    let resolved = if raw.contains(SCHEME_SEPARATOR) {
        url.clone()
    } else {
        // A link printed without a scheme takes the web base's, so `:80` and `:443` read as its defaults.
        Url::parse(&format!("{}://{raw}", web.scheme())).map_err(|_| not_a_link(raw))?
    };
    if (resolved.host_str(), resolved.port()) != (web.host_str(), web.port()) {
        let host = authority(&resolved);
        let detail = if store.agent.is_some() || store.token.is_some() {
            format!(
                "This link is for {host}, and this CLI is signed in to {}.",
                authority(&web)
            )
        } else {
            let address = login_address(&resolved);
            format!(
                "This link is for {host}, and this CLI is signed in to {}. Run lorebay login --server {address} first.",
                authority(&web)
            )
        };
        return Err(Failure::local(CLI_LOGIN_REQUIRED, detail));
    }
    let link = parse_link_on_server(raw, url, &web).ok_or_else(Failure::not_found)?;
    Ok((api, link))
}

pub(crate) fn authority(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    url.port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"))
}

const SCHEME_SEPARATOR: &str = "://";

fn current_bases(store: &Store) -> Result<(String, Url)> {
    let bases = store
        .token
        .as_ref()
        .map(|token| &token.bases)
        .or_else(|| store.agent.as_ref().map(|agent| &agent.bases));
    if let Some(bases) = bases {
        let web = Url::parse(&bases.web).map_err(|_| Failure::login_required())?;
        return Ok((bases.api.clone(), web));
    }
    let saved = store.read()?;
    // Any sign-in has the server's bases, so a link opens while none is current.
    let entries = saved.on_current_server();
    let sign_in = entries.first().ok_or_else(|| saved.login_required())?;
    let web = Url::parse(&sign_in.bases.web).map_err(|_| Failure::login_required())?;
    Ok((sign_in.bases.api.clone(), web))
}

pub(crate) fn not_a_link(input: &str) -> Failure {
    Failure::local(
        CLI_USAGE,
        format!("Not a Lorebay link or reference: {input}."),
    )
}

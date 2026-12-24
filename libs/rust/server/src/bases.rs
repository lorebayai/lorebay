use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::http::Uri;
use axum::http::uri::Authority;
use lorebay_config::SectionsError;
use lorebay_types::{Bases, is_reserved};
use url::{Host, Url};

use crate::BasesConfig;
use crate::discovery::DISCOVERY_PATH;
use crate::refusals::overlapping;

pub(crate) fn resolve(config: &BasesConfig) -> Result<Bases, SectionsError> {
    let web = parse(config.web.as_deref().unwrap_or(DEFAULT_WEB), "web")?;
    let origin = web.origin().ascii_serialization();
    let api = parse(
        config.api.as_deref().unwrap_or(&format!("{origin}/api")),
        "api",
    )?;
    let mcp = parse(
        config.mcp.as_deref().unwrap_or(&format!("{origin}/mcp")),
        "mcp",
    )?;
    let previews = config
        .previews
        .as_deref()
        .map(|value| parse(value, "previews"))
        .transpose()?;
    let bases = [
        ("web", Some(&web)),
        ("api", Some(&api)),
        ("mcp", Some(&mcp)),
        ("previews", previews.as_ref()),
    ];
    for (index, (first, left)) in bases.iter().enumerate() {
        let Some(left) = left else { continue };
        for (second, right) in &bases[index + 1..] {
            let Some(right) = right else { continue };
            if base_authority(left) == base_authority(right) && left.origin() != right.origin() {
                return Err(invalid(
                    first,
                    &format!("origin cannot be distinguished from bases.{second} by its authority"),
                ));
            }
            if *second == "previews" && left.origin() == right.origin() {
                return Err(invalid(
                    second,
                    &format!(
                        "shares bases.{first}'s origin; use a domain of its own, or leave it unset"
                    ),
                ));
            }
            if left.origin() == right.origin()
                && (contains(left.path(), right.path()) || contains(right.path(), left.path()))
                && !(*first == "web" && left.path() == "/" && right.path() != "/")
            {
                return Err(invalid(first, &format!("overlaps bases.{second}")));
            }
        }
    }
    check_native_paths(&bases, &web, config.previews.is_none())?;
    Ok(Bases::builder()
        .web(web)
        .api(api)
        .mcp(mcp)
        .previews(previews)
        .build())
}

/// Segment boundary comparison, including the root's descendants.
pub(crate) fn contains(prefix: &str, path: &str) -> bool {
    let prefix = prefix.trim_end_matches('/');
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('/'))
}

pub(crate) fn base_authority(base: &Url) -> Option<(Host<String>, u16)> {
    Some((base.host()?.to_owned(), base.port_or_known_default()?))
}

pub(crate) fn request_authority(value: &str) -> Option<(Host<String>, Option<u16>)> {
    let authority = value.parse::<Authority>().ok()?;
    if value.contains('@') {
        return None;
    }
    let suffix = value.strip_prefix(authority.host())?;
    let port = if suffix.is_empty() {
        None
    } else {
        let digits = suffix.strip_prefix(':')?;
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        Some(digits.parse().ok()?)
    };
    Some((Host::parse(authority.host()).ok()?, port))
}

pub(crate) fn join(base: &Url, path: &str) -> String {
    format!("{}{path}", base.path().trim_end_matches('/'))
}

fn check_native_paths(
    bases: &[(&str, Option<&Url>)],
    web: &Url,
    implicit_previews: bool,
) -> Result<(), SectionsError> {
    for (key, base) in bases {
        let Some(base) = base else { continue };
        let path = base.path().trim_end_matches('/');
        if !path.is_empty()
            && ["/healthz", "/readyz"]
                .iter()
                .any(|health| overlapping(path, health))
        {
            return Err(invalid(key, "overlaps root health/readiness routes"));
        }
        if *key == "mcp" && path == DISCOVERY_PATH {
            return Err(invalid(
                key,
                &format!("overlaps origin discovery route {DISCOVERY_PATH}"),
            ));
        }
        if *key == "web" || base.origin() != web.origin() {
            continue;
        }
        for native in ["/oauth/authorize", "/sign-in/code"]
            .into_iter()
            .chain(implicit_previews.then_some("/previews"))
        {
            if overlapping(path, &join(web, native)) {
                return Err(invalid(
                    key,
                    &format!("overlaps bases.web native route {}", join(web, native)),
                ));
            }
        }
    }
    Ok(())
}

fn parse(value: &str, key: &str) -> Result<Url, SectionsError> {
    let refused = || {
        invalid(
            key,
            "expected HTTPS or loopback HTTP without credentials, query, fragment, dot segments or encoded separators",
        )
    };
    let mut url = Url::parse(value).map_err(|_| refused())?;
    let uri = value.parse::<Uri>().map_err(|_| refused())?;
    let raw_path = uri.path().to_ascii_lowercase();
    let loopback = url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| match ip {
                    IpAddr::V4(ip) => ip.octets()[0] == Ipv4Addr::LOCALHOST.octets()[0],
                    IpAddr::V6(ip) => ip == Ipv6Addr::LOCALHOST,
                })
    });
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
        || !url.has_host()
        || uri
            .authority()
            .is_none_or(|authority| authority.as_str().contains('@'))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || raw_path.contains("%2f")
        || raw_path.contains("%2e")
        || raw_path
            .split('/')
            .any(|segment| matches!(segment, "." | ".."))
        || value.contains('\\')
    {
        return Err(refused());
    }
    if url.path() != "/"
        && let Some(first) = url
            .path()
            .strip_prefix('/')
            .and_then(|path| path.split('/').next())
        && !is_reserved(first)
    {
        return Err(invalid(key, "first path segment must be reserved"));
    }
    if url
        .path()
        .split('/')
        .any(|segment| segment.starts_with([':', '*']) || segment.contains(['{', '}']))
    {
        return Err(invalid(
            key,
            "base path segments must be literals without route syntax",
        ));
    }
    check_characters(&url, key)?;
    let path = format!("{}/", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Ok(url)
}

// Addresses stand in commands people paste, so a host or path holds no shell character.
fn check_characters(url: &Url, key: &str) -> Result<(), SectionsError> {
    let plain = |part: &str| {
        part.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._~-/:[]".contains(c))
    };
    if url.host_str().is_some_and(plain) && plain(url.path()) {
        return Ok(());
    }
    Err(invalid(
        key,
        "a host or path may hold only letters, digits and . _ ~ - / : [ ]",
    ))
}

fn invalid(key: &str, reason: &str) -> SectionsError {
    SectionsError::Invalid {
        key: format!("bases.{key}"),
        reason: reason.into(),
    }
}

const DEFAULT_WEB: &str = "http://127.0.0.1:8080";

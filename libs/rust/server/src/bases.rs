use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::http::Uri;
use axum::http::uri::Authority;
use lorebay_config::{Checks, Group, SectionsError};
use lorebay_types::{Bases, is_reserved};
use url::{Host, Url};

use crate::BasesConfig;
use crate::discovery::DISCOVERY_PATH;
use crate::refusals::overlapping;
use crate::skill::SKILL_PATH;

pub(crate) fn resolve(config: &BasesConfig) -> Result<Bases, SectionsError> {
    let mut checks = Checks::new(Vec::new());
    let bases = check(config, &mut checks.root().group("bases"));
    checks.finish()?;
    bases.ok_or_else(|| SectionsError::Invalid {
        key: "bases".into(),
        reason: "invalid bases configuration".into(),
    })
}

pub(crate) fn check(config: &BasesConfig, group: &mut Group<'_>) -> Option<Bases> {
    let web = parse_field(config.web.as_deref().unwrap_or(DEFAULT_WEB), "web", group);
    let api = match config.api.as_deref() {
        Some(value) => parse_field(value, "api", group),
        None => web.as_ref().and_then(|web| {
            parse_field(
                &format!("{}/api", web.origin().ascii_serialization()),
                "api",
                group,
            )
        }),
    };
    let mcp = match config.mcp.as_deref() {
        Some(value) => parse_field(value, "mcp", group),
        None => web.as_ref().and_then(|web| {
            parse_field(
                &format!("{}/mcp", web.origin().ascii_serialization()),
                "mcp",
                group,
            )
        }),
    };
    let previews = match config.previews.as_deref() {
        Some(value) => parse_field(value, "previews", group).map(Some),
        None => Some(None),
    };
    let (Some(web), Some(api), Some(mcp), Some(previews)) = (web, api, mcp, previews) else {
        return None;
    };
    let bases = [
        ("web", Some(&web)),
        ("api", Some(&api)),
        ("mcp", Some(&mcp)),
        ("previews", previews.as_ref()),
    ];
    check_overlaps(&bases, group);
    check_native_paths(&bases, &web, config.previews.is_none(), group);
    Some(
        Bases::builder()
            .web(web)
            .api(api)
            .mcp(mcp)
            .previews(previews)
            .build(),
    )
}

fn check_overlaps(bases: &[(&str, Option<&Url>)], group: &mut Group<'_>) {
    let mut previews_refused = false;
    for (index, (first, left)) in bases.iter().enumerate() {
        let Some(left) = left else { continue };
        for (second, right) in &bases[index + 1..] {
            let Some(right) = right else { continue };
            if base_authority(left) == base_authority(right) && left.origin() != right.origin() {
                group.refuse(
                    first,
                    format!("an origin distinguishable from bases.{second} by its authority"),
                );
            }
            if *second == "previews" && left.origin() == right.origin() {
                if !previews_refused {
                    group.refuse(
                        second,
                        format!(
                            "a domain of its own, or unset, because bases.{first} uses this origin"
                        ),
                    );
                    previews_refused = true;
                }
                continue;
            }
            if left.origin() == right.origin()
                && (contains(left.path(), right.path()) || contains(right.path(), left.path()))
                && !(*first == "web" && left.path() == "/" && right.path() != "/")
            {
                group.refuse(first, format!("a path not overlapping bases.{second}"));
            }
        }
    }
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

fn parse_field(value: &str, key: &str, group: &mut Group<'_>) -> Option<Url> {
    match parse(value) {
        Ok(url) => Some(url),
        Err(reason) => {
            group.refuse(key, reason);
            None
        }
    }
}

fn check_native_paths(
    bases: &[(&str, Option<&Url>)],
    web: &Url,
    implicit_previews: bool,
    group: &mut Group<'_>,
) {
    for (key, base) in bases {
        let Some(base) = base else { continue };
        let path = base.path().trim_end_matches('/');
        if !path.is_empty()
            && ["/healthz", "/readyz"]
                .iter()
                .any(|health| overlapping(path, health))
        {
            group.refuse(key, "a path not overlapping root health/readiness routes");
        }
        if *key == "mcp" && path == DISCOVERY_PATH {
            group.refuse(
                key,
                format!("a path not overlapping origin discovery route {DISCOVERY_PATH}"),
            );
        }
        if *key == "mcp" && path == SKILL_PATH {
            group.refuse(
                key,
                format!("a path not overlapping origin skill route {SKILL_PATH}"),
            );
        }
        // `check_overlaps` already refuses previews on the web origin.
        if matches!(*key, "web" | "previews") || base.origin() != web.origin() {
            continue;
        }
        for native in ["/oauth/authorize", "/sign-in/code"]
            .into_iter()
            .chain(implicit_previews.then_some("/previews"))
        {
            if overlapping(path, &join(web, native)) {
                group.refuse(
                    key,
                    format!(
                        "a path not overlapping bases.web native route {}",
                        join(web, native)
                    ),
                );
            }
        }
    }
}

fn parse(value: &str) -> Result<Url, &'static str> {
    let refused = "HTTPS or loopback HTTP without credentials, query, fragment, dot segments or encoded separators";
    let mut url = Url::parse(value).map_err(|_| refused)?;
    let uri = value.parse::<Uri>().map_err(|_| refused)?;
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
        return Err(refused);
    }
    if url.path() != "/"
        && let Some(first) = url
            .path()
            .strip_prefix('/')
            .and_then(|path| path.split('/').next())
        && !is_reserved(first)
    {
        return Err("a first path segment that is reserved");
    }
    if url
        .path()
        .split('/')
        .any(|segment| segment.starts_with([':', '*']) || segment.contains(['{', '}']))
    {
        return Err("literal base path segments without route syntax");
    }
    check_characters(&url)?;
    let path = format!("{}/", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Ok(url)
}

// Addresses stand in commands people paste, so a host or path holds no shell character.
fn check_characters(url: &Url) -> Result<(), &'static str> {
    let plain = |part: &str| {
        part.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._~-/:[]".contains(c))
    };
    if url.host_str().is_some_and(plain) && plain(url.path()) {
        return Ok(());
    }
    Err("a host or path holding only letters, digits and . _ ~ - / : [ ]")
}

const DEFAULT_WEB: &str = "http://127.0.0.1:8080";

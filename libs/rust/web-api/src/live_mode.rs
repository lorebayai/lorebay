use axum::http::HeaderMap;
use sfv::{BareItem, Item, List, ListEntry, Parser, key_ref};

const CHROMIUM_MIN_MAJOR: u64 = 152;
const CHROMIUM_PLATFORMS: &[&str] = &["Windows", "macOS", "Linux", "Chrome OS", "Android"];

/// Returns `true` when `bases.previews` is set and the browser hints prove `Connection-Allowlist: ()`.
pub fn live_scripts_on(
    has_preview_base: bool,
    ua: Option<&str>,
    ua_platform: Option<&str>,
) -> bool {
    let (true, Some(ua), Some(ua_platform)) = (has_preview_base, ua, ua_platform) else {
        return false;
    };
    if !is_http_ascii(ua) || !is_http_ascii(ua_platform) {
        return false;
    }
    let Ok(list) = Parser::new(ua).parse::<List>() else {
        return false;
    };
    let Ok(platform_item) = Parser::new(ua_platform).parse::<Item>() else {
        return false;
    };
    let BareItem::String(platform) = platform_item.bare_item else {
        return false;
    };
    let brands: Vec<_> = list
        .into_iter()
        .filter_map(|entry| match entry {
            ListEntry::Item(item) => match item.bare_item {
                BareItem::String(brand) => Some((brand, item.params)),
                _ => None,
            },
            ListEntry::InnerList(_) => None,
        })
        .collect();
    let mut chromium = brands
        .iter()
        .filter(|(brand, _)| brand.as_str() == "Chromium");
    let Some((_, params)) = chromium.next() else {
        return false;
    };
    if chromium.next().is_some() {
        return false;
    }
    let Some(BareItem::String(version)) = params.get(key_ref("v")) else {
        return false;
    };
    if !major_at_least(version.as_str(), CHROMIUM_MIN_MAJOR) {
        return false;
    }
    brands
        .iter()
        .any(|(brand, _)| platform_allows_brand(brand.as_str(), platform.as_str()))
}

pub(crate) fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values
        .next()
        .is_none()
        .then(|| value.to_str().ok())
        .flatten()
}

pub(crate) fn list_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    let mut joined = first.to_owned();
    for value in values {
        joined.push_str(", ");
        joined.push_str(value.to_str().ok()?);
    }
    Some(joined)
}

fn is_http_ascii(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte == b'\t' || (0x20..0x7f).contains(&byte))
}

fn major_at_least(version: &str, minimum: u64) -> bool {
    !version.is_empty()
        && version.bytes().all(|byte| byte.is_ascii_digit())
        && version.parse::<u64>().is_ok_and(|major| major >= minimum)
}

fn platform_allows_brand(brand: &str, platform: &str) -> bool {
    match brand {
        "Google Chrome" => CHROMIUM_PLATFORMS.contains(&platform),
        "Microsoft Edge" => platform == "Windows",
        "Android WebView" => platform == "Android",
        _ => false,
    }
}

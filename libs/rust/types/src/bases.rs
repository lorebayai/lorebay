use http::Uri;
use typed_builder::TypedBuilder;
use url::Url;

/// Canonical HTTP(S) surface bases, with trailing slashes for path joins.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Bases {
    pub web: Url,
    pub api: Url,
    pub mcp: Url,
    /// None serves previews beneath the web base.
    pub previews: Option<Url>,
}

/// Parses an HTTP(S) origin without credentials, path, query or fragment.
pub fn parse_http_origin(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !value.parse::<Uri>().is_ok_and(|uri| {
            uri.authority().is_some() && uri.path() == "/" && uri.query().is_none()
        })
    {
        return None;
    }
    Some(url)
}

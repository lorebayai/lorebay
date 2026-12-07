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

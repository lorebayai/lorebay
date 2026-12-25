use lorebay_config::{DurationText, Group};
use lorebay_types::{Secret, parse_http_origin};
use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::Url;

#[cfg(feature = "sidecar")]
pub(crate) use limits::LimitSettings;
#[cfg(feature = "sidecar")]
pub use limits::LimitsConfig;
#[cfg(feature = "sidecar")]
pub use output::OutputConfig;
#[cfg(feature = "sidecar")]
pub(crate) use output::OutputSettings;
#[cfg(all(test, feature = "sidecar"))]
pub(crate) use output::{
    LISTING_ENTRIES_RANGE, LISTING_PATHS_RANGE, TABLE_ROWS_RANGE, TABLE_SIZE_RANGE,
    TEXT_LINES_RANGE, TEXT_SIZE_RANGE,
};
#[cfg(feature = "sidecar")]
pub(crate) use sidecar::SandboxSettings;
#[cfg(feature = "sidecar")]
pub use sidecar::{SandboxConfig, SandboxRuntime, SidecarConfig, SidecarSettings};

/// The server config's `previews` section.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Config {
    /// 64 lowercase hexadecimal characters used to sign preview grant tokens.
    pub grant_key: Option<Secret<String>>,
    /// Previous 64-character lowercase hexadecimal grant signing key accepted during rotation.
    pub grant_key_previous: Option<Secret<String>>,
    /// The renderer sidecar's HTTP(S) origin. Without it no rich preview is made.
    pub renderer_url: Option<Url>,
    /// The HTTP(S) origin the sidecar reads files from; unset, the Render listener's own address.
    pub render_source_url: Option<Url>,
    /// How often an open tab page renews its grant, `1s` to `59s`; `30s` by default.
    pub tab_renewed_every: Option<DurationText>,
}

impl Config {
    /// Checks `renderer_url` and `render_source_url` through `group`.
    pub fn check(&self, group: &mut Group<'_>) {
        for (key, url) in [
            ("renderer_url", &self.renderer_url),
            ("render_source_url", &self.render_source_url),
        ] {
            if let Some(url) = url
                && parse_http_origin(url.as_str()).is_none()
            {
                group.refuse(
                    key,
                    "an HTTP(S) origin without credentials, path, query or fragment",
                );
            }
        }
    }
}

#[cfg(feature = "sidecar")]
mod limits;
#[cfg(feature = "sidecar")]
mod output;
#[cfg(feature = "sidecar")]
mod sidecar;

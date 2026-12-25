use lorebay_config::DurationText;
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `timers` section, as written; the crate that reads a timer checks it, `1s` to `3650d`.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Timers {
    /// Digest interval; `24h` by default.
    #[builder(default = None)]
    pub digest: Option<DurationText>,
}

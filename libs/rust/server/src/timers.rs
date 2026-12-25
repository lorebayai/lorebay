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
    /// Unused sign-in lifetime; `45d` by default.
    #[builder(default = None)]
    pub sign_in_unused: Option<DurationText>,
    /// Disconnected sign-in lifetime; `90d` by default.
    #[builder(default = None)]
    pub sign_in_disconnect: Option<DurationText>,
    /// Ended agent sign-in retention window; `30d` by default.
    #[builder(default = None)]
    pub sign_in_retention: Option<DurationText>,
    /// Unused OAuth client lifetime; `7d` by default.
    #[builder(default = None)]
    pub oauth_client_unused: Option<DurationText>,
}

impl Timers {
    /// The keys auth reads.
    pub(crate) fn auth(&self) -> lorebay_auth::TimersConfig {
        lorebay_auth::TimersConfig::builder()
            .sign_in_unused(self.sign_in_unused.clone())
            .sign_in_disconnect(self.sign_in_disconnect.clone())
            .sign_in_retention(self.sign_in_retention.clone())
            .oauth_client_unused(self.oauth_client_unused.clone())
            .build()
    }
}

use lorebay_config::DurationText;
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `timers` section, as written; the crate that reads a timer checks it, `1s` to `3650d`.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Timers {
    /// Claim renewal interval; `30m` by default.
    #[builder(default = None)]
    pub claim_lease: Option<DurationText>,
    /// Delay before a task becomes quiet; `4h` by default.
    #[builder(default = None)]
    pub quiet: Option<DurationText>,
    /// Early quiet interval; `30m` by default.
    #[builder(default = None)]
    pub quiet_early: Option<DurationText>,
    /// Request reminder interval; `4h` by default.
    #[builder(default = None)]
    pub request_reminder: Option<DurationText>,
    /// Delay before a task lapses; `24h` by default.
    #[builder(default = None)]
    pub lapse: Option<DurationText>,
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
    /// The keys Core reads.
    pub(crate) fn core(&self) -> lorebay_core::TimersConfig {
        lorebay_core::TimersConfig::builder()
            .claim_lease(self.claim_lease.clone())
            .lapse(self.lapse.clone())
            .quiet(self.quiet.clone())
            .quiet_early(self.quiet_early.clone())
            .request_reminder(self.request_reminder.clone())
            .build()
    }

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

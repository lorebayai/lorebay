use std::time::Duration;

use lorebay_config::SectionsError;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// The live bus shared by this process's consumers and streams.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveBusBackend {
    #[default]
    InProcess,
    Postgres,
}

/// The server config's `live` section.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[builder(default = LiveBusBackend::InProcess)]
    pub bus: LiveBusBackend,
    /// Added to a page's read age to cover the trip of its stream request; below `replay_seconds`.
    #[builder(default = 2_000)]
    pub replay_margin_ms: u64,
    /// How long a process remembers what it heard, for a stream that opens late; at least 1.
    #[builder(default = 30)]
    pub replay_seconds: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Config {
    /// Refuses a replay window of zero and a margin that is not below the window.
    pub fn validate(&self) -> Result<(), SectionsError> {
        let invalid = |key: &str, reason: &str| SectionsError::Invalid {
            key: key.into(),
            reason: reason.into(),
        };
        if self.replay_seconds == 0 {
            return Err(invalid("live.replay_seconds", "must be at least 1"));
        }
        if Duration::from_millis(self.replay_margin_ms) >= Duration::from_secs(self.replay_seconds)
        {
            return Err(invalid(
                "live.replay_margin_ms",
                "must be less than live.replay_seconds",
            ));
        }
        Ok(())
    }
}

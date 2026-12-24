use std::time::Duration;

use lorebay_config::Group;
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
#[serde(default)]
pub struct Config {
    #[builder(default = LiveBusBackend::InProcess)]
    pub bus: LiveBusBackend,
    /// Added to a page's read age to cover the trip of its stream request; below `replay_seconds`.
    #[builder(default = DEFAULT_REPLAY_MARGIN_MS)]
    pub replay_margin_ms: u64,
    /// How long a process remembers what it heard, for a stream that opens late; at least 1.
    #[builder(default = DEFAULT_REPLAY_SECONDS)]
    pub replay_seconds: u64,
}

/// Built replay window and margin for `Hub`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Replay {
    pub(crate) margin: Duration,
    pub(crate) window: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Default for Replay {
    fn default() -> Self {
        Self {
            margin: Duration::from_millis(DEFAULT_REPLAY_MARGIN_MS),
            window: Duration::from_secs(DEFAULT_REPLAY_SECONDS),
        }
    }
}

impl Config {
    /// Checks the replay settings through `group` and builds `Replay`.
    pub fn check(&self, group: &mut Group<'_>) -> Replay {
        let margin = group.count(
            "replay_margin_ms",
            Some(self.replay_margin_ms),
            DEFAULT_REPLAY_MARGIN_MS,
            0..,
        );
        let window = group.count(
            "replay_seconds",
            Some(self.replay_seconds),
            DEFAULT_REPLAY_SECONDS,
            1..,
        );
        let margin_duration = Duration::from_millis(margin.value);
        let window_duration = Duration::from_secs(window.value);
        if margin_duration >= window_duration {
            let allowed = match window
                .value
                .checked_mul(1000)
                .and_then(|ms| ms.checked_sub(1))
            {
                Some(max) => format!("0 to {max}"),
                None => "less than replay_seconds".to_owned(),
            };
            group.refuse_number(&margin, allowed, &[&window]);
        }
        Replay {
            margin: margin_duration,
            window: window_duration,
        }
    }
}

const DEFAULT_REPLAY_MARGIN_MS: u64 = 2_000;
const DEFAULT_REPLAY_SECONDS: u64 = 30;

use std::env;
use std::ops::RangeInclusive;
use std::result::Result as StdResult;
use std::time::Duration;

use lorebay_config::{Checks, DurationText, Group, SectionsError, SizeText};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;

use crate::constants::CLI_USAGE;
use crate::error::{Failure, Result};

pub(crate) const DEFAULT_DEVICE_NAME_MAX_CHARS: usize = 100;
// Protocol minimum inline upload size (64 KiB).
pub(crate) const DEFAULT_INLINE_UPLOAD: u64 = 64 * 1024;
// Protocol minimum multipart upload part size (5 MiB).
pub(crate) const DEFAULT_PART_SIZE: u64 = 5 * 1024 * 1024;
pub(crate) const DEFAULT_REFRESH_EVERY: Duration = Duration::from_secs(3600);
pub(crate) const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const DEFAULT_STEP_SECONDS: u64 = 600;
pub(crate) const DEFAULT_TITLE_LIMIT: usize = 200;
pub(crate) const DEFAULT_WRITE_REPLAY_MS: u64 = 30 * 24 * 60 * 60 * 1000;
pub(crate) const REQUEST_TIMEOUT_BUFFER: Duration = Duration::from_secs(5);
// Protocol multipart upload frame size (64 KiB).
const UPLOAD_FRAME_BYTES: u64 = 64 * 1024;

const AGENT_SHELL_OUTPUT_ENV: &str = "LOREBAY_AGENT_SHELL_OUTPUT";
const AGENT_SHELL_TIMEOUT_ENV: &str = "LOREBAY_AGENT_SHELL_TIMEOUT";
const CONNECT_TIMEOUT_ENV: &str = "LOREBAY_CONNECT_TIMEOUT";
const LOCK_WAIT_ENV: &str = "LOREBAY_LOCK_WAIT";
const RETRY_FOR_ENV: &str = "LOREBAY_RETRY_FOR";

const DEFAULT_AGENT_SHELL_OUTPUT: usize = 64 * 1024;
const DEFAULT_AGENT_SHELL_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_LOCK_WAIT: Duration = Duration::from_secs(15);
const DEFAULT_RETRY_FOR: Duration = Duration::from_secs(60);

const MAX_AGENT_SHELL_OUTPUT: u64 = 16 * 1024 * 1024;
const MAX_CONNECT_OR_WAIT: Duration = Duration::from_secs(5 * 60);
const MAX_RETRY_FOR: Duration = Duration::from_secs(60 * 60);
const MIN_AGENT_SHELL_OUTPUT: u64 = 1024;
const MIN_CONNECT_OR_WAIT: Duration = Duration::from_millis(100);
const MIN_RETRY_FOR: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CliEnv {
    pub connect_timeout: Duration,
    pub retry_for: Duration,
    pub lock_wait: Duration,
    pub agent_shell_timeout: Duration,
    pub agent_shell_output: usize,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DiscoveryLimits {
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub step: Option<String>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub write_replay: Option<String>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub request_timeout: Option<String>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub hook: Option<DiscoveryHookLimits>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub inline_upload: Option<String>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub part_size: Option<String>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub texts: Option<DiscoveryTextLimits>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DiscoveryHookLimits {
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub refresh_every: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DiscoveryTextLimits {
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub title: Option<usize>,
    #[serde(
        default,
        deserialize_with = "lossy_opt",
        skip_serializing_if = "Option::is_none"
    )]
    #[builder(default = None)]
    pub name: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResolvedLimits {
    pub request_timeout: Duration,
    pub write_replay_ms: u64,
    pub step_seconds: u64,
    pub refresh_every: Duration,
    pub inline_upload: u64,
    pub part_size: u64,
    pub title_max_chars: usize,
    pub device_name_max_chars: usize,
}

impl Default for CliEnv {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            retry_for: DEFAULT_RETRY_FOR,
            lock_wait: DEFAULT_LOCK_WAIT,
            agent_shell_timeout: DEFAULT_AGENT_SHELL_TIMEOUT,
            agent_shell_output: DEFAULT_AGENT_SHELL_OUTPUT,
        }
    }
}

impl CliEnv {
    pub fn from_environment() -> Result<Self> {
        let mut checks = Checks::new(Vec::new());
        let mut group = checks.root();
        let connect_timeout = check_duration(
            &mut group,
            CONNECT_TIMEOUT_ENV,
            DEFAULT_CONNECT_TIMEOUT,
            MIN_CONNECT_OR_WAIT..=MAX_CONNECT_OR_WAIT,
        );
        let retry_for = check_duration(
            &mut group,
            RETRY_FOR_ENV,
            DEFAULT_RETRY_FOR,
            MIN_RETRY_FOR..=MAX_RETRY_FOR,
        );
        let lock_wait = check_duration(
            &mut group,
            LOCK_WAIT_ENV,
            DEFAULT_LOCK_WAIT,
            MIN_CONNECT_OR_WAIT..=MAX_CONNECT_OR_WAIT,
        );
        let agent_shell_timeout = check_duration(
            &mut group,
            AGENT_SHELL_TIMEOUT_ENV,
            DEFAULT_AGENT_SHELL_TIMEOUT,
            MIN_CONNECT_OR_WAIT..=MAX_CONNECT_OR_WAIT,
        );
        let agent_shell_output = check_size(
            &mut group,
            AGENT_SHELL_OUTPUT_ENV,
            DEFAULT_AGENT_SHELL_OUTPUT as u64,
            MIN_AGENT_SHELL_OUTPUT..=MAX_AGENT_SHELL_OUTPUT,
        );
        if let Err(SectionsError::Problems(problems)) = checks.finish() {
            let detail = problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            return Err(Failure::local(CLI_USAGE, detail));
        }
        let agent_shell_output =
            usize::try_from(agent_shell_output).unwrap_or(DEFAULT_AGENT_SHELL_OUTPUT);
        Ok(Self {
            connect_timeout,
            retry_for,
            lock_wait,
            agent_shell_timeout,
            agent_shell_output,
        })
    }
}

impl Default for ResolvedLimits {
    fn default() -> Self {
        Self {
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            write_replay_ms: DEFAULT_WRITE_REPLAY_MS,
            step_seconds: DEFAULT_STEP_SECONDS,
            refresh_every: DEFAULT_REFRESH_EVERY,
            inline_upload: DEFAULT_INLINE_UPLOAD,
            part_size: DEFAULT_PART_SIZE,
            title_max_chars: DEFAULT_TITLE_LIMIT,
            device_name_max_chars: DEFAULT_DEVICE_NAME_MAX_CHARS,
        }
    }
}

impl DiscoveryLimits {
    pub fn resolve(&self) -> ResolvedLimits {
        let request_timeout = self
            .request_timeout
            .as_deref()
            .and_then(parse_positive_duration)
            .unwrap_or(DEFAULT_REQUEST_TIMEOUT);
        let write_replay_ms = self
            .write_replay
            .as_deref()
            .and_then(parse_positive_duration)
            .and_then(|duration| u64::try_from(duration.as_millis()).ok())
            .filter(|&ms| ms > 0)
            .unwrap_or(DEFAULT_WRITE_REPLAY_MS);
        let step_seconds = self
            .step
            .as_deref()
            .and_then(parse_positive_duration)
            .map(|duration| duration.as_secs())
            .filter(|&seconds| seconds > 0)
            .unwrap_or(DEFAULT_STEP_SECONDS);
        let refresh_every = self
            .hook
            .as_ref()
            .and_then(|hook| hook.refresh_every.as_deref())
            .and_then(parse_positive_duration)
            .unwrap_or(DEFAULT_REFRESH_EVERY);
        let inline_upload = self
            .inline_upload
            .as_deref()
            .and_then(parse_positive_size)
            .unwrap_or(DEFAULT_INLINE_UPLOAD);
        let part_size = self
            .part_size
            .as_deref()
            .and_then(parse_positive_size)
            .filter(|&bytes| bytes >= DEFAULT_PART_SIZE && bytes.is_multiple_of(UPLOAD_FRAME_BYTES))
            .unwrap_or(DEFAULT_PART_SIZE);
        let title_max_chars = self
            .texts
            .as_ref()
            .and_then(|texts| texts.title)
            .filter(|&chars| chars > 0)
            .unwrap_or(DEFAULT_TITLE_LIMIT);
        let device_name_max_chars = self
            .texts
            .as_ref()
            .and_then(|texts| texts.name)
            .filter(|&chars| chars > 0)
            .unwrap_or(DEFAULT_DEVICE_NAME_MAX_CHARS);
        ResolvedLimits {
            request_timeout,
            write_replay_ms,
            step_seconds,
            refresh_every,
            inline_upload,
            part_size,
            title_max_chars,
            device_name_max_chars,
        }
    }
}

pub(crate) fn lossy_opt<'de, D, T>(deserializer: D) -> StdResult<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

pub(crate) fn parse_positive_duration(text: &str) -> Option<Duration> {
    let mut checks = Checks::new(Vec::new());
    let checked = checks.root().duration(
        "limit",
        Some(&DurationText::from(text)),
        Duration::ZERO,
        Duration::from_millis(1)..,
    );
    (!checked.failed() && !checked.value.is_zero()).then_some(checked.value)
}

fn parse_positive_size(text: &str) -> Option<u64> {
    let mut checks = Checks::new(Vec::new());
    let checked = checks
        .root()
        .size("limit", Some(&SizeText::from(text)), 0, 1..=u64::MAX);
    (!checked.failed() && checked.value > 0).then_some(checked.value)
}

fn check_duration(
    group: &mut Group<'_>,
    name: &str,
    default: Duration,
    allowed: RangeInclusive<Duration>,
) -> Duration {
    let raw = env::var_os(name);
    let text = raw.as_deref().map(|value| value.to_string_lossy());
    let written = text.as_deref().map(DurationText::from);
    group
        .duration(name, written.as_ref(), default, allowed)
        .value
}

fn check_size(
    group: &mut Group<'_>,
    name: &str,
    default: u64,
    allowed: RangeInclusive<u64>,
) -> u64 {
    let raw = env::var_os(name);
    let text = raw.as_deref().map(|value| value.to_string_lossy());
    let written = text.as_deref().map(SizeText::from);
    group.size(name, written.as_ref(), default, allowed).value
}

use serde::Deserialize;
use std::path::PathBuf;
use std::time::Duration;

use lorebay_config::{DurationText, Group};
use typed_builder::TypedBuilder;

use crate::S3Config;

/// The server config's `storage` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct Config {
    /// Selects `local` (default) or `s3`.
    pub blob_store: BlobStoreKind,
    /// Unset, the local key provider refuses its first call.
    pub key_file: Option<PathBuf>,
    /// Unset, the server uses `blobs` in its data directory.
    pub path: Option<PathBuf>,
    #[builder(default = "lorebay".to_owned())]
    pub root: String,
    /// The `storage.s3.*` keys.
    pub s3: S3Config,
}

/// The `history.advanced.deletion_late` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct DeletionLateConfig {
    /// How far past due an hour-class deletion is logged, `5m` to `2h`; `30m` by default.
    pub first: Option<DurationText>,
    /// How far past due a day-class deletion is logged, `3h` to `48h`; `12h` by default.
    pub urgent: Option<DurationText>,
}

/// How far past due a deletion is when the log warns of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeletionLate {
    #[builder(default = Duration::from_secs(30 * 60))]
    pub first: Duration,
    #[builder(default = Duration::from_secs(12 * 60 * 60))]
    pub urgent: Duration,
}

impl Default for DeletionLate {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl DeletionLateConfig {
    /// Checks the keys through the `history.advanced` group.
    pub fn check(&self, advanced: &mut Group<'_>) -> DeletionLate {
        let defaults = DeletionLate::default();
        let mut late = advanced.group("deletion_late");
        let first = late.duration(
            "first",
            self.first.as_ref(),
            defaults.first,
            Duration::from_secs(5 * 60)..=Duration::from_secs(2 * 3_600),
        );
        let urgent = late.duration(
            "urgent",
            self.urgent.as_ref(),
            defaults.urgent,
            Duration::from_secs(3 * 3_600)..=Duration::from_secs(48 * 3_600),
        );
        DeletionLate {
            first: first.value,
            urgent: urgent.value,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlobStoreKind {
    #[default]
    Local,
    S3,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

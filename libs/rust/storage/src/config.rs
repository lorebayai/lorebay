use serde::Deserialize;
use std::path::PathBuf;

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

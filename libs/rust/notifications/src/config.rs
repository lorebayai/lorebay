use std::collections::BTreeMap;

use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// The default digest hour in the reader's time zone.
pub const DEFAULT_DIGEST_HOUR: u8 = 8;

/// The server config's `notifications` section.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// Unsubscribe signing keys by key ID, each base64url of at least 32 bytes. New links use the highest ID.
    #[builder(default = BTreeMap::new())]
    pub unsubscribe_keys: BTreeMap<u8, Secret<String>>,
}

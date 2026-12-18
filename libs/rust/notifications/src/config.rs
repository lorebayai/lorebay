use std::collections::BTreeMap;
use std::time::Duration;

use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::DEFAULT_DIGEST_TIMER;

/// The default digest hour in the reader's time zone.
pub const DEFAULT_DIGEST_HOUR: u8 = 8;

/// The configured digest timer interval shared through startup parts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DigestTimer(pub Duration);

impl Default for DigestTimer {
    fn default() -> Self {
        Self(DEFAULT_DIGEST_TIMER)
    }
}

/// The server config's `notifications` section.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// Unsubscribe signing keys by key ID, each base64url of at least 32 bytes. New links use the highest ID.
    #[builder(default = BTreeMap::new())]
    pub unsubscribe_keys: BTreeMap<u8, Secret<String>>,
}

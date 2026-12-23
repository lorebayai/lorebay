use std::num::NonZeroU32;

use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `core` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The finding entries a goal check shows; a run of failures counts as one.
    #[builder(default = DEFAULT_CHECK_FINDINGS_SHOWN)]
    pub check_findings_shown: NonZeroU32,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_CHECK_FINDINGS_SHOWN: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);

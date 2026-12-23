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
    /// The old slugs a namespace keeps. Lowering it frees none; a namespace at or past it adds none.
    #[builder(default = DEFAULT_KEPT_SLUGS_MAX)]
    pub kept_slugs_max: NonZeroU32,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_CHECK_FINDINGS_SHOWN: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
const DEFAULT_KEPT_SLUGS_MAX: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);

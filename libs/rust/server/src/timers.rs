use serde::Deserialize;
use typed_builder::TypedBuilder;

/// Empty `timers` section kept so deprecated `timers.<name>` keys report their full name.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
pub struct Timers {}

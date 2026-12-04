use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// The server config's `live` section.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[serde(default)]
pub struct Config {}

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
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[builder(default = LiveBusBackend::InProcess)]
    pub bus: LiveBusBackend,
}

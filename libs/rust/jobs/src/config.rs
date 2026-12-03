use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `jobs` section.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    #[builder(default = LeaseBackend::default())]
    pub leases: LeaseBackend,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LeaseBackend {
    #[default]
    InProcess,
    Postgres,
}

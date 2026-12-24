use std::net::IpAddr;
use std::ops::RangeInclusive;
use std::str::FromStr;

use ipnet::{AddrParseError, IpNet};
use lorebay_config::{SectionsError, comma_list};
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

/// The server config's `http` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// Proxies and networks whose forwarded hops name the client; a bare address is its own /32 or /128.
    #[builder(default = Vec::new())]
    #[serde(deserialize_with = "trusted_proxy_list")]
    pub trusted_proxies: Vec<IpNet>,
    /// The `Accept-Language` entries read from a request, from 1 to 100.
    #[builder(default = DEFAULT_ACCEPT_LANGUAGE_ENTRIES)]
    pub accept_language_entries: usize,
}

impl Config {
    /// Refuses a value out of its range, naming its key.
    pub fn validate(&self) -> Result<(), SectionsError> {
        if !ACCEPT_LANGUAGE_ENTRIES_RANGE.contains(&self.accept_language_entries) {
            return Err(SectionsError::Invalid {
                key: "http.accept_language_entries".into(),
                reason: "expected a whole number from 1 to 100".into(),
            });
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

// Browsers send a handful; the cap bounds the work one header can ask for.
const DEFAULT_ACCEPT_LANGUAGE_ENTRIES: usize = 10;
const ACCEPT_LANGUAGE_ENTRIES_RANGE: RangeInclusive<usize> = 1..=100;

struct ProxyNetwork(IpNet);

impl FromStr for ProxyNetwork {
    type Err = AddrParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value
            .parse::<IpAddr>()
            .map(IpNet::from)
            .or_else(|_| value.parse())
            .map(Self)
    }
}

fn trusted_proxy_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<IpNet>, D::Error> {
    comma_list::<_, ProxyNetwork>(deserializer)
        .map(|networks| networks.into_iter().map(|network| network.0).collect())
}

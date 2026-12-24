use std::net::IpAddr;
use std::ops::RangeInclusive;
use std::str::FromStr;

use ipnet::{AddrParseError, IpNet};
use lorebay_config::{Group, comma_list};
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
    /// The `Accept-Language` entries read from a request, from 1 to 100; 10 by default.
    #[builder(default = None)]
    pub accept_language_entries: Option<usize>,
}

impl Config {
    /// The `Accept-Language` entries read from a request: the number set, or the default.
    #[must_use]
    pub fn accept_language_entries(&self) -> usize {
        self.accept_language_entries
            .unwrap_or(DEFAULT_ACCEPT_LANGUAGE_ENTRIES)
    }

    /// Reports a number out of its range through `group`.
    pub fn check(&self, group: &mut Group<'_>) {
        group.count(
            "accept_language_entries",
            self.accept_language_entries,
            DEFAULT_ACCEPT_LANGUAGE_ENTRIES,
            ACCEPT_LANGUAGE_ENTRIES_RANGE,
        );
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

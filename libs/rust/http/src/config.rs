use std::net::IpAddr;
use std::str::FromStr;

use ipnet::{AddrParseError, IpNet};
use lorebay_config::comma_list;
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

/// The server config's `http` section.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// Proxies and networks whose forwarded hops name the client; a bare address is its own /32 or /128.
    #[builder(default = Vec::new())]
    #[serde(deserialize_with = "trusted_proxy_list")]
    pub trusted_proxies: Vec<IpNet>,
}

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

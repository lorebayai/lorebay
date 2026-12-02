use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use typed_builder::TypedBuilder;

/// The server config's `server` section.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// The address the public listener binds.
    #[builder(default = DEFAULT_BIND)]
    pub bind: SocketAddr,
}

/// The server's config: one section per crate that reads config.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct ServerConfig {
    pub audit: lorebay_audit::Config,
    pub auth: lorebay_auth::Config,
    pub core: lorebay_core::Config,
    pub http: lorebay_http::Config,
    pub jobs: lorebay_jobs::Config,
    pub live: lorebay_live::Config,
    pub notifications: lorebay_notifications::Config,
    pub renderer: lorebay_renderer::Config,
    pub server: Config,
    pub storage: lorebay_storage::Config,
}

impl Default for Config {
    fn default() -> Self {
        Self { bind: DEFAULT_BIND }
    }
}

const DEFAULT_BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);

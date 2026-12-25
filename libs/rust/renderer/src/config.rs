use lorebay_config::{DurationText, Group};
use lorebay_types::{Secret, parse_http_origin};
use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::Url;

#[cfg(feature = "sidecar")]
pub use sidecar::*;

/// The server config's `previews` section.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Config {
    /// 64 lowercase hexadecimal characters used to sign preview grant tokens.
    pub grant_key: Option<Secret<String>>,
    /// Previous 64-character lowercase hexadecimal grant signing key accepted during rotation.
    pub grant_key_previous: Option<Secret<String>>,
    /// The renderer sidecar's HTTP(S) origin. Without it no rich preview is made.
    pub renderer_url: Option<Url>,
    /// The HTTP(S) origin the sidecar reads files from; unset, the Render listener's own address.
    pub render_source_url: Option<Url>,
    /// How often an open tab page renews its grant, `1s` to `59s`; `30s` by default.
    pub tab_renewed_every: Option<DurationText>,
}

impl Config {
    /// Checks `renderer_url` and `render_source_url` through `group`.
    pub fn check(&self, group: &mut Group<'_>) {
        for (key, url) in [
            ("renderer_url", &self.renderer_url),
            ("render_source_url", &self.render_source_url),
        ] {
            if let Some(url) = url
                && parse_http_origin(url.as_str()).is_none()
            {
                group.refuse(
                    key,
                    "an HTTP(S) origin without credentials, path, query or fragment",
                );
            }
        }
    }
}

#[cfg(feature = "sidecar")]
mod sidecar {
    use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

    use serde::{Deserialize, Serialize};
    use thiserror::Error;
    use typed_builder::TypedBuilder;

    /// Configuration for the renderer sidecar.
    #[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
    #[serde(default)]
    #[builder(field_defaults(setter(into)))]
    pub struct SidecarConfig {
        /// Defaults to `0.0.0.0:8080`.
        #[builder(default = DEFAULT_LISTEN_ADDRESS)]
        pub listen_address: SocketAddr,
        #[builder(default = SandboxConfig::default())]
        pub sandbox: SandboxConfig,
    }

    /// The sidecar's `sandbox` section.
    #[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
    #[serde(default)]
    #[builder(field_defaults(setter(into)))]
    pub struct SandboxConfig {
        #[builder(default = SandboxRuntime::Runsc)]
        pub runtime: SandboxRuntime,
        /// Set only by a local stack or a CI runner with no `runsc`.
        #[builder(default = false)]
        pub compose_stack: bool,
        /// The image each sandbox runs as `lorebay-renderer convert`.
        #[builder(default = DEFAULT_IMAGE.to_owned())]
        pub image: String,
        /// A Docker Engine API address, `unix://<path>` or `http://<host>:<port>`.
        #[builder(default = DEFAULT_DOCKER_HOST.to_owned())]
        pub docker_host: String,
        /// Sandboxes one replica runs at once. A job past them receives `render.busy`.
        #[builder(default = DEFAULT_MAX_CONCURRENT)]
        pub max_concurrent: usize,
    }

    #[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
    #[serde(rename_all = "lowercase")]
    pub enum SandboxRuntime {
        Runc,
        #[default]
        Runsc,
    }

    #[derive(Debug, Error)]
    pub enum SidecarError {
        #[error("sandbox.max_concurrent must be at least 1")]
        NoSandboxes,
        #[error("sandbox.runtime is runc, which needs sandbox.compose_stack set to true")]
        RuncOutsideComposeStack,
    }

    impl Default for SidecarConfig {
        fn default() -> Self {
            Self::builder().build()
        }
    }

    impl SidecarConfig {
        /// Refuses a zero capacity or `runc` outside a compose stack.
        pub fn check(&self) -> Result<(), SidecarError> {
            if self.sandbox.runtime == SandboxRuntime::Runc && !self.sandbox.compose_stack {
                return Err(SidecarError::RuncOutsideComposeStack);
            }
            if self.sandbox.max_concurrent == 0 {
                return Err(SidecarError::NoSandboxes);
            }
            Ok(())
        }
    }

    impl Default for SandboxConfig {
        fn default() -> Self {
            Self::builder().build()
        }
    }

    impl SandboxRuntime {
        pub(crate) fn name(self) -> &'static str {
            match self {
                Self::Runc => "runc",
                Self::Runsc => "runsc",
            }
        }
    }

    const DEFAULT_DOCKER_HOST: &str = "unix:///var/run/docker.sock";
    const DEFAULT_IMAGE: &str = "lorebay-renderer:latest";
    const DEFAULT_LISTEN_ADDRESS: SocketAddr =
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 8080));
    const DEFAULT_MAX_CONCURRENT: usize = 4;
}

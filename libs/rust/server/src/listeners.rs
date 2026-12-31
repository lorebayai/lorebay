use std::net::SocketAddr;

use anyhow::{Context, Result};
use axum::Router;
use lorebay_http::{ConnectionLimits, HttpSettings, ListenerKind, serve};
use lorebay_jobs::ProcessRole;
use tokio::net::TcpListener;
use tokio::sync::watch;
use typed_builder::TypedBuilder;

use crate::router::Routers;
use crate::{ServerConfig, ServerError};

/// Pre-bound TCP listeners for the configured process roles.
#[derive(Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ServerListeners {
    /// Required for `Serve` and absent otherwise.
    #[builder(default = None)]
    pub public: Option<TcpListener>,
    /// Required for every role. A `Work`-only process serves only health routes here.
    pub internal: TcpListener,
    /// Required for `Work` and absent otherwise.
    #[builder(default = None)]
    pub render: Option<TcpListener>,
}

impl ServerListeners {
    pub(crate) async fn bind(config: &ServerConfig) -> Result<Self> {
        let internal = config
            .internal_listen_address
            .context("missing internal_listen_address")?;
        let render = if config.roles.contains(&ProcessRole::Work) {
            Some(
                config
                    .render_listen_address
                    .context("missing render_listen_address")?,
            )
        } else {
            None
        };
        let public = if config.roles.contains(&ProcessRole::Serve) {
            Some(bind(config.listen_address, "listen_address").await?)
        } else {
            None
        };
        Ok(Self {
            public,
            internal: bind(internal, "internal_listen_address").await?,
            render: match render {
                Some(address) => Some(bind(address, "render_listen_address").await?),
                None => None,
            },
        })
    }

    pub(crate) fn validate(&self, roles: &[ProcessRole]) -> Result<(), ServerError> {
        match (roles.contains(&ProcessRole::Serve), self.public.is_some()) {
            (true, false) => {
                return Err(ServerError::MissingListener {
                    listener: "public",
                    role: ProcessRole::Serve,
                });
            }
            (false, true) => {
                return Err(ServerError::UnexpectedListener {
                    listener: "public",
                    role: ProcessRole::Serve,
                });
            }
            _ => {}
        }
        match (roles.contains(&ProcessRole::Work), self.render.is_some()) {
            (true, false) => Err(ServerError::MissingListener {
                listener: "render",
                role: ProcessRole::Work,
            }),
            (false, true) => Err(ServerError::UnexpectedListener {
                listener: "render",
                role: ProcessRole::Work,
            }),
            _ => Ok(()),
        }
    }

    pub(crate) fn addresses(&self) -> Result<BoundAddresses> {
        Ok(BoundAddresses {
            public: self
                .public
                .as_ref()
                .map(TcpListener::local_addr)
                .transpose()?,
            internal: self.internal.local_addr()?,
            render: self
                .render
                .as_ref()
                .map(TcpListener::local_addr)
                .transpose()?,
        })
    }

    pub(crate) async fn serve(
        self,
        routers: Routers,
        stopped: watch::Receiver<bool>,
        http: HttpSettings,
    ) -> Result<()> {
        let limits = ConnectionLimits::builder()
            .accept_retry(http.limits.accept_retry)
            .total(http.connections_at_once)
            .health_only(http.connections_at_once / HEALTH_CONNECTION_SHARE)
            .head_timeout(http.limits.body_time)
            .health_head_timeout(http.readiness_timeout)
            .build();
        let render = ConnectionLimits {
            health_only: 0,
            ..limits
        };
        tokio::try_join!(
            serve_optional(
                self.public,
                routers.public,
                stopped.clone(),
                ListenerKind::Public,
                limits
            ),
            serve(
                self.internal,
                routers.internal,
                stopped.clone(),
                ListenerKind::Internal,
                limits
            ),
            serve_optional(
                self.render,
                routers.render,
                stopped,
                ListenerKind::Render,
                render
            ),
        )?;
        Ok(())
    }
}

pub(crate) struct BoundAddresses {
    public: Option<SocketAddr>,
    internal: SocketAddr,
    pub(crate) render: Option<SocketAddr>,
}

impl BoundAddresses {
    pub(crate) fn log(&self) {
        tracing::info!(
            listen_address = self.public.map(|address| address.to_string()),
            internal_listen_address = %self.internal,
            render_listen_address = self.render.map(|address| address.to_string()),
            "listening"
        );
    }
}

const HEALTH_CONNECTION_SHARE: usize = 16;

async fn bind(address: SocketAddr, key: &str) -> Result<TcpListener> {
    TcpListener::bind(address)
        .await
        .with_context(|| format!("cannot bind {key} to {address}"))
}

async fn serve_optional(
    listener: Option<TcpListener>,
    router: Router,
    stopped: watch::Receiver<bool>,
    kind: ListenerKind,
    limits: ConnectionLimits,
) -> Result<()> {
    if let Some(listener) = listener {
        serve(listener, router, stopped, kind, limits).await?;
    }
    Ok(())
}

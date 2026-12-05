use std::net::SocketAddr;

use anyhow::{Context, Result};
use axum::Router;
use lorebay_http::serve;
use lorebay_jobs::ProcessRole;
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::ServerConfig;
use crate::router::Routers;

pub(crate) struct Listeners {
    public: Option<TcpListener>,
    internal: TcpListener,
    render: Option<TcpListener>,
}

impl Listeners {
    pub async fn bind(config: &ServerConfig) -> Result<Self> {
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

    pub fn log_addresses(&self) -> Result<()> {
        let public = self
            .public
            .as_ref()
            .map(TcpListener::local_addr)
            .transpose()?;
        let render = self
            .render
            .as_ref()
            .map(TcpListener::local_addr)
            .transpose()?;
        tracing::info!(
            listen_address = public.map(|address| address.to_string()),
            internal_listen_address = %self.internal.local_addr()?,
            render_listen_address = render.map(|address| address.to_string()),
            "listening"
        );
        Ok(())
    }

    pub async fn serve(self, routers: Routers, stopped: watch::Receiver<bool>) -> Result<()> {
        tokio::try_join!(
            serve_optional(self.public, routers.public, stopped.clone()),
            serve(self.internal, routers.internal, stopped.clone()),
            serve_optional(self.render, routers.render, stopped),
        )?;
        Ok(())
    }
}

async fn bind(address: SocketAddr, key: &str) -> Result<TcpListener> {
    TcpListener::bind(address)
        .await
        .with_context(|| format!("cannot bind {key} to {address}"))
}

async fn serve_optional(
    listener: Option<TcpListener>,
    router: Router,
    stopped: watch::Receiver<bool>,
) -> Result<()> {
    if let Some(listener) = listener {
        serve(listener, router, stopped).await?;
    }
    Ok(())
}

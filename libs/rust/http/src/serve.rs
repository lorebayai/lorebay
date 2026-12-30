use std::net::SocketAddr;
use std::time::Duration;

use crate::ListenerKind;
use crate::admission::capacity_warning;
use crate::capacity::{
    DEFAULT_ACCEPT_RETRY, DEFAULT_BODY_TIME, DEFAULT_CONNECTIONS_AT_ONCE, DEFAULT_READINESS_TIMEOUT,
};
use crate::observe::ActiveCount;
use anyhow::Result;
use axum::middleware::AddExtension;
use axum::{Extension, Router};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use opentelemetry::{KeyValue, global};
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::sleep;
use tower::Layer;
use typed_builder::TypedBuilder;

/// Connection budget and request-head deadlines for one listener.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConnectionLimits {
    #[builder(default = DEFAULT_ACCEPT_RETRY)]
    pub accept_retry: Duration,
    #[builder(default = DEFAULT_CONNECTIONS_AT_ONCE)]
    pub total: usize,
    /// Reserved connections answer one health probe or busy refusal, then close.
    #[builder(default = 0)]
    pub health_only: usize,
    #[builder(default = DEFAULT_BODY_TIME)]
    pub head_timeout: Duration,
    #[builder(default = DEFAULT_READINESS_TIMEOUT)]
    pub health_head_timeout: Duration,
}

impl Default for ConnectionLimits {
    fn default() -> Self {
        Self::builder().build()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ConnectionMode {
    HealthOnly,
    Normal,
}

/// Adds the peer `SocketAddr` extension and drains open connections when `stopped` changes.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    mut stopped: watch::Receiver<bool>,
    kind: ListenerKind,
    limits: ConnectionLimits,
) -> Result<()> {
    let mut connections = JoinSet::new();
    let places = Arc::new(Semaphore::new(limits.total));
    let active = global::meter("lorebay-http")
        .i64_up_down_counter("lorebay.http.active_connections")
        .with_unit("{connection}")
        .build();
    loop {
        tokio::select! {
            biased;
            _ = stopped.changed() => break,
            Some(result) = connections.join_next() => {
                if let Err(error) = result {
                    tracing::error!(%error, "HTTP connection task failed");
                }
            },
            result = async {
                let permit = places.clone().acquire_owned().await?;
                let accepted = listener.accept().await;
                Ok::<_, anyhow::Error>((permit, accepted))
            } => {
                let (permit, result) = result?;
                match result {
                    Ok((stream, peer)) => {
                        // Not `Router::layer`: an open connection should cost little memory.
                        let mode = if places.available_permits() < limits.health_only { ConnectionMode::HealthOnly } else { ConnectionMode::Normal };
                        if mode == ConnectionMode::HealthOnly || places.available_permits() == 0 {
                            capacity_warning("capacity.connections_at_once");
                        }
                        let connection_router = Extension(mode).layer(Extension(peer).layer(router.clone()));
                        let stopped = stopped.clone();
                        let active = ActiveCount::new(active.clone(), vec![KeyValue::new("listener", kind.label())]);
                        connections.spawn(async move {
                            let _permit = permit;
                            let _active = active;
                            serve_connection(stream, connection_router, stopped, (limits, mode)).await;
                        });
                    },
                    Err(error) => {
                        tracing::error!(%error, "could not accept HTTP connection");
                        sleep(limits.accept_retry).await;
                    },
                }
            },
        }
    }
    drop(listener);
    while let Some(result) = connections.join_next().await {
        if let Err(error) = result {
            tracing::error!(%error, "HTTP connection task failed during shutdown");
        }
    }
    Ok(())
}

async fn serve_connection(
    stream: TcpStream,
    router: AddExtension<AddExtension<Router, SocketAddr>, ConnectionMode>,
    mut stopped: watch::Receiver<bool>,
    (limits, mode): (ConnectionLimits, ConnectionMode),
) {
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(if mode == ConnectionMode::HealthOnly {
            limits.health_head_timeout
        } else {
            limits.head_timeout
        })
        .keep_alive(mode == ConnectionMode::Normal)
        .serve_connection(TokioIo::new(stream), TowerToHyperService::new(router));
    tokio::pin!(connection);
    let result = tokio::select! {
        result = &mut connection => result,
        _ = stopped.changed() => {
            connection.as_mut().graceful_shutdown();
            connection.await
        },
    };
    if result.is_err() {
        tracing::debug!("HTTP connection closed before completing its exchange");
    }
}

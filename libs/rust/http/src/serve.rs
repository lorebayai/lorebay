use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Result;
use axum::middleware::AddExtension;
use axum::{Extension, Router};
use hyper::server::conn::http1;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::sleep;
use tower::Layer;

/// Adds the peer `SocketAddr` extension and drains open connections when `stopped` changes.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    mut stopped: watch::Receiver<bool>,
) -> Result<()> {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = stopped.changed() => break,
            Some(result) = connections.join_next() => {
                if let Err(error) = result {
                    tracing::error!(%error, "HTTP connection task failed");
                }
            },
            result = listener.accept() => {
                match result {
                    Ok((stream, peer)) => {
                        // Not `Router::layer`: an open connection should cost little memory.
                        let connection_router = Extension(peer).layer(router.clone());
                        connections.spawn(serve_connection(stream, connection_router, stopped.clone()));
                    },
                    Err(error) => {
                        tracing::error!(%error, "could not accept HTTP connection");
                        sleep(ACCEPT_RETRY_DELAY).await;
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
    router: AddExtension<Router, SocketAddr>,
    mut stopped: watch::Receiver<bool>,
) {
    let connection = http1::Builder::new()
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

const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

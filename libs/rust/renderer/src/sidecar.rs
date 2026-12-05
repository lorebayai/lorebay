use anyhow::{Context, Result};
use lorebay_http::serve;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use typed_builder::TypedBuilder;

use crate::capacity::Capacity;
use crate::sandbox::DockerSandboxes;
use crate::source::HttpSources;
use crate::{SidecarConfig, api, sweeper};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ServiceState {
    pub(crate) capacity: Capacity,
    pub(crate) sandboxes: DockerSandboxes,
    pub(crate) sources: HttpSources,
    pub(crate) shutdown: CancellationToken,
}

/// Serves renders and removes orphaned sandboxes until shutdown.
pub async fn serve_sidecar(
    config: SidecarConfig,
    listener: TcpListener,
    shutdown: watch::Receiver<bool>,
) -> Result<()> {
    config.check()?;
    if *shutdown.borrow() {
        return Ok(());
    }
    let stop = CancellationToken::new();
    let sandboxes = DockerSandboxes::connect(&config.sandbox, stop.clone())
        .context("sandbox.docker_host is unusable")?;
    let mut startup_shutdown = shutdown.clone();
    tokio::select! {
        biased;
        _ = startup_shutdown.changed() => return Ok(()),
        () = sandboxes.check() => {},
    }
    let state = ServiceState::builder()
        .capacity(Capacity::new(config.sandbox.max_concurrent)?)
        .sandboxes(sandboxes.clone())
        .sources(HttpSources::new().context("the render source client could not start")?)
        .shutdown(stop.clone())
        .build();
    let _stop_on_drop = stop.clone().drop_guard();
    let sweep = tokio::spawn(sweeper::run(sandboxes.clone(), stop.clone()));
    let stopper = tokio::spawn(stop_on(shutdown.clone(), stop.clone()));
    let served = serve(listener, api::router(state), shutdown).await;
    stop.cancel();
    stopper.abort();
    let swept = sweep.await;
    sandboxes.wait_for_removals().await;
    swept.context("the sandbox sweeper stopped early")?;
    served
}

async fn stop_on(mut shutdown: watch::Receiver<bool>, stop: CancellationToken) {
    tokio::select! {
        _ = shutdown.changed() => stop.cancel(),
        () = stop.cancelled() => {},
    }
}

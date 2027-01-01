use anyhow::{Context, Result};
use lorebay_http::{ConnectionLimits, ListenerKind, serve};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use typed_builder::TypedBuilder;

use crate::capacity::Capacity;
use crate::config::LimitSettings;
use crate::job::ConvertLimits;
use crate::metrics::RenderMetrics;
use crate::sandbox::DockerSandboxes;
use crate::source::HttpSources;
use crate::{SidecarSettings, api, sweeper};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ServiceState {
    pub(crate) capacity: Capacity,
    pub(crate) sandboxes: DockerSandboxes,
    pub(crate) sources: HttpSources,
    pub(crate) limits: LimitSettings,
    pub(crate) convert_limits: ConvertLimits,
    pub(crate) metrics: RenderMetrics,
    pub(crate) shutdown: CancellationToken,
}

/// Serves renders and removes orphaned sandboxes until shutdown.
pub async fn serve_sidecar(
    settings: SidecarSettings,
    listener: TcpListener,
    shutdown: watch::Receiver<bool>,
) -> Result<()> {
    if *shutdown.borrow() {
        return Ok(());
    }
    let stop = CancellationToken::new();
    let metrics = RenderMetrics::new();
    let sandboxes = DockerSandboxes::connect(&settings.sandbox, stop.clone(), metrics.clone())
        .context("sandbox.docker_host is unusable")?;
    let mut startup_shutdown = shutdown.clone();
    tokio::select! {
        biased;
        _ = startup_shutdown.changed() => return Ok(()),
        () = sandboxes.check() => {},
    }
    let state = ServiceState::builder()
        .capacity(Capacity::new(settings.sandbox.max_concurrent))
        .sandboxes(sandboxes.clone())
        .sources(
            HttpSources::new(&settings.limits)
                .context("the render source client could not start")?,
        )
        .limits(settings.limits)
        .convert_limits(ConvertLimits::new(&settings))
        .metrics(metrics)
        .shutdown(stop.clone())
        .build();
    let _stop_on_drop = stop.clone().drop_guard();
    let sweep = tokio::spawn(sweeper::run(
        sandboxes.clone(),
        settings.sandbox.sweep_every,
        stop.clone(),
    ));
    let stopper = tokio::spawn(stop_on(shutdown.clone(), stop.clone()));
    let served = serve(
        listener,
        api::router(state),
        shutdown,
        ListenerKind::Render,
        ConnectionLimits::default(),
    )
    .await;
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

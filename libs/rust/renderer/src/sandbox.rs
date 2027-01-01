use std::collections::HashMap;
use std::future::ready;
use std::mem::take;
use std::pin::pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bollard::Docker;
use bollard::container::LogOutput;
use bollard::errors::Error as DockerError;
use bollard::models::{ContainerCreateBody, HostConfig, HostConfigLogConfig};
use bollard::query_parameters::{
    AttachContainerOptionsBuilder, CreateContainerOptionsBuilder, ListContainersOptionsBuilder,
    RemoveContainerOptionsBuilder,
};
use futures_util::{FutureExt, StreamExt};
use tokio::runtime::Handle;
use tokio::sync::OwnedSemaphorePermit;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tokio_util::task::task_tracker::TaskTrackerToken;
use tracing::{error, warn};
use uuid::Uuid;

use crate::config::{SandboxRuntime, SandboxSettings};
use crate::metrics::{ActiveSandbox, RenderMetrics};
use crate::runtime::{BoxError, SandboxRun};

/// Runs each job's sandbox as a container through the Docker Engine API.
#[derive(Clone, Debug)]
pub(crate) struct DockerSandboxes {
    cleanup: TaskTracker,
    docker: Docker,
    metrics: RenderMetrics,
    settings: SandboxSettings,
    shutdown: CancellationToken,
}

/// Removes its sandbox when dropped, then returns its capacity slot.
pub(crate) struct Removal {
    docker: Docker,
    id: String,
    runtime: Handle,
    resources: Option<(OwnedSemaphorePermit, TaskTrackerToken, ActiveSandbox)>,
    shutdown: CancellationToken,
    shutdown_timeout: Duration,
    retry: Duration,
}

impl DockerSandboxes {
    pub(crate) fn connect(
        settings: &SandboxSettings,
        shutdown: CancellationToken,
        metrics: RenderMetrics,
    ) -> Result<Self, DockerError> {
        Ok(Self {
            cleanup: TaskTracker::new(),
            docker: Docker::connect_with_host(&settings.docker_host)?,
            metrics,
            settings: settings.clone(),
            shutdown,
        })
    }

    pub(crate) async fn check(&self) {
        if self.settings.runtime == SandboxRuntime::Runc {
            error!(
                key = "sandbox.runtime",
                "sandboxes run under runc, outside gVisor; only the compose stack may"
            );
        }
        if !matches!(
            timeout(self.settings.docker_timeout, self.docker.ping()).await,
            Ok(Ok(_))
        ) {
            error!(
                key = "sandbox.docker_host",
                "Docker is unreachable; renders fail until it answers"
            );
            return;
        }
        let image = self.docker.inspect_image(&self.settings.image);
        if !matches!(
            timeout(self.settings.docker_timeout, image).await,
            Ok(Ok(_))
        ) {
            error!(
                key = "sandbox.image",
                "could not inspect the sandbox image; renders fail until it is available"
            );
        }
    }

    pub(crate) fn log_runtime(&self, attempt_id: Uuid) {
        if self.settings.runtime == SandboxRuntime::Runc {
            error!(%attempt_id, "this sandbox runs under runc, outside gVisor");
        }
    }

    /// Removes every sandbox, of any replica sharing this engine, created more than `age` ago.
    pub(crate) async fn remove_older_than(&self, age: Duration) -> Result<(), DockerError> {
        let filters = HashMap::from([("label", vec![SANDBOX_LABEL])]);
        let options = ListContainersOptionsBuilder::new()
            .all(true)
            .filters(&filters)
            .build();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let cutoff = i64::try_from(now.saturating_sub(age.as_secs())).unwrap_or(i64::MAX);
        for container in self.docker.list_containers(Some(options)).await? {
            if let (Some(id), Some(created)) = (container.id, container.created)
                && created < cutoff
            {
                warn!(container = %id, "removing an orphaned sandbox");
                match remove(&self.docker, &id).await {
                    Ok(()) => self.metrics.orphan_removed(),
                    Err(error) => {
                        warn!(%error, container = %id, "could not remove an orphaned sandbox")
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn start(
        &self,
        attempt_id: Uuid,
        slot: OwnedSemaphorePermit,
    ) -> Result<SandboxRun, BoxError> {
        let removal = self.create(attempt_id, slot).await?;
        let options = AttachContainerOptionsBuilder::new()
            .stdin(true)
            .stdout(true)
            .stream(true)
            .build();
        let attached = self
            .docker
            .attach_container(&removal.id, Some(options))
            .await?;
        self.docker.start_container(&removal.id, None).await?;
        let docker = self.docker.clone();
        let id = removal.id.clone();
        let output = attached.output.filter_map(|item| {
            ready(match item {
                Ok(LogOutput::StdOut { message } | LogOutput::Console { message }) => {
                    Some(Ok(message))
                }
                Ok(LogOutput::StdErr { .. } | LogOutput::StdIn { .. }) => None,
                Err(error) => Some(Err(BoxError::from(error))),
            })
        });
        Ok(SandboxRun {
            input: attached.input,
            output: output.boxed(),
            exit: async move { exit_code(&docker, &id).await }.boxed(),
            removal,
        })
    }

    pub(crate) async fn wait_for_removals(&self) {
        self.cleanup.close();
        self.cleanup.wait().await;
    }

    async fn create(
        &self,
        attempt_id: Uuid,
        slot: OwnedSemaphorePermit,
    ) -> Result<Removal, DockerError> {
        let name = format!("{SANDBOX_NAME_PREFIX}{}", Uuid::now_v7());
        let options = CreateContainerOptionsBuilder::new().name(&name).build();
        // A failed or cancelled create drops its slot before any start, and the sweep removes any late stopped container.
        let created = self
            .docker
            .create_container(Some(options), self.spec(attempt_id))
            .await?;
        Ok(Removal {
            docker: self.docker.clone(),
            id: created.id,
            runtime: Handle::current(),
            resources: Some((
                slot,
                self.cleanup.token(),
                ActiveSandbox::new(self.metrics.clone()),
            )),
            shutdown: self.shutdown.clone(),
            shutdown_timeout: self.settings.docker_timeout,
            retry: self.settings.docker_retry,
        })
    }

    fn spec(&self, attempt_id: Uuid) -> ContainerCreateBody {
        let memory = i64::try_from(self.settings.memory).unwrap_or(i64::MAX);
        let scratch_mount = format!(
            "rw,noexec,nosuid,nodev,size={},mode=1777",
            self.settings.scratch
        );
        ContainerCreateBody {
            image: Some(self.settings.image.clone()),
            cmd: Some(vec![CONVERT.into()]),
            user: Some(SANDBOX_USER.into()),
            env: Some(SCRATCH_ENV.iter().map(|entry| (*entry).into()).collect()),
            working_dir: Some(SCRATCH.into()),
            labels: Some(HashMap::from([(
                SANDBOX_LABEL.into(),
                attempt_id.to_string(),
            )])),
            open_stdin: Some(true),
            stdin_once: Some(true),
            attach_stdin: Some(true),
            attach_stdout: Some(true),
            attach_stderr: Some(false),
            tty: Some(false),
            host_config: Some(HostConfig {
                runtime: Some(self.settings.runtime.name().into()),
                // The converter reads only its stdin, so a hostile file reaches nothing.
                network_mode: Some(NO_NETWORK.into()),
                readonly_rootfs: Some(true),
                nano_cpus: Some(i64::from(self.settings.cpus) * NANOS_PER_CPU),
                // The memory cgroup charges the scratch tmpfs, which leaves the converter the rest.
                memory: Some(memory),
                memory_swap: Some(memory),
                tmpfs: Some(HashMap::from([(SCRATCH.into(), scratch_mount)])),
                cap_drop: Some(vec![ALL_CAPABILITIES.into()]),
                security_opt: Some(vec![NO_NEW_PRIVILEGES.into()]),
                pids_limit: Some(self.settings.processes),
                log_config: Some(HostConfigLogConfig {
                    typ: Some(NO_LOGS.into()),
                    config: None,
                }),
                ..HostConfig::default()
            }),
            ..ContainerCreateBody::default()
        }
    }
}

impl Drop for Removal {
    fn drop(&mut self) {
        let docker = self.docker.clone();
        let id = take(&mut self.id);
        let resources = self.resources.take();
        let shutdown = self.shutdown.clone();
        let (shutdown_timeout, retry) = (self.shutdown_timeout, self.retry);
        self.runtime.spawn(async move {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => {
                    match timeout(shutdown_timeout, remove(&docker, &id)).await {
                        Ok(Ok(())) => {},
                        Ok(Err(error)) => warn!(%error, container = %id, "could not remove a sandbox; the sweep will"),
                        Err(_) => warn!(container = %id, "sandbox removal timed out; the sweep will"),
                    }
                },
                () = remove_until_done(&docker, &id, retry) => {},
            }
            drop(resources);
        });
    }
}

const ALL_CAPABILITIES: &str = "ALL";
const CONVERT: &str = "convert";
const NANOS_PER_CPU: i64 = 1_000_000_000;
const NO_LOGS: &str = "none";
const NO_NETWORK: &str = "none";
const NO_NEW_PRIVILEGES: &str = "no-new-privileges";
const NOT_FOUND: u16 = 404;
const SANDBOX_LABEL: &str = "lorebay.renderer.sandbox";
const SANDBOX_NAME_PREFIX: &str = "lorebay-renderer-";
const SANDBOX_USER: &str = "65532:65532";
const SCRATCH: &str = "/scratch";
const SCRATCH_ENV: [&str; 2] = ["HOME=/scratch", "TMPDIR=/scratch"];

async fn exit_code(docker: &Docker, id: &str) -> Result<i64, BoxError> {
    let mut wait = pin!(docker.wait_container(id, None));
    match wait.next().await {
        Some(Ok(response)) => Ok(response.status_code),
        Some(Err(DockerError::DockerContainerWaitError { code, .. })) => Ok(code),
        Some(Err(error)) => Err(error.into()),
        None => Err("Docker ended the wait with no exit code".into()),
    }
}

async fn remove(docker: &Docker, id: &str) -> Result<(), DockerError> {
    let options = RemoveContainerOptionsBuilder::new()
        .force(true)
        .v(true)
        .build();
    match docker.remove_container(id, Some(options)).await {
        Err(DockerError::DockerResponseServerError {
            status_code: NOT_FOUND,
            ..
        })
        | Ok(()) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn remove_until_done(docker: &Docker, id: &str, retry: Duration) {
    while let Err(error) = remove(docker, id).await {
        warn!(%error, container = %id, "could not remove a sandbox");
        sleep(retry).await;
    }
}

use std::net::Ipv4Addr;
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use anyhow::{Context, Error, Result, anyhow};
use testcontainers::bollard::models::PortBinding;
use testcontainers::core::{IntoContainerPort, Mount, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt, TestcontainersError};
use tokio::runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use uuid::Uuid;

pub(crate) struct Lease {
    worker: Option<&'static UnboundedSender<Command>>,
}

impl Lease {
    pub(crate) async fn acquire() -> Result<(Self, String, Uuid)> {
        let (reply, started) = oneshot::channel();
        let worker = service();
        worker
            .send(Command::Acquire(reply))
            .map_err(|_| anyhow!(SERVICE_STOPPED))?;
        // A cancelled caller still releases its reservation while startup is pending.
        let lease = Self {
            worker: Some(worker),
        };
        let (url, generation) = started
            .await
            .context(SERVICE_STOPPED)?
            .map_err(Error::msg)?;
        Ok((lease, url, generation))
    }

    pub(crate) fn release(mut self) -> Result<()> {
        self.release_once()
    }

    fn release_once(&mut self) -> Result<()> {
        let Some(worker) = self.worker.take() else {
            return Ok(());
        };
        let (done, removed) = channel();
        worker
            .send(Command::Release(done))
            .map_err(|_| anyhow!(SERVICE_STOPPED))?;
        // The test process can exit as soon as the last fixture is dropped.
        removed
            .recv()
            .context("could not confirm release of the test Postgres container")
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.release_once().ok();
    }
}

const CONTAINER_LABEL: &str = "org.lorebay.testkit";
const IMAGE_TAG: &str =
    "18.7@sha256:2ea8630df176ad090ec92136dee850397c5af8781e4bcf2e4162593691c61bbc";
const POSTGRES_PASSWORD: &str = "lorebay_test";
const POSTGRES_PORT: u16 = 5432;
const POSTGRES_USER: &str = "lorebay_test";
const READY_MESSAGE: &str = "database system is ready to accept connections";
const SERVICE_STOPPED: &str = "the test Postgres container worker has stopped";

enum Command {
    Acquire(oneshot::Sender<Result<(String, Uuid), String>>),
    Release(Sender<()>),
}

struct Running {
    container: ContainerAsync<GenericImage>,
    generation: Uuid,
    url: String,
}

#[derive(Default)]
struct Service {
    running: Option<Running>,
    leases: usize,
}

impl Service {
    async fn acquire(&mut self) -> Result<(String, Uuid)> {
        self.leases += 1;
        let running = match &self.running {
            Some(running) => running,
            None => self.running.insert(start().await?),
        };
        Ok((running.url.clone(), running.generation))
    }

    async fn release(&mut self) -> Result<(), TestcontainersError> {
        self.leases -= 1;
        if self.leases == 0
            && let Some(running) = self.running.take()
        {
            running.container.rm().await?;
        }
        Ok(())
    }

    async fn serve(mut self, mut commands: UnboundedReceiver<Command>) {
        while let Some(command) = commands.recv().await {
            match command {
                Command::Acquire(reply) => {
                    let result = self.acquire().await.map_err(|error| format!("{error:#}"));
                    reply.send(result).ok();
                }
                Command::Release(done) => {
                    // A failed removal may have left a live container behind.
                    if self.release().await.is_err() {
                        break;
                    }
                    done.send(()).ok();
                }
            }
        }
    }
}

fn service() -> &'static UnboundedSender<Command> {
    static SERVICE: OnceLock<UnboundedSender<Command>> = OnceLock::new();
    SERVICE.get_or_init(|| {
        let (commands, receiver) = unbounded_channel();
        // Each test has its own runtime, which can end while others still use the container.
        thread::Builder::new()
            .name("test-postgres".into())
            .spawn(move || {
                if let Ok(runtime) = runtime::Builder::new_current_thread().enable_all().build() {
                    runtime.block_on(Service::default().serve(receiver));
                }
            })
            .ok();
        commands
    })
}

async fn start() -> Result<Running> {
    let container = GenericImage::new("postgres", IMAGE_TAG)
        .with_exposed_port(POSTGRES_PORT.tcp())
        .with_wait_for(WaitFor::message_on_stderr(READY_MESSAGE))
        .with_wait_for(WaitFor::message_on_stdout(READY_MESSAGE))
        .with_env_var("POSTGRES_USER", POSTGRES_USER)
        .with_env_var("POSTGRES_PASSWORD", POSTGRES_PASSWORD)
        .with_env_var("POSTGRES_DB", "postgres")
        .with_cmd([
            "-c",
            "fsync=off",
            "-c",
            "synchronous_commit=off",
            "-c",
            "full_page_writes=off",
            "-c",
            "max_connections=500",
            "-c",
            "autovacuum=off",
            "-c",
            "track_activity_query_size=4096",
        ])
        .with_mount(Mount::tmpfs_mount("/var/lib/postgresql"))
        .with_label(CONTAINER_LABEL, "postgres")
        .with_host_config_modifier(|config| {
            let binding = PortBinding {
                host_ip: Some(Ipv4Addr::LOCALHOST.to_string()),
                host_port: Some("0".into()),
            };
            config.publish_all_ports = Some(false);
            config.port_bindings =
                Some([(POSTGRES_PORT.tcp().to_string(), Some(vec![binding]))].into());
        })
        .start()
        .await
        .context("could not start the test Postgres container")?;
    let host = container.get_host().await?;
    let port = container.get_host_port_ipv4(POSTGRES_PORT).await?;
    let url = format!("postgres://{POSTGRES_USER}:{POSTGRES_PASSWORD}@{host}:{port}");
    Ok(Running {
        container,
        generation: Uuid::now_v7(),
        url,
    })
}

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use reqwest::Client;
use serde_json::Value;
use testcontainers::core::IntoContainerPort;
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::{Instant, interval};
use url::Url;

pub const USERNAME: &str = "lorebay-test";
pub const PASSWORD: &str = "mailpit-test-password";

/// A lease on the run's SMTP server, with authenticated delivery and an HTTP readback API.
#[derive(Debug)]
pub struct Mailpit {
    _lease: Lease,
    smtp_server: String,
    api: String,
}

impl Mailpit {
    pub fn smtp_server(&self) -> &str {
        &self.smtp_server
    }

    /// Waits until a message to this test's unique recipient can be read through the API.
    pub async fn message(&self, to: &str) -> Result<Value> {
        let client = Client::builder().no_proxy().build()?;
        let mut search = Url::parse(&format!("{}/api/v1/search", self.api))?;
        search
            .query_pairs_mut()
            .append_pair("query", &format!("to:{to}"));
        let mut tick = interval(POLL_INTERVAL);
        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            tick.tick().await;
            let found: Value = client
                .get(search.clone())
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            if let Some(id) = found["messages"]
                .as_array()
                .and_then(|messages| messages.first())
                .and_then(|message| message["ID"].as_str())
            {
                return Ok(client
                    .get(format!("{}/api/v1/message/{id}", self.api))
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?);
            }
            if Instant::now() >= deadline {
                return Err(anyhow!("Mailpit did not receive email to {to}"));
            }
        }
    }

    pub async fn headers(&self, id: &str) -> Result<Value> {
        Ok(Client::builder()
            .no_proxy()
            .build()?
            .get(format!("{}/api/v1/message/{id}/headers", self.api))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }
}

pub async fn mailpit() -> Result<Mailpit> {
    let (reply, endpoint) = oneshot::channel();
    service()
        .send(Request::Acquire(reply))
        .map_err(|_| anyhow!("Mailpit service stopped"))?;
    let (smtp_server, api) = endpoint.await.context("Mailpit service stopped")??;
    Ok(Mailpit {
        _lease: Lease,
        smtp_server,
        api,
    })
}

const IMAGE: &str = "axllent/mailpit";
const IMAGE_TAG: &str =
    "v1.33.1@sha256:aef2aacc11f075ec0fb6874275ee4a421e688e11a96ebb296134d1735c7761ce";
const SMTP_PORT: u16 = 1025;
const HTTP_PORT: u16 = 8025;
const AUTH_FILE: &str = "/smtp-auth";
const READY_TIMEOUT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug)]
struct Lease;

struct Running {
    container: ContainerAsync<GenericImage>,
    smtp_server: String,
    api: String,
}

struct Service {
    running: Option<Running>,
    leases: usize,
}

enum Request {
    Acquire(oneshot::Sender<Result<(String, String)>>),
    Release(Sender<()>),
}

impl Drop for Lease {
    // The test process can exit immediately after the final lease is dropped.
    fn drop(&mut self) {
        let (done, stopped) = channel();
        if service().send(Request::Release(done)).is_ok() {
            stopped.recv().ok();
        }
    }
}

impl Service {
    async fn acquire(&mut self) -> Result<(String, String)> {
        if self.running.is_none() {
            self.running = Some(start().await?);
        }
        let running = self.running.as_ref().context("Mailpit did not start")?;
        self.leases += 1;
        Ok((running.smtp_server.clone(), running.api.clone()))
    }

    async fn serve(mut self, mut requests: UnboundedReceiver<Request>) {
        while let Some(request) = requests.recv().await {
            match request {
                Request::Acquire(reply) => {
                    reply.send(self.acquire().await).ok();
                }
                Request::Release(done) => {
                    self.leases = self.leases.saturating_sub(1);
                    if self.leases == 0
                        && let Some(running) = self.running.take()
                    {
                        running.container.rm().await.ok();
                    }
                    done.send(()).ok();
                }
            }
        }
    }
}

fn service() -> &'static UnboundedSender<Request> {
    static SERVICE: OnceLock<UnboundedSender<Request>> = OnceLock::new();
    SERVICE.get_or_init(|| {
        let (requests, receiver) = unbounded_channel();
        thread::spawn(move || {
            if let Ok(runtime) = runtime::Builder::new_current_thread().enable_all().build() {
                runtime.block_on(
                    Service {
                        running: None,
                        leases: 0,
                    }
                    .serve(receiver),
                );
            }
        });
        requests
    })
}

async fn start() -> Result<Running> {
    let container = GenericImage::new(IMAGE, IMAGE_TAG)
        .with_exposed_port(SMTP_PORT.tcp())
        .with_exposed_port(HTTP_PORT.tcp())
        .with_copy_to(AUTH_FILE, format!("{USERNAME}:{PASSWORD}\n").into_bytes())
        .with_env_var("MP_SMTP_AUTH_FILE", AUTH_FILE)
        .with_env_var("MP_SMTP_AUTH_ALLOW_INSECURE", "true")
        .with_label("org.lorebay.testkit", "mailpit")
        .start()
        .await
        .context("could not start Mailpit; it needs Docker")?;
    let smtp_server = format!(
        "127.0.0.1:{}",
        container.get_host_port_ipv4(SMTP_PORT).await?
    );
    let api = format!(
        "http://127.0.0.1:{}",
        container.get_host_port_ipv4(HTTP_PORT).await?
    );
    wait_until_ready(&api).await?;
    Ok(Running {
        container,
        smtp_server,
        api,
    })
}

async fn wait_until_ready(api: &str) -> Result<()> {
    let client = Client::builder().no_proxy().build()?;
    let deadline = Instant::now() + READY_TIMEOUT;
    let mut tick = interval(POLL_INTERVAL);
    loop {
        tick.tick().await;
        if client
            .get(format!("{api}/readyz"))
            .send()
            .await
            .is_ok_and(|reply| reply.status().is_success())
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(anyhow!("Mailpit did not become ready"));
        }
    }
}

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use aws_sdk_s3::Client;
use aws_sdk_s3::config::{BehaviorVersion, Builder, Credentials, Region};
use aws_sdk_s3::types::{
    DefaultRetention, ObjectLockConfiguration, ObjectLockEnabled, ObjectLockRetentionMode,
    ObjectLockRule,
};
use testcontainers::core::IntoContainerPort;
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::sleep;
use uuid::Uuid;

/// A bucket's Object Lock default retention mode.
#[derive(Clone, Copy, Debug)]
pub enum LockMode {
    Compliance,
    Governance,
}

/// A fresh bucket on the S3-compatible test service, which stays up while any is held.
#[derive(Debug)]
pub struct TestObjectStore {
    _lease: Lease,
    client: Client,
    endpoint: String,
    bucket: String,
}

impl TestObjectStore {
    pub fn access_key_id(&self) -> &str {
        ACCESS_KEY_ID
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Makes a fresh bucket with `days` of default retention in `mode` under Object Lock.
    pub async fn locked_bucket(&self, mode: LockMode, days: i32) -> Result<String> {
        let bucket = format!("journal-{}", Uuid::now_v7().simple());
        self.client
            .create_bucket()
            .bucket(&bucket)
            .object_lock_enabled_for_bucket(true)
            .send()
            .await
            .with_context(|| format!("could not create locked test bucket {bucket}"))?;
        let retention = DefaultRetention::builder()
            .mode(match mode {
                LockMode::Compliance => ObjectLockRetentionMode::Compliance,
                LockMode::Governance => ObjectLockRetentionMode::Governance,
            })
            .days(days)
            .build();
        self.client
            .put_object_lock_configuration()
            .bucket(&bucket)
            .object_lock_configuration(
                ObjectLockConfiguration::builder()
                    .object_lock_enabled(ObjectLockEnabled::Enabled)
                    .rule(
                        ObjectLockRule::builder()
                            .default_retention(retention)
                            .build(),
                    )
                    .build(),
            )
            .send()
            .await
            .with_context(|| format!("could not set test bucket {bucket}'s default retention"))?;
        Ok(bucket)
    }

    /// The numbers of the parts that have landed in the multipart writes open at `location`.
    pub async fn parts(&self, location: &str) -> Result<Vec<i32>> {
        let mut numbers = Vec::new();
        for upload_id in self.uploads(location).await? {
            let page = self
                .client
                .list_parts()
                .bucket(&self.bucket)
                .key(location)
                .upload_id(upload_id)
                .send()
                .await
                .context("could not list a multipart write's parts")?;
            numbers.extend(page.parts().iter().filter_map(|part| part.part_number()));
        }
        Ok(numbers)
    }

    pub fn region(&self) -> &str {
        REGION
    }

    pub fn secret_access_key(&self) -> &str {
        SECRET_ACCESS_KEY
    }

    /// The IDs of the multipart writes open at `location`.
    pub async fn uploads(&self, location: &str) -> Result<Vec<String>> {
        let page = self
            .client
            .list_multipart_uploads()
            .bucket(&self.bucket)
            .prefix(location)
            .send()
            .await
            .context("could not list the test bucket's multipart writes")?;
        Ok(page
            .uploads()
            .iter()
            .filter(|upload| upload.key() == Some(location))
            .filter_map(|upload| upload.upload_id().map(str::to_owned))
            .collect())
    }
}

/// Makes a fresh bucket on the S3-compatible test service, SeaweedFS in a container that one
/// test run shares.
pub async fn object_store() -> Result<TestObjectStore> {
    let (reply, endpoint) = oneshot::channel();
    service()
        .send(Request::Acquire(reply))
        .map_err(|_| anyhow!("the S3-compatible test service has stopped"))?;
    let endpoint = endpoint
        .await
        .context("the S3-compatible test service has stopped")??;
    let lease = Lease;
    let client = client(&endpoint);
    let bucket = format!("scenario-{}", Uuid::now_v7().simple());
    client
        .create_bucket()
        .bucket(&bucket)
        .send()
        .await
        .with_context(|| format!("could not create test bucket {bucket}"))?;
    Ok(TestObjectStore {
        _lease: lease,
        client,
        endpoint,
        bucket,
    })
}

const ACCESS_KEY_ID: &str = "lorebay_test";
const CONFIG_PATH: &str = "/etc/seaweedfs/s3.json";
// A run that is killed leaves its container behind; this label finds it.
const CONTAINER_LABEL: &str = "org.lorebay.testkit";
const CONTAINER_KIND: &str = "object-store";
const CREDENTIALS_SOURCE: &str = "lorebay-testkit";
const IMAGE: &str = "chrislusf/seaweedfs";
const IMAGE_TAG: &str =
    "4.56@sha256:01e431db4f26c46be5c9a038e52931e7a067066b4d1fa3cbf08f720481f8466d";
const READY_POLL: Duration = Duration::from_millis(200);
const READY_TIMEOUT: Duration = Duration::from_secs(60);
const REGION: &str = "us-east-1";
const S3_PORT: u16 = 8333;
const SECRET_ACCESS_KEY: &str = "lorebay_test_secret";

#[derive(Debug)]
struct Lease;

struct Running {
    container: ContainerAsync<GenericImage>,
    endpoint: String,
}

struct Service {
    running: Option<Running>,
    leases: usize,
}

enum Request {
    Acquire(oneshot::Sender<Result<String>>),
    Release(Sender<()>),
}

impl Drop for Lease {
    // Waits while the last lease stops the service: the process may exit right after.
    fn drop(&mut self) {
        let (done, stopped) = channel();
        if service().send(Request::Release(done)).is_ok() {
            stopped.recv().ok();
        }
    }
}

impl Service {
    async fn acquire(&mut self) -> Result<String> {
        let endpoint = match &self.running {
            Some(running) => running.endpoint.clone(),
            None => {
                let running = start().await?;
                let endpoint = running.endpoint.clone();
                self.running = Some(running);
                endpoint
            }
        };
        self.leases += 1;
        Ok(endpoint)
    }

    async fn release(&mut self) {
        self.leases = self.leases.saturating_sub(1);
        if self.leases > 0 {
            return;
        }
        if let Some(running) = self.running.take() {
            running.container.rm().await.ok();
        }
    }

    async fn serve(mut self, mut requests: UnboundedReceiver<Request>) {
        while let Some(request) = requests.recv().await {
            match request {
                Request::Acquire(reply) => {
                    reply.send(self.acquire().await).ok();
                }
                Request::Release(done) => {
                    self.release().await;
                    done.send(()).ok();
                }
            }
        }
    }
}

fn client(endpoint: &str) -> Client {
    let config = Builder::new()
        .behavior_version(BehaviorVersion::latest())
        .endpoint_url(endpoint)
        .region(Region::new(REGION))
        .credentials_provider(Credentials::new(
            ACCESS_KEY_ID,
            SECRET_ACCESS_KEY,
            None,
            None,
            CREDENTIALS_SOURCE,
        ))
        .force_path_style(true)
        .build();
    Client::from_conf(config)
}

/// Each test's runtime ends with the test, so the container lives on a thread of its own.
fn service() -> &'static UnboundedSender<Request> {
    static SERVICE: OnceLock<UnboundedSender<Request>> = OnceLock::new();
    SERVICE.get_or_init(|| {
        let (requests, receiver) = unbounded_channel();
        thread::spawn(move || {
            let service = Service {
                running: None,
                leases: 0,
            };
            if let Ok(runtime) = runtime::Builder::new_current_thread().enable_all().build() {
                runtime.block_on(service.serve(receiver));
            }
        });
        requests
    })
}

async fn start() -> Result<Running> {
    let s3_config = format!(
        r#"{{"identities":[{{"name":"lorebay_test","credentials":[{{"accessKey":"{ACCESS_KEY_ID}","secretKey":"{SECRET_ACCESS_KEY}"}}],"actions":["Admin","List","Read","Tagging","Write"]}}]}}"#
    );
    let container = GenericImage::new(IMAGE, IMAGE_TAG)
        .with_exposed_port(S3_PORT.tcp())
        .with_cmd([
            "mini",
            "-dir=/data",
            "-ip=127.0.0.1",
            &format!("-s3.config={CONFIG_PATH}"),
        ])
        .with_copy_to(CONFIG_PATH, s3_config.into_bytes())
        .with_label(CONTAINER_LABEL, CONTAINER_KIND)
        .start()
        .await
        .context("could not start the S3-compatible test service; it needs Docker")?;
    let port = container.get_host_port_ipv4(S3_PORT).await?;
    let endpoint = format!("http://127.0.0.1:{port}");
    wait_until_ready(&client(&endpoint)).await?;
    Ok(Running {
        container,
        endpoint,
    })
}

async fn wait_until_ready(client: &Client) -> Result<()> {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let Err(error) = client.list_buckets().send().await else {
            return Ok(());
        };
        if Instant::now() > deadline {
            return Err(error).context("the S3-compatible test service did not become ready");
        }
        sleep(READY_POLL).await;
    }
}

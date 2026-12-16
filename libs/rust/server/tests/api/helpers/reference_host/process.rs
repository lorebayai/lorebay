use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command as BuildCommand, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use lorebay_testkit::DbBackend;
use lorebay_testkit::database::{PostgresDatabase, postgres};
use reqwest::Client;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, BufReader, Lines, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};

use super::super::TEST_HASH_KEY;
use crate::STARTUP_TIMEOUT;

pub const TIMEOUT: Duration = Duration::from_secs(30);

// The sweep signs in repeatedly from the same loopback address.
const AUTH_REQUESTS_PER_WINDOW: u32 = 100;

pub struct Process {
    pub internal: String,
    pub public: String,
    address: watch::Sender<SocketAddr>,
    child: Child,
    peer: Option<(Child, JoinHandle<()>)>,
    forwarding: JoinHandle<Result<()>>,
    logs: JoinHandle<()>,
    postgres: Option<PostgresDatabase>,
    directory: TempDir,
}

impl Process {
    pub async fn start(backend: DbBackend, issuer: Value) -> Result<Self> {
        let executable = ensure_example_built()?;
        let directory = TempDir::new()?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let public = format!("http://{}", listener.local_addr()?);
        let postgres = match backend {
            DbBackend::Postgres => Some(postgres().await?),
            DbBackend::Sqlite => None,
        };
        let database_url = postgres
            .as_ref()
            .map(PostgresDatabase::url)
            .unwrap_or_else(|| {
                format!(
                    "sqlite:{}",
                    directory.path().join("database.sqlite3").display()
                )
            });
        let config = directory.path().join("server.json");
        fs::write(
            &config,
            serde_json::to_vec(&json!({"listen_address":"127.0.0.1:0",
            "internal_listen_address":"127.0.0.1:0", "render_listen_address":"127.0.0.1:0",
            "bases":{"web":public}, "data_directory":directory.path().join("data"),
            "database_url":database_url, "org":{"bootstrap":false},
            "identity":{"hash_key":TEST_HASH_KEY, "sign_up":"open", "issuers":[issuer],
                "registration_rate_limit":AUTH_REQUESTS_PER_WINDOW,
                "device_rate_limit":AUTH_REQUESTS_PER_WINDOW,
                "device_verification_rate_limit":AUTH_REQUESTS_PER_WINDOW}}))?,
        )?;
        let (child, logs, address, internal) = spawn_child(&executable, &config).await?;
        let (address, receiver) = watch::channel(address);
        let forwarding = tokio::spawn(forward(listener, receiver));
        let process = Self {
            internal,
            public,
            address,
            child,
            peer: None,
            forwarding,
            logs,
            postgres,
            directory,
        };
        process.ready().await?;
        Ok(process)
    }

    pub async fn finish(mut self) -> Result<()> {
        if let Some((mut peer, logs)) = self.peer.take() {
            let pid = peer.id().context("work child pid")?;
            Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await?;
            ensure!(
                timeout(TIMEOUT, peer.wait()).await??.success(),
                "work child failed"
            );
            logs.abort();
        }
        self.stop().await?;
        self.forwarding.abort();
        self.logs.abort();
        if let Some(database) = self.postgres.take() {
            database.remove().await?;
        }
        Ok(())
    }

    pub async fn restart_with_sign_up(&mut self, mode: Option<&str>) -> Result<()> {
        self.stop().await?;
        self.logs.abort();
        let config = self.directory.path().join("server.json");
        let mut settings: Value = serde_json::from_slice(&fs::read(&config)?)?;
        if let Some(mode) = mode {
            settings["identity"]["sign_up"] = json!(mode);
        } else {
            settings["identity"]
                .as_object_mut()
                .context("identity config")?
                .remove("sign_up");
        }
        fs::write(&config, serde_json::to_vec(&settings)?)?;
        let (child, logs, address, internal) =
            spawn_child(&ensure_example_built()?, &config).await?;
        self.address.send_replace(address);
        self.child = child;
        self.logs = logs;
        self.internal = internal;
        self.ready().await
    }

    pub async fn split_roles(&mut self) -> Result<()> {
        ensure!(self.postgres.is_some(), "split roles require Postgres");
        self.stop().await?;
        self.logs.abort();
        let config = self.directory.path().join("server.json");
        let mut settings: Value = serde_json::from_slice(&fs::read(&config)?)?;
        settings["jobs"]["leases"] = json!("postgres");
        self.refuse_in_process(&mut settings).await?;
        settings["live"]["bus"] = json!("postgres");
        settings["roles"] = json!(["serve"]);
        fs::write(&config, serde_json::to_vec(&settings)?)?;
        let executable = ensure_example_built()?;
        let (child, logs, address, internal) = spawn_child(&executable, &config).await?;
        self.address.send_replace(address);
        self.child = child;
        self.logs = logs;
        self.internal = internal;
        settings["roles"] = json!(["work"]);
        let work_config = self.directory.path().join("work.json");
        fs::write(&work_config, serde_json::to_vec(&settings)?)?;
        let mut child = child_command(&executable, &work_config).spawn()?;
        let mut lines = BufReader::new(child.stdout.take().context("work stdout")?).lines();
        timeout(STARTUP_TIMEOUT, async {
            while let Some(line) = lines.next_line().await? {
                if serde_json::from_str::<Value>(&line)
                    .is_ok_and(|value| value["fields"]["message"] == "ready")
                {
                    return Ok::<_, anyhow::Error>(());
                }
            }
            anyhow::bail!("work process exited before ready")
        })
        .await??;
        let logs = tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        self.peer = Some((child, logs));
        self.ready().await
    }

    async fn refuse_in_process(&self, settings: &mut Value) -> Result<()> {
        let config = self.directory.path().join("refused.json");
        for role in ["serve", "work"] {
            settings["roles"] = json!([role]);
            settings["live"]["bus"] = json!("in_process");
            fs::write(&config, serde_json::to_vec(settings)?)?;
            let output = timeout(
                TIMEOUT,
                child_command(&ensure_example_built()?, &config)
                    .stderr(Stdio::piped())
                    .output(),
            )
            .await??;
            ensure!(
                !output.status.success(),
                "single-role process accepted in-process bus"
            );
            ensure!(
                String::from_utf8_lossy(&output.stderr).contains("live.bus")
                    || String::from_utf8_lossy(&output.stdout).contains("live.bus"),
                "refusal did not name live.bus"
            );
        }
        Ok(())
    }

    async fn stop(&mut self) -> Result<()> {
        let pid = self.child.id().context("child pid")?;
        ensure!(
            Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .await?
                .success(),
            "signal failed"
        );
        ensure!(
            timeout(TIMEOUT, self.child.wait()).await??.success(),
            "child failed"
        );
        Ok(())
    }

    async fn ready(&self) -> Result<()> {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(1))
            .build()?;
        timeout(TIMEOUT.max(STARTUP_TIMEOUT), async {
            loop {
                if let Ok(response) = client.get(format!("{}/readyz", self.internal)).send().await
                    && response.status().is_success()
                {
                    return;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        Ok(())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.forwarding.abort();
        self.logs.abort();
        if let Some((_, logs)) = &self.peer {
            logs.abort();
        }
    }
}

async fn spawn_child(
    executable: &Path,
    config: &Path,
) -> Result<(Child, JoinHandle<()>, SocketAddr, String)> {
    let mut child = child_command(executable, config).spawn()?;
    let mut lines = BufReader::new(child.stdout.take().context("child stdout")?).lines();
    let (address, internal) =
        timeout(TIMEOUT.max(STARTUP_TIMEOUT), read_addresses(&mut lines)).await??;
    let logs = tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Ok((child, logs, address, internal))
}

fn child_command(executable: &Path, config: &Path) -> Command {
    let mut command = Command::new(executable);
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("LOREBAY_REF__")
        {
            command.env_remove(key);
        }
    }
    command
        .arg("--config")
        .arg(config)
        .arg("serve")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    command
}

fn ensure_example_built() -> Result<PathBuf> {
    static BUILD: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILD
        .get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(3)
                .context("workspace root");
            let build = || -> Result<PathBuf> {
                let root = root?;
                ensure!(
                    BuildCommand::new("cargo")
                        .args(["build", "--locked", "--offline", "--manifest-path"])
                        .arg(root.join("Cargo.toml"))
                        .args(["-p", "lorebay-server", "--example", "reference_host"])
                        .status()?
                        .success(),
                    "reference host build failed"
                );
                let metadata = BuildCommand::new("cargo")
                    .args([
                        "metadata",
                        "--locked",
                        "--offline",
                        "--no-deps",
                        "--format-version",
                        "1",
                        "--manifest-path",
                    ])
                    .arg(root.join("Cargo.toml"))
                    .output()?;
                ensure!(metadata.status.success(), "reference host metadata failed");
                let metadata: Value = serde_json::from_slice(&metadata.stdout)?;
                let target = metadata["target_directory"]
                    .as_str()
                    .context("missing Cargo target directory")?;
                Ok(Path::new(target).join("debug/examples/reference_host"))
            };
            build().map_err(|error| error.to_string())
        })
        .clone()
        .map_err(anyhow::Error::msg)
}

async fn read_addresses(lines: &mut Lines<BufReader<ChildStdout>>) -> Result<(SocketAddr, String)> {
    let mut startup = Vec::new();
    while let Some(line) = lines.next_line().await? {
        if let Ok(value) = serde_json::from_str::<Value>(&line)
            && value["fields"]["message"] == "listening"
        {
            let fields = &value["fields"];
            let public: SocketAddr = fields["listen_address"]
                .as_str()
                .context("public address")?
                .parse()?;
            let internal = fields["internal_listen_address"]
                .as_str()
                .context("internal address")?
                .to_owned();
            return Ok((public, format!("http://{internal}")));
        }
        startup.push(line);
    }
    anyhow::bail!(
        "reference host exited during startup: {}",
        startup.join("\n")
    )
}

async fn forward(listener: TcpListener, address: watch::Receiver<SocketAddr>) -> Result<()> {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (mut client, _) = accepted?;
                let address = *address.borrow();
                connections.spawn(async move {
                    if let Ok(mut server) = TcpStream::connect(address).await {
                        let _ = copy_bidirectional(&mut client, &mut server).await;
                    }
                });
            }
            Some(_) = connections.join_next() => {}
        }
    }
}

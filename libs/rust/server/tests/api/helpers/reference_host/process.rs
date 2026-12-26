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
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, Database, ExprTrait};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines, copy, sink};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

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
    forwarding: JoinHandle<Result<()>>,
    logs: JoinHandle<()>,
    postgres: Option<PostgresDatabase>,
    directory: TempDir,
}

impl Process {
    pub async fn start(backend: DbBackend, issuer: Value, fresh_sign_in_for: &str) -> Result<Self> {
        let executable = ensure_example_built()?;
        let directory = TempDir::new()?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let public = format!("http://{}", listener.local_addr()?);
        let postgres = match backend {
            DbBackend::Postgres => Some(postgres().await?),
            DbBackend::Sqlite => None,
        };
        let database_url = database_url(postgres.as_ref(), directory.path());
        let config = directory.path().join("server.json");
        fs::write(
            &config,
            serde_json::to_vec(&json!({"listen_address":"127.0.0.1:0",
            "internal_listen_address":"127.0.0.1:0", "render_listen_address":"127.0.0.1:0",
            "audit":true, "release":{"comments":true,"personal_spaces":true,"seen_state":true,"home":true,"overview":true},
            "bases":{"web":public}, "data_directory":directory.path().join("data"),
            "database_url":database_url, "org":{"bootstrap":false},
            "identity":{"hash_key":TEST_HASH_KEY, "sign_up":"open", "issuers":[issuer]},
            "sign_in":{"fresh_for":fresh_sign_in_for, "advanced":{
                "registration":{"per_hour":AUTH_REQUESTS_PER_WINDOW},
                "device":{"starts_per_minute":AUTH_REQUESTS_PER_WINDOW,
                    "wrong_codes_per_minute":AUTH_REQUESTS_PER_WINDOW}}}}))?,
        )?;
        let (child, logs, address, internal) = spawn_child(&executable, &config).await?;
        let (address, receiver) = watch::channel(address);
        let forwarding = tokio::spawn(forward(listener, receiver));
        let process = Self {
            internal,
            public,
            address,
            child,
            forwarding,
            logs,
            postgres,
            directory,
        };
        process.ready().await?;
        Ok(process)
    }

    pub fn database_url(&self) -> String {
        database_url(self.postgres.as_ref(), self.directory.path())
    }

    pub async fn grant_reach(&self, person: Uuid) -> Result<()> {
        let database =
            Database::connect(database_url(self.postgres.as_ref(), self.directory.path())).await?;
        let change = database
            .execute(
                &Query::update()
                    .table(Alias::new("space_person"))
                    .value(Alias::new("reach"), true)
                    .and_where(Expr::col(Alias::new("id")).eq(person))
                    .to_owned(),
            )
            .await?;
        ensure!(change.rows_affected() == 1, "person to grant reach");
        database.close().await?;
        Ok(())
    }

    pub async fn finish(mut self) -> Result<()> {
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

fn database_url(postgres: Option<&PostgresDatabase>, directory: &Path) -> String {
    postgres
        .map(PostgresDatabase::url)
        .unwrap_or_else(|| format!("sqlite:{}", directory.join("database.sqlite3").display()))
}

impl Drop for Process {
    fn drop(&mut self) {
        self.forwarding.abort();
        self.logs.abort();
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
                let (client, _) = accepted?;
                let address = *address.borrow();
                connections.spawn(async move {
                    if let Ok(server) = TcpStream::connect(address).await {
                        let (mut client_read, mut client_write) = client.into_split();
                        let (mut server_read, mut server_write) = server.into_split();
                        // A refused upload must not cancel the response or reset the client socket.
                        let upload = async {
                            let _ = copy(&mut client_read, &mut server_write).await;
                            let _ = server_write.shutdown().await;
                            let _ = copy(&mut client_read, &mut sink()).await;
                        };
                        let download = async {
                            let _ = copy(&mut server_read, &mut client_write).await;
                            let _ = client_write.shutdown().await;
                        };
                        tokio::join!(upload, download);
                    }
                });
            }
            Some(_) = connections.join_next() => {}
        }
    }
}

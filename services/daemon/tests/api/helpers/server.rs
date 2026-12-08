use std::collections::VecDeque;
use std::fs;
use std::net::{SocketAddr, TcpListener as BoundListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result};
use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};
use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use lorebay_server::ServerCommand;
use reqwest::{Client, Method, Response, StatusCode};
use sea_orm::DatabaseConnection;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{
    AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines, copy_bidirectional,
};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdout, Command};
use tokio::runtime::Builder;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};
use typed_builder::TypedBuilder;
use url::Url;

use super::fixtures::write_users;
use super::worker_events::{WorkerEvent, record_worker_event};
use super::{
    Directory, STARTUP_TIMEOUT, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, api, namespace_path,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Settings {
    #[builder(default = 900)]
    pub access_seconds: u64,
    #[builder(default = 2_592_000)]
    pub refresh_seconds: u64,
    #[builder(default = 10)]
    pub rate_limit: u32,
    #[builder(default = 60)]
    pub rate_window_seconds: u64,
}

pub struct Server {
    pub client: Client,
    pub address: SocketAddr,
    pub internal_listen_address: SocketAddr,
    pub listener_addresses: [SocketAddr; 3],
    pub public_url: String,
    pub mcp_resource: String,
    pub api_issuer: String,
    task: ServerTask,
    pub directory: Directory,
}

impl Default for Settings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Server {
    pub const TEST_HASH_KEY: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    pub async fn start() -> Self {
        Self::restart(TempDir::new().unwrap()).await
    }

    pub async fn executable() -> Self {
        Self::executable_with_umask(None).await
    }

    pub async fn executable_with_umask(umask: Option<u32>) -> Self {
        let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
        let users = directory.path().join("users.json");
        write_users(
            &users,
            &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        )
        .await;
        let public_url = directory.public_url();
        let config = directory.path().join("server.json");
        fs::write(
            &config,
            serde_json::to_vec(&json!({
                "listen_address":"127.0.0.1:0", "bases":{"web":public_url},
                "internal_listen_address":"127.0.0.1:0",
                "render_listen_address":"127.0.0.1:0",
                "users_file":users, "data_directory":directory.path().join("data"),
                "database_url": directory.database_url().unwrap_or_else(|| format!("sqlite:{}", directory.path().join("data/lorebay.sqlite3").display())),
                "org": {"name":"Team", "slug":"team"},
                "identity": {"hash_key": Server::TEST_HASH_KEY}
            }))
            .unwrap(),
        )
        .unwrap();
        let (task, listener_addresses) =
            ServerTask::executable(&config, directory.listener(), umask, None).await;
        let address = directory.address();
        let mut server = Self {
            client: Client::builder()
                .timeout(TEST_TIMEOUT)
                .no_proxy()
                .build()
                .unwrap(),
            address,
            internal_listen_address: listener_addresses[1],
            listener_addresses,
            mcp_resource: format!("{}/mcp", public_url.trim_end_matches('/')),
            api_issuer: format!("{}/api", public_url.trim_end_matches('/')),
            public_url,
            directory,
            task,
        };
        server
            .wait_for_status_with_budget("/readyz", StatusCode::OK, STARTUP_TIMEOUT)
            .await;
        server
    }

    pub async fn restart(directory: impl Into<Directory>) -> Self {
        Self::restart_with_users(directory, &[(TEST_USERNAME, TEST_PASSWORD)]).await
    }

    pub async fn restart_serving(directory: impl Into<Directory>) -> Self {
        Self::start_with(
            directory,
            &[(TEST_USERNAME, TEST_PASSWORD)],
            |_| {},
            Some(ServerCommand::Serve),
        )
        .await
    }

    pub async fn restart_configured(
        directory: impl Into<Directory>,
        configure: impl FnOnce(&mut Value),
    ) -> Self {
        Self::start_with(
            directory,
            &[(TEST_USERNAME, TEST_PASSWORD)],
            configure,
            None,
        )
        .await
    }

    pub async fn restart_with_users(
        directory: impl Into<Directory>,
        users: &[(&str, &str)],
    ) -> Self {
        Self::start_with(directory, users, |_| {}, None).await
    }

    pub async fn start_with_settings(settings: Settings) -> Self {
        Self::configured(|config| {
            config["identity"]["access_token_lifetime_seconds"] = json!(settings.access_seconds);
            config["identity"]["refresh_token_lifetime_seconds"] = json!(settings.refresh_seconds);
            config["identity"]["login_rate_limit"] = json!(settings.rate_limit);
            config["identity"]["login_rate_window_seconds"] = json!(settings.rate_window_seconds);
        })
        .await
    }

    pub async fn start_with_nondefault_hash() -> Self {
        let parameters = Params::new(4_096, 1, 1, Some(32)).unwrap();
        let hash = Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters)
            .hash_password(TEST_PASSWORD.as_bytes())
            .unwrap()
            .to_string();
        Self::configured(|config| {
            let users = json!([{ "username": TEST_USERNAME, "password_hash": hash }]);
            fs::write(
                config["users_file"].as_str().unwrap(),
                serde_json::to_vec(&users).unwrap(),
            )
            .unwrap();
        })
        .await
    }

    pub async fn configured(configure: impl FnOnce(&mut Value)) -> Self {
        Self::start_with(
            TempDir::new().unwrap(),
            &[(TEST_USERNAME, TEST_PASSWORD)],
            configure,
            None,
        )
        .await
    }

    pub fn api_base(&self) -> String {
        format!("http://{}/api", self.address)
    }

    pub async fn consent_page(&self, path: &str, api_path: &str) -> String {
        let response = self.get(path).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-type"],
            "text/html; charset=utf-8"
        );
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-frame-options"], "DENY");
        let policy = response.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .to_owned();
        let document_url = response.url().clone();
        let page = response.text().await.unwrap();
        let script = page
            .split_once("<script>")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let hash = STANDARD.encode(digest(&SHA256, script.as_bytes()).as_ref());
        assert_eq!(
            policy,
            format!(
                "default-src 'none'; script-src 'sha256-{hash}'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
            )
        );
        assert_eq!(page.matches("<script").count(), 1);
        for external in [
            "src=",
            "href=",
            "http://",
            "https://",
            "localStorage",
            "sessionStorage",
            "document.cookie",
            "untrusted<script>",
        ] {
            assert!(!page.contains(external), "page contains {external}");
        }
        self.assert_consent_submission(script, api_path, &document_url)
            .await;
        page
    }

    pub async fn get(&self, path: &str) -> Response {
        let base = if path == "/v1" || path.starts_with("/v1/") {
            self.api_base()
        } else {
            format!("http://{}", self.address)
        };
        self.client
            .get(format!("{base}{path}"))
            .send()
            .await
            .unwrap()
    }

    pub async fn json(
        &self,
        method: Method,
        path: &str,
        body: Value,
        token: Option<&str>,
    ) -> Response {
        let base = if path == "/v1" || path.starts_with("/v1/") {
            self.api_base()
        } else {
            format!("http://{}", self.address)
        };
        let mut request = self
            .client
            .request(method, format!("{base}{path}"))
            .json(&body);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request.send().await.unwrap()
    }

    pub async fn wait_for_worker_event(&mut self, message: &str) -> WorkerEvent {
        self.task.wait_for_worker_event(message).await
    }

    pub fn worker_events_so_far(&mut self) -> Vec<WorkerEvent> {
        let mut events: Vec<_> = self.task.buffered.drain(..).collect();
        while let Ok(event) = self.task.logs.try_recv() {
            events.push(event);
        }
        events
    }

    pub async fn startup_org_defaults(&mut self) -> Vec<WorkerEvent> {
        self.task.wait_for_worker_event("listening").await;
        self.task
            .buffered
            .iter()
            .filter(|event| {
                event.get("message").is_some_and(|message| {
                    message.starts_with("org.")
                        && message.contains(" is not set; using the default ")
                })
            })
            .cloned()
            .collect()
    }

    pub async fn finish_worker_round(&mut self, started: &str, finished: &str) -> WorkerEvent {
        self.task.finish_worker_round(started, finished).await
    }

    pub async fn open_database(&self) -> DatabaseConnection {
        self.directory.open_database().await
    }

    pub fn begin_shutdown(&mut self) {
        self.task.begin_shutdown();
    }

    pub async fn wait_for_status(&mut self, path: &str, expected: StatusCode) {
        self.wait_for_status_with_budget(path, expected, TEST_TIMEOUT)
            .await;
    }

    pub async fn finish_shutdown(&mut self) {
        self.task.finish_shutdown(TEST_TIMEOUT).await;
    }

    pub async fn wait_for_listener_to_close(&mut self) {
        timeout(TEST_TIMEOUT, async {
            for address in self.listener_addresses {
                while TcpStream::connect(address).await.is_ok() {
                    sleep(POLL_INTERVAL).await;
                }
            }
        })
        .await
        .unwrap();
        self.task.assert_running();
    }

    pub async fn stop(mut self) -> Directory {
        self.begin_shutdown();
        self.finish_shutdown().await;
        self.directory
    }

    pub async fn begin_upload(&self, address: SocketAddr) -> TcpStream {
        let mut stream = TcpStream::connect(address).await.unwrap();
        let prefix = if address == self.internal_listen_address {
            ""
        } else {
            "/api"
        };
        let head = format!(
            "POST {prefix}{} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n",
            api("/unknown")
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        let mut interim = [0; 25];
        timeout(TEST_TIMEOUT, stream.read_exact(&mut interim))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");
        stream
    }

    async fn assert_consent_submission(&self, script: &str, api_path: &str, document_url: &Url) {
        let mut child = Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/consent-page.mjs"
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let input = json!({
            "script":script,"documentUrl":document_url.as_str(),
            "username":TEST_USERNAME,"password":TEST_PASSWORD,
        })
        .to_string();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .await
            .unwrap();
        let output = timeout(TEST_TIMEOUT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({
                "url":format!("http://{}{api_path}/v1/sign-in", self.address),
                "method":"POST","status":200,"credentials":"omit",
            })
        );
    }

    async fn start_with(
        directory: impl Into<Directory>,
        users: &[(&str, &str)],
        configure: impl FnOnce(&mut Value),
        command: Option<ServerCommand>,
    ) -> Self {
        let directory = directory.into().prepare().await;
        let mut config = start_config(&directory, users).await;
        let public_url_file = directory.path().join("bases-web");
        configure(&mut config);
        fs::write(public_url_file, config["bases"]["web"].as_str().unwrap()).unwrap();
        let public_url = config["bases"]["web"].as_str().unwrap().to_owned();
        let api_issuer = Url::parse(config["bases"]["api"].as_str().unwrap_or(
            &format!("{}/api", Url::parse(&public_url).unwrap().origin().ascii_serialization()),
        ))
        .unwrap()
        .as_str()
        .trim_end_matches('/')
        .to_owned();
        let mcp_resource = Url::parse(config["bases"]["mcp"].as_str().unwrap_or(
            &format!("{}/mcp", Url::parse(&public_url).unwrap().origin().ascii_serialization()),
        ))
        .unwrap()
        .as_str()
        .trim_end_matches('/')
        .to_owned();
        let config_file = directory.path().join("server.json");
        fs::write(&config_file, serde_json::to_vec(&config).unwrap()).unwrap();
        let (task, listener_addresses) =
            ServerTask::executable(&config_file, directory.listener(), None, command).await;
        let address = directory.address();
        let mut server = Self {
            client: Client::builder()
                .timeout(TEST_TIMEOUT)
                .no_proxy()
                .build()
                .unwrap(),
            address,
            internal_listen_address: listener_addresses[1],
            listener_addresses,
            mcp_resource,
            api_issuer,
            public_url,
            directory,
            task,
        };
        server
            .wait_for_status_with_budget("/readyz", StatusCode::OK, STARTUP_TIMEOUT)
            .await;
        server
    }

    async fn wait_for_status_with_budget(
        &mut self,
        path: &str,
        expected: StatusCode,
        budget: Duration,
    ) {
        let deadline = Instant::now() + budget;
        loop {
            self.task.assert_running();
            let response = self
                .client
                .get(format!("http://{}{path}", self.address))
                .timeout(PROBE_TIMEOUT)
                .send()
                .await;
            self.task.assert_running();
            if response
                .as_ref()
                .is_ok_and(|response| response.status() == expected)
            {
                return;
            }
            if Instant::now() >= deadline {
                self.task.fail(&format!(
                    "server did not return {expected} for {path} within {budget:?}; last probe: {response:?}"
                ));
            }
            sleep(POLL_INTERVAL).await;
        }
    }
}

pub async fn list_response(
    path: &str,
    server: &Server,
    tokens: &Value,
    query: &[(&str, &str)],
) -> Response {
    let mut url = Url::parse(&format!("{}{path}", server.api_base())).unwrap();
    url.query_pairs_mut().extend_pairs(query.iter().copied());
    server
        .client
        .get(url)
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

pub async fn assert_problem(response: Response, status: StatusCode, code: &str) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    if status == StatusCode::UNAUTHORIZED {
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
    }
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["code"], code);
    body
}

pub async fn request(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    server
        .json(
            method,
            path,
            body,
            Some(tokens["access_token"].as_str().unwrap()),
        )
        .await
}

pub async fn two_people() -> Server {
    Server::restart_with_users(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await
}

pub async fn create_space(server: &Server, tokens: &Value, name: &str, summary: &str) -> Value {
    let response = request(
        server,
        tokens,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name": name, "summary": summary}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

pub async fn list_page(
    server: &Server,
    tokens: &Value,
    path: &str,
    query: &[(&str, &str)],
) -> Value {
    let response = list_response(path, server, tokens, query).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

pub async fn list(server: &Server, tokens: &Value, path: &str) -> Value {
    let (_, items, _) = page_shape(path);
    list_page(server, tokens, path, &[])
        .await
        .pointer(items)
        .cloned()
        .unwrap()
}

pub async fn walk(
    server: &Server,
    tokens: &Value,
    path: &str,
    size: &str,
    max_items: usize,
) -> Vec<Value> {
    let (size_key, items_pointer, cursor_pointer) = page_shape(path);
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = vec![(size_key, size)];
        if let Some(cursor) = &cursor {
            query.push(("cursor", cursor));
        }
        let page = list_page(server, tokens, path, &query).await;
        let items = page.pointer(items_pointer).unwrap().as_array().unwrap();
        assert!(items.len() <= size.parse::<usize>().unwrap());
        rows.extend(items.iter().cloned());
        assert!(rows.len() <= max_items);
        match page.pointer(cursor_pointer).and_then(Value::as_str) {
            Some(next) => {
                assert_eq!(items.len(), size.parse::<usize>().unwrap());
                assert_ne!(cursor.as_deref(), Some(next));
                cursor = Some(next.to_owned());
            }
            None => break,
        }
    }
    rows
}

const PROBE_TIMEOUT: Duration = Duration::from_millis(250);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

struct ServerTask {
    abort: Option<oneshot::Sender<()>>,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<Result<()>>>,
    logs: mpsc::UnboundedReceiver<WorkerEvent>,
    buffered: VecDeque<WorkerEvent>,
}

struct Control {
    abort: oneshot::Receiver<()>,
    shutdown: oneshot::Receiver<()>,
    started: oneshot::Sender<[SocketAddr; 3]>,
    events: mpsc::UnboundedSender<WorkerEvent>,
}

impl ServerTask {
    async fn executable(
        config: &Path,
        listener: BoundListener,
        umask: Option<u32>,
        command: Option<ServerCommand>,
    ) -> (Self, [SocketAddr; 3]) {
        let config = config.to_owned();
        let (shutdown, stopped) = oneshot::channel();
        let (abort, aborted) = oneshot::channel();
        let (started, listening) = oneshot::channel();
        let (events, logs) = mpsc::unbounded_channel();
        let control = Control {
            abort: aborted,
            shutdown: stopped,
            started,
            events,
        };
        let thread = thread::spawn(move || {
            Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(serve(config, listener, umask, command, control))
        });
        let mut task = Self {
            abort: Some(abort),
            shutdown: Some(shutdown),
            thread: Some(thread),
            logs,
            buffered: VecDeque::new(),
        };
        let address = timeout(STARTUP_TIMEOUT, listening)
            .await
            .unwrap()
            .unwrap_or_else(|_| {
                let result = task.join();
                panic!("Server exited before startup: {result:?}");
            });
        (task, address)
    }

    async fn wait_for_worker_event(&mut self, message: &str) -> WorkerEvent {
        timeout(
            TEST_TIMEOUT,
            self.take_worker_event(|event| {
                event.get("message").is_some_and(|value| value == message)
            }),
        )
        .await
        .expect("expected worker event before the deadline")
    }

    async fn finish_worker_round(&mut self, started: &str, finished: &str) -> WorkerEvent {
        let event = timeout(
            STARTUP_TIMEOUT,
            self.take_worker_event(|event| {
                event
                    .get("message")
                    .is_some_and(|value| value == started || value == finished)
            }),
        )
        .await
        .expect("worker round did not finish");
        assert_eq!(
            event["message"], finished,
            "a second interval started before all work finished"
        );
        event
    }

    fn assert_running(&mut self) {
        if self.thread.as_ref().unwrap().is_finished() {
            let result = self.join();
            panic!("server exited before the expected response: {result:?}");
        }
    }

    fn begin_shutdown(&mut self) {
        self.assert_running();
        self.shutdown.take().unwrap().send(()).unwrap();
    }

    async fn finish_shutdown(&mut self, budget: Duration) {
        self.wait_for_exit(budget).await.unwrap();
    }

    async fn wait_for_exit(&mut self, budget: Duration) -> Result<()> {
        let deadline = Instant::now() + budget;
        while !self.thread.as_ref().unwrap().is_finished() {
            if Instant::now() >= deadline {
                self.fail("server did not exit before the deadline");
            }
            sleep(POLL_INTERVAL).await;
        }
        self.join()
    }

    fn fail(&mut self, message: &str) -> ! {
        self.assert_running();
        panic!("{message}");
    }

    fn join(&mut self) -> Result<()> {
        self.thread.take().unwrap().join().unwrap()
    }

    async fn take_worker_event(&mut self, matches: impl Fn(&WorkerEvent) -> bool) -> WorkerEvent {
        if let Some(position) = self.buffered.iter().position(&matches) {
            return self.buffered.remove(position).unwrap();
        }
        loop {
            let event = self.logs.recv().await.expect("server log stream closed");
            if matches(&event) {
                return event;
            }
            self.buffered.push_back(event);
        }
    }
}

impl Drop for ServerTask {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            let _ = abort.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn start_config(directory: &Directory, users: &[(&str, &str)]) -> Value {
    let users_file = directory.path().join("users.json");
    write_users(&users_file, users).await;
    let public_url_file = directory.path().join("bases-web");
    let public_url = if public_url_file.exists() {
        fs::read_to_string(&public_url_file).unwrap()
    } else {
        directory.public_url()
    };
    json!({
        "listen_address": "127.0.0.1:0",
        "internal_listen_address": "127.0.0.1:0",
        "render_listen_address": "127.0.0.1:0",
        "data_directory": directory.path().join("data"),
        "users_file": users_file,
        "bases":{"web":public_url},
        "database_url": directory.database_url().unwrap_or_else(|| format!("sqlite:{}", directory.path().join("data/lorebay.sqlite3").display())),
        "org": {"name":"Team", "slug":"team"},
        "identity": {"hash_key": Server::TEST_HASH_KEY}, "telemetry": {}
    })
}

async fn serve(
    config: PathBuf,
    listener: BoundListener,
    umask: Option<u32>,
    shared_command: Option<ServerCommand>,
    control: Control,
) -> Result<()> {
    let mut executable = command(&config, umask);
    if let Some(ServerCommand::Serve) = shared_command {
        executable.arg("serve");
    }
    let mut child = executable
        .env_clear()
        .env("TOKIO_WORKER_THREADS", "2")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()?;
    let mut lines =
        BufReader::new(child.stdout.take().context("Server stdout is missing")?).lines();
    let addresses = timeout(STARTUP_TIMEOUT, read_addresses(&mut lines, &control.events)).await??;
    let _ = control.started.send(addresses);
    let drain = async move {
        while let Ok(Some(line)) = lines.next_line().await {
            record_worker_event(&line, &control.events);
        }
    };
    let _logs = tokio::spawn(drain);
    // Readiness must accept new connections while the child drains in-flight requests.
    let mut forwarding = tokio::spawn(forward(listener, addresses[0]));
    tokio::select! {
        _ = control.abort => { child.kill().await?; }
        _ = control.shutdown => { stop(&mut child).await?; }
        status = child.wait() => { anyhow::ensure!(status?.success(), "Server exited early"); }
        result = &mut forwarding => { result??; }
    }
    forwarding.abort();
    let _ = forwarding.await;
    Ok(())
}

fn command(config: &Path, umask: Option<u32>) -> Command {
    if let Some(umask) = umask {
        let mut command = Command::new("/bin/sh");
        command
            .args([
                "-c",
                "umask \"$2\"; config=$1; shift 2; exec \"$0\" --config \"$config\" \"$@\"",
            ])
            .arg(env!("CARGO_BIN_EXE_lorebayd"))
            .arg(config)
            .arg(format!("{umask:03o}"));
        command
    } else {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lorebayd"));
        command.arg("--config").arg(config);
        command
    }
}

async fn read_addresses(
    lines: &mut Lines<BufReader<ChildStdout>>,
    events: &mpsc::UnboundedSender<WorkerEvent>,
) -> Result<[SocketAddr; 3]> {
    let mut startup_logs = Vec::new();
    while let Some(line) = lines.next_line().await? {
        if !record_worker_event(&line, events) {
            startup_logs.push(line.clone());
        }
        if let Ok(entry) = serde_json::from_str::<Value>(&line)
            && entry["fields"]["message"] == "listening"
        {
            let address = |key| -> Result<SocketAddr> {
                // A role without Public or Render probes readiness through Internal.
                let value = &entry["fields"][key];
                let value = if value.is_null() {
                    &entry["fields"]["internal_listen_address"]
                } else {
                    value
                };
                value
                    .as_str()
                    .with_context(|| format!("listening event lacks {key}"))?
                    .parse()
                    .with_context(|| format!("invalid {key} in listening event"))
            };
            return Ok([
                address("listen_address")?,
                address("internal_listen_address")?,
                address("render_listen_address")?,
            ]);
        }
    }
    anyhow::bail!(
        "Server stopped before logging listen_address:\n{}",
        startup_logs.join("\n")
    )
}

async fn stop(child: &mut Child) -> Result<()> {
    let pid = child.id().context("Server has no process ID")?;
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .await?;
    anyhow::ensure!(status.success(), "Server signal failed");
    anyhow::ensure!(child.wait().await?.success(), "Server shutdown failed");
    Ok(())
}

async fn forward(listener: BoundListener, address: SocketAddr) -> Result<()> {
    listener.set_nonblocking(true)?;
    let listener = TcpListener::from_std(listener)?;
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (mut client, _) = accepted?;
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

// TODO(#349): lists under the old space paths answer `data` and `meta` until those routes move.
fn page_shape(path: &str) -> (&'static str, &'static str, &'static str) {
    if path.starts_with(&namespace_path("")) {
        ("limit", "/items", "/next_cursor")
    } else {
        ("page_size", "/data", "/meta/next_cursor")
    }
}

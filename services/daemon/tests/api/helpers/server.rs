use std::collections::VecDeque;
use std::fs;
use std::net::{SocketAddr, TcpListener as BoundListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result};
use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};
use lorebay_server::ServerCommand;
use reqwest::{Client, Method, Response, StatusCode};
use sea_orm::DatabaseConnection;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines, copy, sink};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdout, Command};
use tokio::runtime::Builder;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};
use url::Url;

use super::database::daemon_sqlite;
use super::fixtures::write_users;
use super::worker_events::{PRINTED_LINE, WorkerEvent, record_worker_event};
use super::{
    DEVICE_A, Directory, NAMESPACE, STARTUP_TIMEOUT, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME,
    api, create_password_session_ok, mcp_path_for, namespace_path,
};

mod start;

pub use start::{TestIssuer, link_org, start};

/// Asks for approval need a web process. Nothing listens here, so a forwarded page answers 500.
const WEB_PROCESS_URL: &str = "http://127.0.0.1:9";

pub struct Server {
    pub client: Client,
    pub address: SocketAddr,
    pub internal_listen_address: SocketAddr,
    pub listener_addresses: [SocketAddr; 3],
    pub public_url: String,
    pub mcp_resource: String,
    pub api_issuer: String,
    space_id: OnceLock<String>,
    org_id: OnceLock<String>,
    task: ServerTask,
    pub directory: Directory,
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
        Self::executable_configured(umask, |_| {}).await
    }

    pub async fn executable_configured(
        umask: Option<u32>,
        configure: impl FnOnce(&mut Value),
    ) -> Self {
        let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
        let users = directory.path().join("users.json");
        write_users(
            &users,
            &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        )
        .await;
        let public_url = directory.public_url();
        let config = directory.path().join("server.json");
        let mut settings = json!({
            "listen_address":"127.0.0.1:0", "bases":{"web":public_url},
            "internal_listen_address":"127.0.0.1:0",
            "render_listen_address":"127.0.0.1:0",
            "users_file":users, "data_directory":directory.path().join("data"),
            "server_admins": [{"name": TEST_USERNAME, "username": TEST_USERNAME}],
            "database_url": directory.database_url().unwrap_or_else(|| format!("sqlite:{}", directory.path().join("data/lorebay.sqlite3").display())),
            "org": {"name":"Team", "slug":"team"},
            "identity": {"hash_key": Server::TEST_HASH_KEY}, "web_process_url": WEB_PROCESS_URL
        });
        configure(&mut settings);
        fs::write(&config, serde_json::to_vec(&settings).unwrap()).unwrap();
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
            space_id: OnceLock::new(),
            org_id: OnceLock::new(),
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

    pub async fn restart_with_users_configured(
        directory: impl Into<Directory>,
        users: &[(&str, &str)],
        configure: impl FnOnce(&mut Value),
    ) -> Self {
        Self::start_with(directory, users, configure, None).await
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
        Self::configured_with_users(&[(TEST_USERNAME, TEST_PASSWORD)], configure).await
    }

    pub async fn start_shared_postgres(&self, configure: impl FnOnce(&mut Value)) -> Option<Self> {
        let url = self.directory.database_url()?;
        let base_web = self.public_url.clone();
        let key_file = self.directory.path().join("data/keys");
        let peer_dir = Directory::from(TempDir::new().unwrap());
        let peer = Self::start_with(
            peer_dir,
            &[(TEST_USERNAME, TEST_PASSWORD)],
            |config| {
                config["database_url"] = json!(url);
                config["bases"]["web"] = json!(base_web);
                config["storage"]["key_file"] = json!(key_file);
                config["roles"] = json!(["serve"]);
                config["jobs"]["leases"] = json!("postgres");
                config["live"]["bus"] = json!("postgres");
                configure(config);
            },
            None,
        )
        .await;
        Some(peer)
    }

    pub async fn configured_with_users(
        users: &[(&str, &str)],
        configure: impl FnOnce(&mut Value),
    ) -> Self {
        Self::start_with(TempDir::new().unwrap(), users, configure, None).await
    }

    pub fn space_id(&self) -> &str {
        self.space_id.get().unwrap()
    }

    pub async fn namespace_id(&self, token: Option<&str>, slug: &str) -> String {
        if slug == NAMESPACE
            && let Some(cached) = self.org_id.get()
        {
            return cached.clone();
        }
        let session = match token {
            Some(token) => token.to_owned(),
            None => create_password_session_ok(self, DEVICE_A).await["access_token"]
                .as_str()
                .unwrap()
                .to_owned(),
        };
        let response = self
            .internal(Method::GET, &format!("/v1/namespaces/{slug}"), "127.0.0.1")
            .bearer_auth(&session)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        let id = body["id"].as_str().unwrap().to_owned();
        if slug == NAMESPACE {
            let _ = self.org_id.set(id.clone());
        }
        id
    }

    pub async fn team_id(&self) -> String {
        self.namespace_id(None, NAMESPACE).await
    }

    pub async fn mcp_path(&self) -> String {
        mcp_path_for(NAMESPACE, &self.team_id().await)
    }

    pub fn api_base(&self) -> String {
        format!("http://{}/api", self.address)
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

    /// The plain lines the server has written to standard output; a start's own are all there.
    pub fn printed_lines(&mut self) -> Vec<String> {
        self.worker_events_so_far()
            .into_iter()
            .filter_map(|mut event| event.remove(PRINTED_LINE))
            .collect()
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

    pub async fn stop(mut self) -> Directory {
        self.begin_shutdown();
        // Disposable scenarios can tear down after the daemon acknowledges SIGTERM.
        self.wait_for_worker_event("shutdown begun; readiness disabled")
            .await;
        let _ = self.task.abort.take().unwrap().send(());
        self.finish_shutdown().await;
        self.directory
    }

    pub async fn stop_gracefully(mut self) -> Directory {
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

    async fn start_with(
        directory: impl Into<Directory>,
        users: &[(&str, &str)],
        configure: impl FnOnce(&mut Value),
        command: Option<ServerCommand>,
    ) -> Self {
        let directory = directory.into().prepare_migrated().await;
        let mut config = start_config(&directory, users).await;
        let public_url_file = directory.path().join("bases-web");
        configure(&mut config);
        seed_sqlite(&directory, &config).await;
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
            space_id: OnceLock::new(),
            org_id: OnceLock::new(),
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

/// Reads as a web session does, on the internal listener.
pub async fn web_response(
    server: &Server,
    web: &Value,
    path: &str,
    query: &[(&str, &str)],
) -> Response {
    let mut url = Url::parse(&format!("http://{}{path}", server.internal_listen_address)).unwrap();
    url.query_pairs_mut().extend_pairs(query.iter().copied());
    server
        .client
        .get(url)
        .bearer_auth(web["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

pub async fn web_page(server: &Server, web: &Value, path: &str, query: &[(&str, &str)]) -> Value {
    let response = web_response(server, web, path, query).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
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

pub async fn two_people_with_personal_spaces() -> Server {
    Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["release"]["personal_spaces"] = json!(true),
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

pub fn done_result(mut body: Value) -> Value {
    assert_eq!(
        body.as_object_mut().unwrap().remove("outcome"),
        Some(json!("done"))
    );
    body
}

pub async fn create_space(server: &Server, tokens: &Value, name: &str) -> Value {
    let space = create_space_body(server, tokens, json!({"name": name})).await;
    server
        .space_id
        .get_or_init(|| space["id"].as_str().unwrap().to_owned());
    space
}

pub async fn create_space_with_slug(
    server: &Server,
    tokens: &Value,
    name: &str,
    slug: &str,
) -> Value {
    create_space_body(server, tokens, json!({"name": name, "slug": slug})).await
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
    list_page(server, tokens, path, &[])
        .await
        .pointer("/items")
        .cloned()
        .unwrap()
}

/// Listed spaces give the caller's join time, which no other answer does.
pub fn without_join_times(items: &Value) -> Value {
    let mut items = items.clone();
    for item in items.as_array_mut().into_iter().flatten() {
        item.as_object_mut().map(|item| item.remove("joined_at"));
    }
    items
}

pub async fn walk(
    server: &Server,
    tokens: &Value,
    path: &str,
    size: &str,
    max_items: usize,
) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = vec![("limit", size)];
        if let Some(cursor) = &cursor {
            query.push(("cursor", cursor));
        }
        let page = list_page(server, tokens, path, &query).await;
        let items = page.pointer("/items").unwrap().as_array().unwrap();
        assert!(items.len() <= size.parse::<usize>().unwrap());
        rows.extend(items.iter().cloned());
        assert!(rows.len() <= max_items);
        match page.pointer("/next_cursor").and_then(Value::as_str) {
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
    exited: oneshot::Receiver<()>,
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
        let (exit, exited) = oneshot::channel();
        let control = Control {
            abort: aborted,
            shutdown: stopped,
            started,
            events,
        };
        let thread = thread::spawn(move || {
            let _exit = exit;
            Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(serve(config, listener, umask, command, control))
        });
        let mut task = Self {
            abort: Some(abort),
            shutdown: Some(shutdown),
            thread: Some(thread),
            exited,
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
        if timeout(budget, &mut self.exited).await.is_err() {
            self.fail("server did not exit before the deadline");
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

async fn create_space_body(server: &Server, tokens: &Value, body: Value) -> Value {
    let response = request(
        server,
        tokens,
        Method::POST,
        &namespace_path("/spaces"),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    done_result(response.json().await.unwrap())
}

async fn start_config(directory: &Directory, users: &[(&str, &str)]) -> Value {
    let users_file = directory.path().join("users.json");
    write_users(&users_file, users).await;
    let admin = users
        .first()
        .map_or(TEST_USERNAME, |(username, _)| *username);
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
        "server_admins": [{"name": admin, "username": admin}],
        "bases":{"web":public_url},
        "database_url": directory.database_url().unwrap_or_else(|| format!("sqlite:{}", directory.path().join("data/lorebay.sqlite3").display())),
        "org": {"name":"Team", "slug":"team"},
        "identity": {"hash_key": Server::TEST_HASH_KEY}, "telemetry": {},
        "web_process_url": WEB_PROCESS_URL
    })
}

async fn seed_sqlite(directory: &Directory, config: &Value) {
    let data = directory.path().join("data");
    if config["data_directory"] == json!(data)
        && config["database_url"] == format!("sqlite:{}", data.join("lorebay.sqlite3").display())
    {
        daemon_sqlite(&data).await.unwrap();
    }
}

async fn serve(
    config: PathBuf,
    listener: BoundListener,
    umask: Option<u32>,
    shared_command: Option<ServerCommand>,
    mut control: Control,
) -> Result<()> {
    let mut executable = command(&config, umask);
    if let Some(ServerCommand::Serve) = shared_command {
        executable.arg("serve");
    }
    let builder = executable.env_clear();
    builder.env("TOKIO_WORKER_THREADS", "2");
    let mut child = builder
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
        _ = &mut control.abort => { child.kill().await?; }
        _ = control.shutdown => { stop(&mut child, control.abort).await?; }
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

async fn stop(child: &mut Child, abort: oneshot::Receiver<()>) -> Result<()> {
    let pid = child.id().context("Server has no process ID")?;
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .await?;
    anyhow::ensure!(status.success(), "Server signal failed");
    tokio::select! {
        result = child.wait() => {
            anyhow::ensure!(result?.success(), "Server shutdown failed");
        }
        _ = abort => child.kill().await?,
    }
    Ok(())
}

async fn forward(listener: BoundListener, address: SocketAddr) -> Result<()> {
    listener.set_nonblocking(true)?;
    let listener = TcpListener::from_std(listener)?;
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (client, _) = accepted?;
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

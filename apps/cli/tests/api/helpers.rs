use std::env;
use std::fs::{self, File};
use std::net::SocketAddr;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child as ServerChild, Command as ServerCommand, Output, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Result, ensure};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteTemplate};
use lorebay_testkit::fixture_password_hash;
use reqwest::redirect::Policy;
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStderr, Command};
use tokio::runtime::Builder;
use tokio::time::{Instant, sleep, timeout};
use url::{Url, form_urlencoded};
use uuid::Uuid;

const DAEMON_MIGRATION_TIMEOUT: Duration = Duration::from_secs(120);
const TEST_HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

mod addresses;
mod context;
mod device;
mod knowledge;
mod knowledge_history;
mod output;
mod person_requests;
mod revisions;
mod session;
mod task_deletion;
mod task_filters;
mod tasks;
mod team;
pub use addresses::*;
pub use context::*;
pub use device::*;
pub use knowledge::*;
pub use knowledge_history::*;
pub use output::*;
pub use person_requests::*;
pub use revisions::*;
pub use task_deletion::*;
pub use task_filters::*;
pub use tasks::*;
pub use team::*;

pub const SECOND_USERNAME: &str = "user-two";

pub const CREDENTIALS_FILE: &str = "credentials.json";
pub const WAIT: Duration = Duration::from_secs(30);
pub const HTTP_WAIT: Duration = Duration::from_secs(10);
pub const PASSWORD: &str = "scenario password";
pub const CLIENT_ID: &str = "lorebay-cli";
pub const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
pub const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
pub const REDIRECT: &str = "http://127.0.0.1:46137/callback";

pub struct Server {
    process: Daemon,
    postgres: Option<PostgresDatabase>,
    api_prefix: String,
    pub client: Client,
    pub directory: TempDir,
    pub url: String,
    pub internal_url: String,
    pub username: String,
}

pub struct SigningIn {
    child: Child,
    stderr: BufReader<ChildStderr>,
    prefix: Vec<u8>,
}

pub struct DeviceSigningIn {
    pub code: String,
    pub complete: Url,
    pub link: Url,
    login: SigningIn,
}

impl Server {
    pub async fn start() -> Self {
        Self::configured(json!({})).await
    }

    pub async fn configured(settings: Value) -> Self {
        let mut polling = json!({"sign_in": {"advanced": {"device": {"poll": "1s"}}}});
        merge_settings(&mut polling, &settings);
        Self::launch(polling).await
    }

    async fn launch(settings: Value) -> Self {
        let directory = TempDir::new().unwrap();
        let username = scenario_username(&directory);
        let users = directory.path().join("users.json");
        write_users(&users, &username);
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(HTTP_WAIT)
            .build()
            .unwrap();
        let postgres = prepare_database(&directory, &settings).await;
        for _ in 0..10 {
            let address = free_address().await;
            let internal_address = free_address().await;
            let url = format!("http://{address}");
            let internal_url = format!("http://{internal_address}");
            let mut config = server_config(&directory, &settings, address, internal_address);
            if let Some(database) = &postgres {
                config["database_url"] = json!(database.url());
            }
            let api_prefix = config["bases"]["api"].as_str().map_or_else(
                || "/api".to_owned(),
                |base| {
                    Url::parse(base)
                        .unwrap()
                        .path()
                        .trim_end_matches('/')
                        .to_owned()
                },
            );
            let path = directory.path().join("server.json");
            fs::write(&path, config.to_string()).unwrap();
            let mut process = Daemon::start(&directory);
            let api = config["bases"]["api"]
                .as_str()
                .map_or_else(|| format!("{url}{api_prefix}"), str::to_owned);
            if ready(&client, &api, &internal_url, &mut process, &username).await {
                return Self {
                    client,
                    directory,
                    url,
                    internal_url,
                    username,
                    process,
                    postgres,
                    api_prefix,
                };
            }
        }
        panic!("lorebayd could not start on a free port");
    }

    pub fn home(&self) -> PathBuf {
        self.directory.path().join("cli")
    }

    pub fn credentials(&self) -> Value {
        self.credentials_at(&self.home())
    }

    pub fn credentials_at(&self, home: &Path) -> Value {
        let saved: Value =
            serde_json::from_slice(&fs::read(home.join(CREDENTIALS_FILE)).unwrap()).unwrap();
        saved["sign_ins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| {
                entry["bases"]["api"] == saved["current"]["server"] && entry["namespace"] == "team"
            })
            .unwrap()
            .clone()
    }

    pub fn save_credentials(&self, entry: &Value) {
        let path = self.home().join(CREDENTIALS_FILE);
        let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let selected = saved["sign_ins"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|current| current["id"] == entry["id"])
            .unwrap();
        *selected = entry.clone();
        fs::write(path, saved.to_string()).unwrap();
    }

    pub fn cli(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lorebay"));
        command
            .args(arguments)
            .env_clear()
            .env("HOME", self.directory.path().join("home"))
            .env("LOREBAY_HOME", self.home())
            .current_dir(self.directory.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    pub async fn run(&self, arguments: &[&str]) -> Output {
        timeout(WAIT, self.cli(arguments).output())
            .await
            .unwrap()
            .unwrap()
    }

    pub async fn login_as(&self, username: &str) -> Output {
        let login = self.device_signing_in_as(username).await;
        self.decide_device_as(&login.code, "confirm", username)
            .await;
        let output = login.finish().await;
        assert_success(&output);
        output
    }

    pub async fn run_as(&self, username: &str, arguments: &[&str]) -> Output {
        timeout(
            WAIT,
            self.cli(arguments)
                .env("LOREBAY_HOME", self.directory.path().join(username))
                .output(),
        )
        .await
        .unwrap()
        .unwrap()
    }

    pub async fn device_signing_in(&self) -> DeviceSigningIn {
        let child = self
            .cli(&[
                "login",
                "--server",
                &self.url,
                "--device",
                "--json",
                "--no-browser",
            ])
            .spawn()
            .unwrap();
        DeviceSigningIn::start(child).await
    }

    pub async fn device_signing_in_as(&self, username: &str) -> DeviceSigningIn {
        let mut command = self.cli(&[
            "login",
            "--server",
            &self.url,
            "--device",
            "--json",
            "--no-browser",
        ]);
        command.env("LOREBAY_HOME", self.directory.path().join(username));
        DeviceSigningIn::start(command.spawn().unwrap()).await
    }

    pub async fn decide_device(&self, login: &DeviceSigningIn, decision: &str) {
        self.decide_device_as(&login.code, decision, &self.username)
            .await;
    }

    async fn decide_device_as(&self, code: &str, decision: &str, username: &str) {
        self.decide_device_in(code, decision, username, "team")
            .await;
    }

    pub async fn decide_device_in(
        &self,
        code: &str,
        decision: &str,
        username: &str,
        namespace: &str,
    ) {
        let person = self
            .internal_json(
                Method::POST,
                "/v1/me/sessions",
                json!({"method": "password", "login": username, "password": PASSWORD}),
                None,
            )
            .await;
        let read = self
            .internal_json(
                Method::GET,
                &format!("/v1/me/device-requests/{code}"),
                Value::Null,
                person["access_token"].as_str(),
            )
            .await;
        assert_eq!(read["user_code"], code);
        self.internal_json(
            Method::POST,
            &format!("/v1/me/device-requests/{code}"),
            if decision == "confirm" {
                json!({"decision": decision, "namespace": namespace})
            } else {
                json!({"decision": decision})
            },
            person["access_token"].as_str(),
        )
        .await;
    }

    pub async fn login(&self) -> Output {
        self.login_in("team").await
    }

    pub async fn login_in(&self, namespace: &str) -> Output {
        let login = self.device_signing_in().await;
        self.decide_device_in(&login.code, "confirm", &self.username, namespace)
            .await;
        let output = login.finish().await;
        assert_success(&output);
        output
    }

    pub async fn internal_json(
        &self,
        method: Method,
        path: &str,
        body: Value,
        token: Option<&str>,
    ) -> Value {
        self.request_json(method, &format!("{}{path}", self.internal_url), body, token)
            .await
    }

    pub async fn json(
        &self,
        method: Method,
        path: &str,
        body: Value,
        token: Option<&str>,
    ) -> Value {
        let prefix = if path.starts_with("/v1/") {
            self.api_prefix.as_str()
        } else {
            ""
        };
        self.request_json(method, &format!("{}{prefix}{path}", self.url), body, token)
            .await
    }

    async fn request_json(
        &self,
        method: Method,
        url: &str,
        body: Value,
        token: Option<&str>,
    ) -> Value {
        let mut request = self
            .client
            .request(method.clone(), url)
            .header("Lorebay-Client-Address", "127.0.0.1");
        if method != Method::GET {
            request = request
                .header("Idempotency-Key", Uuid::now_v7().to_string())
                .header(
                    "Lorebay-Device",
                    "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
                );
        }
        if method != Method::GET && body != Value::Null {
            request = request.json(&body);
        }
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        if !status.is_success() {
            panic!("{url}: HTTP {status}: {}", response.text().await.unwrap());
        }
        let status = response.status();
        if status == StatusCode::NO_CONTENT {
            return Value::Null;
        }
        let bytes = response.bytes().await.unwrap();
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| panic!("HTTP {status}: {}", String::from_utf8_lossy(&bytes)))
    }

    pub async fn namespace_id(&self, bearer: Option<&str>, slug: &str) -> String {
        let token = match bearer {
            Some(token) => token.to_owned(),
            None => self
                .internal_json(
                    Method::POST,
                    "/v1/me/sessions",
                    json!({"method":"password","login":self.username,"password":PASSWORD}),
                    None,
                )
                .await["access_token"]
                .as_str()
                .unwrap()
                .to_owned(),
        };
        let namespace = self
            .internal_json(
                Method::GET,
                &format!("/v1/namespaces/{slug}"),
                Value::Null,
                Some(&token),
            )
            .await;
        namespace["id"].as_str().unwrap().to_owned()
    }

    pub async fn team_id(&self) -> String {
        self.namespace_id(None, "team").await
    }

    pub async fn agent(&self, name: &str) -> Value {
        self.agent_as(name, &self.username).await
    }

    pub async fn agent_as(&self, name: &str, username: &str) -> Value {
        self.agent_in(name, username, "team").await
    }

    pub async fn agent_in(&self, name: &str, username: &str, namespace: &str) -> Value {
        self.agent_in_with_posts(name, username, namespace, false)
            .await
    }

    pub async fn posting_agent(&self, name: &str) -> Value {
        self.agent_in_with_posts(name, &self.username, "team", true)
            .await
    }

    async fn agent_in_with_posts(
        &self,
        name: &str,
        username: &str,
        namespace: &str,
        posts: bool,
    ) -> Value {
        let discovery: Value = self
            .client
            .get(format!("{}/v1/discovery", self.url))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let client = self
            .json(
                Method::POST,
                &oauth("/register"),
                json!({"client_name": name,
            "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "none"}),
                None,
            )
            .await;
        let person = self
            .internal_json(
                Method::POST,
                "/v1/me/sessions",
                json!({"method":"password","login":username,"password":PASSWORD}),
                None,
            )
            .await;
        let namespace_id = self
            .namespace_id(person["access_token"].as_str(), namespace)
            .await;
        let resource = format!(
            "{}/{namespace}/{namespace_id}",
            discovery["bases"]["mcp"]
                .as_str()
                .unwrap()
                .trim_end_matches('/')
        );
        let code = self
            .approve_agent(
                client["client_id"].as_str().unwrap(),
                &resource,
                person["access_token"].as_str().unwrap(),
                posts,
            )
            .await;
        let tokens = self
            .token(&[
                ("grant_type", "authorization_code"),
                ("client_id", client["client_id"].as_str().unwrap()),
                ("redirect_uri", REDIRECT),
                ("code", &code),
                ("code_verifier", VERIFIER),
            ])
            .await;
        self.join_agent(&person, &tokens, (name, username), namespace)
            .await;
        tokens
    }

    async fn join_agent(
        &self,
        person: &Value,
        agent: &Value,
        (name, username): (&str, &str),
        namespace: &str,
    ) {
        let root = format!("/v1/namespaces/{namespace}/spaces");
        let bearer = person["access_token"].as_str();
        let spaces = self
            .internal_json(
                Method::GET,
                &format!("{root}?limit=100"),
                Value::Null,
                bearer,
            )
            .await;
        let mut spaces = spaces["items"].as_array().unwrap().clone();
        spaces.retain(|space| space["role"].is_string());
        if spaces.is_empty() {
            spaces.push(
                self.internal_json(
                    Method::POST,
                    &root,
                    json!({"name":format!("Agent setup {username}")}),
                    bearer,
                )
                .await,
            );
        }
        for space in spaces {
            let path = format!("{root}/{}", space["id"].as_str().unwrap());
            let prompt = self
                .internal_json(
                    Method::GET,
                    &format!("{path}/join-prompt?tool=other"),
                    Value::Null,
                    bearer,
                )
                .await;
            let joined = self
                .json(
                    Method::POST,
                    &format!("{path}/join"),
                    json!({"name":name,"code":prompt["join_code"]}),
                    agent["access_token"].as_str(),
                )
                .await;
            assert!(matches!(
                joined["outcome"].as_str(),
                Some("done" | "waiting")
            ));
        }
    }

    async fn approve_agent(
        &self,
        client: &str,
        resource: &str,
        bearer: &str,
        posts: bool,
    ) -> String {
        let request = json!({"client_id":client,"redirect_uri":REDIRECT,"response_type":"code",
            "code_challenge":CHALLENGE,"code_challenge_method":"S256","resource":resource});
        let mut query_string = form_urlencoded::Serializer::new(String::new());
        for (key, value) in request.as_object().unwrap() {
            query_string.append_pair(key, value.as_str().unwrap());
        }
        let details = self
            .internal_json(
                Method::GET,
                &format!(
                    "/v1/me/sign-in-requests/authorize?{}",
                    query_string.finish()
                ),
                Value::Null,
                Some(bearer),
            )
            .await;
        assert_eq!(details["kind"], "first_sign_in");
        let namespace = details["tenant"]["slug"].as_str().unwrap();
        let body = self
            .internal_json(
                Method::POST,
                &format!("/v1/namespaces/{namespace}/sign-ins"),
                json!({"request":request,"decision":"connect","posts":posts}),
                Some(bearer),
            )
            .await;
        let redirect = Url::parse(body["redirect"].as_str().unwrap()).unwrap();
        query(&redirect, "code")
    }

    pub async fn token(&self, form: &[(&str, &str)]) -> Value {
        let response = self
            .client
            .post(format!("{}{}", self.url, oauth("/token")))
            .form(form)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        response.json().await.unwrap()
    }

    /// The access token of a new browser session.
    pub async fn web_session(&self, username: &str) -> String {
        let person = self
            .internal_json(
                Method::POST,
                "/v1/me/sessions",
                json!({"method": "password", "login": username, "password": PASSWORD}),
                None,
            )
            .await;
        person["access_token"].as_str().unwrap().to_owned()
    }

    /// Approves in the person's signed-in browser, the one place an Approval counts from.
    pub async fn web_approve(&self, space: &str, key: &str) -> Value {
        let person = self.web_session(&self.username).await;
        self.internal_json(
            Method::POST,
            &format!("/v1/namespaces/team/spaces/{space}/requests/{key}/approve"),
            json!({}),
            Some(&person),
        )
        .await
    }

    pub async fn web_decide_agent(&self, agent: &str, space: &str, decision: &str) -> Value {
        let person = self.web_session(&self.username).await;
        self.internal_json(
            Method::POST,
            &format!("/v1/namespaces/team/agents/{agent}/{decision}"),
            json!({"space": space}),
            Some(&person),
        )
        .await
    }

    pub async fn pending_agent_join(&self, space: &str, name: &str) -> (String, String, String) {
        self.agent(name).await;
        let agents = self.run(&["agent", "list", "--json"]).await;
        assert_success(&agents);
        let agent = list_items(&agents)
            .into_iter()
            .find(|row| row["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let requests = self
            .run(&["request", "list", "--space", space, "--json"])
            .await;
        assert_success(&requests);
        let request = list_items(&requests)
            .into_iter()
            .find(|row| {
                row["kind"] == "approval"
                    && row["agent_join"].is_object()
                    && row["requester_agent_id"] == agent
            })
            .unwrap();
        let key = request["key"].as_str().unwrap().to_owned();
        let id = request["id"].as_str().unwrap().to_owned();
        (agent, key, id)
    }

    pub fn browser_opener(&self) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let marker = self.directory.path().join("browser-opened");
        let opener = self.directory.path().join("opener");
        fs::write(
            &opener,
            format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).unwrap();
        (opener, marker)
    }

    pub async fn wait_for_browser_url(&self, marker: &Path) -> String {
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if let Ok(url) = fs::read_to_string(marker)
                && !url.is_empty()
            {
                return url;
            }
            sleep(Duration::from_millis(25)).await;
        }
        panic!("browser opener did not capture URL");
    }

    pub fn stop(&mut self) {
        self.process.0.kill().unwrap();
        self.process.0.wait().unwrap();
    }

    pub async fn add_users(&mut self, usernames: &[&str]) {
        self.stop();
        let path = self.directory.path().join("users.json");
        let mut users: Vec<Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let hash = users[0]["password_hash"].clone();
        users.extend(
            usernames
                .iter()
                .map(|username| json!({"username": username, "password_hash": hash})),
        );
        fs::write(&path, serde_json::to_string(&users).unwrap()).unwrap();
        self.process = Daemon::start(&self.directory);
        assert!(
            ready(
                &self.client,
                &format!("{}{}", self.url, self.api_prefix),
                &self.internal_url,
                &mut self.process,
                &self.username
            )
            .await
        );
    }

    pub async fn remove_second_user(&mut self) {
        self.stop();
        let path = self.directory.path().join("users.json");
        let mut users: Vec<Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        users.retain(|user| user["username"] != SECOND_USERNAME);
        fs::write(&path, serde_json::to_string(&users).unwrap()).unwrap();
        self.process = Daemon::start(&self.directory);
        assert!(
            ready(
                &self.client,
                &format!("{}{}", self.url, self.api_prefix),
                &self.internal_url,
                &mut self.process,
                &self.username
            )
            .await
        );
    }

    pub async fn set_access_lifetime(&mut self, seconds: u64) {
        self.reconfigure(|config| {
            config["sign_in"]["advanced"]["access_token"] = json!(format!("{seconds}s"));
        })
        .await;
    }

    pub async fn rename_org(&mut self, slug: &str) {
        self.reconfigure(|config| config["org"]["slug"] = json!(slug))
            .await;
    }

    async fn reconfigure(&mut self, change: impl FnOnce(&mut Value)) {
        self.stop();
        let path = self.directory.path().join("server.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut config);
        fs::write(&path, config.to_string()).unwrap();
        self.process = Daemon::start(&self.directory);
        assert!(
            ready(
                &self.client,
                &format!("{}{}", self.url, self.api_prefix),
                &self.internal_url,
                &mut self.process,
                &self.username
            )
            .await
        );
    }

    pub async fn enable_username_changes(&mut self) {
        self.stop();
        let path = self.directory.path().join("server.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        config.as_object_mut().unwrap().remove("users_file");
        fs::write(&path, config.to_string()).unwrap();
        self.process = Daemon::start(&self.directory);
        assert!(
            ready_only(
                &self.client,
                &format!("{}{}", self.url, self.api_prefix),
                &mut self.process,
            )
            .await
        );
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.0.kill();
        let _ = self.process.0.wait();
        if let Some(database) = self.postgres.take() {
            thread::spawn(move || {
                Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(database.remove())
                    .unwrap()
            })
            .join()
            .unwrap();
        }
    }
}

impl DeviceSigningIn {
    /// The result, read while the command may still be running.
    pub async fn result_line(&mut self) -> String {
        let stdout = self.login.child.stdout.as_mut().unwrap();
        let mut line = String::new();
        timeout(WAIT, BufReader::new(stdout).read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        line
    }

    pub async fn start(mut child: Child) -> Self {
        let mut stderr = BufReader::new(child.stderr.take().unwrap());
        let mut lines: Vec<String> = Vec::new();
        for _ in 0..4 {
            let mut line = String::new();
            if timeout(WAIT, stderr.read_line(&mut line))
                .await
                .unwrap()
                .unwrap()
                == 0
            {
                let output = timeout(WAIT, child.wait_with_output())
                    .await
                    .unwrap()
                    .unwrap();
                let detail = lines
                    .first()
                    .filter(|line| !line.starts_with("Open this address"));
                panic!(
                    "device sign-in stderr ended after {} line(s) (first={detail:?}), status={:?}, stdout={:?}",
                    lines.len(),
                    output.status.code(),
                    String::from_utf8_lossy(&output.stdout),
                );
            }
            lines.push(line);
        }
        let link = Url::parse(
            lines[0]
                .trim()
                .strip_prefix("Open this address to sign in: ")
                .unwrap(),
        )
        .unwrap();
        let code = lines[1]
            .trim()
            .strip_prefix("Enter this code: ")
            .unwrap()
            .to_owned();
        let complete =
            Url::parse(lines[2].trim().strip_prefix("Or open this link: ").unwrap()).unwrap();
        assert!(lines[3].contains(&format!(
            "Code {code}. Confirm in your browser only if it shows this code."
        )));
        assert_eq!(query(&complete, "code"), code);
        assert_eq!(link.origin(), complete.origin());
        Self {
            code,
            complete,
            link: link.clone(),
            login: SigningIn {
                child,
                stderr,
                prefix: lines.concat().into_bytes(),
            },
        }
    }

    pub async fn finish(self) -> Output {
        self.login.finish().await
    }
}

impl SigningIn {
    pub async fn finish(mut self) -> Output {
        timeout(WAIT, async {
            let mut rest = Vec::new();
            let (output, read) = tokio::join!(
                self.child.wait_with_output(),
                self.stderr.read_to_end(&mut rest)
            );
            read.unwrap();
            let mut output = output.unwrap();
            self.prefix.extend(rest);
            output.stderr = self.prefix;
            output
        })
        .await
        .unwrap()
    }
}

pub fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn done_body(output: &Output) -> Value {
    let mut result = body(output);
    assert_eq!(
        result.as_object_mut().unwrap().remove("outcome"),
        Some(json!("done"))
    );
    result
}

pub fn body(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

pub fn query(url: &Url, key: &str) -> String {
    url.query_pairs()
        .find(|(name, _)| name == key)
        .unwrap()
        .1
        .into_owned()
}

async fn prepare_database(directory: &TempDir, settings: &Value) -> Option<PostgresDatabase> {
    static POSTGRES: PostgresTemplate = PostgresTemplate::new();
    static SQLITE: SqliteTemplate = SqliteTemplate::new();
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return Some(POSTGRES.copy(migrate_daemon).await.unwrap());
    }
    if settings.get("database_url").is_none() && settings.get("data_directory").is_none() {
        let data = directory.path().join("data");
        if !data.try_exists().unwrap() {
            fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
            SQLITE
                .copy_to(&data.join("lorebay.sqlite3"), async |path| {
                    migrate_daemon(&format!("sqlite:{}", path.display())).await
                })
                .await
                .unwrap();
        }
    }
    None
}

async fn migrate_daemon(url: &str) -> Result<()> {
    let directory = tempdir()?;
    let config = directory.path().join("config.json");
    fs::write(
        &config,
        json!({
            "data_directory": directory.path().join("data"),
            "database_url": url,
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"bootstrap": false}
        })
        .to_string(),
    )?;
    // Removing an absent address runs startup migrations before tenant and key creation.
    let output = timeout(
        DAEMON_MIGRATION_TIMEOUT,
        Command::new(server_binary())
            .arg("--config")
            .arg(config)
            .args(["allowlist", "remove", "fixture@example.test"])
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(
        output.status.success(),
        "could not migrate the daemon fixture: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn server_config(
    directory: &TempDir,
    settings: &Value,
    address: SocketAddr,
    internal_address: SocketAddr,
) -> Value {
    let url = format!("http://{address}");
    let admin = scenario_username(directory);
    let mut config = json!({"listen_address": address.to_string(), "bases":{"web":url},
        "internal_listen_address": internal_address.to_string(),
        "render_listen_address": "127.0.0.1:0",
        "users_file": directory.path().join("users.json"), "data_directory": directory.path().join("data"),
        "server_admins": [{"name": admin, "username": admin}],
        "database_url": format!("sqlite:{}", directory.path().join("data/lorebay.sqlite3").display()),
        "org": {"name":"Team", "slug":"team"},
        // Asks for approval need a web process. Nothing listens here, and no test reads its pages.
        "web_process_url": "http://127.0.0.1:9",
        "identity": {"hash_key": TEST_HASH_KEY},
        "sign_in": {"advanced": {"registration": {"per_hour": 1000}}}});
    merge_settings(&mut config, settings);
    if let Some(api) = config["bases"]["api"].as_str() {
        let mut api = Url::parse(api).unwrap();
        if api.port() == Some(0) {
            api.set_port(Some(address.port())).unwrap();
        }
        config["bases"]["api"] = json!(api.as_str());
    }
    config
}

fn scenario_username(directory: &TempDir) -> String {
    directory
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_ascii_lowercase()
        .replace(|character: char| !character.is_ascii_alphanumeric(), "-")
        .trim_matches('-')
        .to_owned()
}

fn write_users(path: &Path, username: &str) {
    let hash = fixture_password_hash(PASSWORD).unwrap();
    let users: Vec<_> = [username, SECOND_USERNAME]
        .into_iter()
        .map(|username| json!({"username":username,"password_hash":hash}))
        .collect();
    fs::write(path, serde_json::to_string(&users).unwrap()).unwrap();
}

async fn ready(
    client: &Client,
    url: &str,
    internal_url: &str,
    process: &mut Daemon,
    username: &str,
) -> bool {
    ready_with(client, url, process, Some((internal_url, username))).await
}

async fn ready_only(client: &Client, url: &str, process: &mut Daemon) -> bool {
    ready_with(client, url, process, None).await
}

async fn ready_with(
    client: &Client,
    url: &str,
    process: &mut Daemon,
    owner: Option<(&str, &str)>,
) -> bool {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if process.0.try_wait().unwrap().is_some() {
            return false;
        }
        if let Ok(response) = client
            .get(format!(
                "{}/readyz",
                Url::parse(url).unwrap().origin().ascii_serialization()
            ))
            .send()
            .await
            && response.status() == StatusCode::OK
            && match owner {
                Some((internal_url, username)) => owns_server(client, internal_url, username).await,
                None => true,
            }
            && process.0.try_wait().unwrap().is_none()
        {
            return true;
        }
        sleep(Duration::from_millis(5)).await;
    }
    false
}

async fn owns_server(client: &Client, internal_url: &str, username: &str) -> bool {
    let Ok(response) = client
        .post(format!("{internal_url}/v1/me/sessions"))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .header(
            "Lorebay-Device",
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        )
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"method": "password", "login": username, "password": PASSWORD}))
        .send()
        .await
    else {
        return false;
    };
    if response.status() != StatusCode::CREATED {
        return false;
    }
    let Ok(body) = response.json::<Value>().await else {
        return false;
    };
    let Some(token) = body["access_token"].as_str() else {
        return false;
    };
    client
        .delete(format!("{internal_url}/v1/sign-in"))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(token)
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .send()
        .await
        .is_ok_and(|response| response.status() == StatusCode::OK)
}

fn server_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lorebay")).with_file_name("lorebayd")
}

async fn free_address() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    address
}

struct Daemon(ServerChild);

impl Daemon {
    fn start(directory: &TempDir) -> Self {
        Self(
            ServerCommand::new(server_binary())
                .arg("--config")
                .arg(directory.path().join("server.json"))
                .env_clear()
                .env("TOKIO_WORKER_THREADS", "2")
                .stdin(Stdio::null())
                .stdout(File::create(directory.path().join("server.log")).unwrap())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap(),
        )
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn merge_settings(config: &mut Value, settings: &Value) {
    for (key, value) in settings.as_object().unwrap() {
        if let (Some(existing), Some(overrides)) = (config[key].as_object_mut(), value.as_object())
        {
            existing.extend(overrides.clone());
        } else {
            config[key] = value.clone();
        }
    }
}

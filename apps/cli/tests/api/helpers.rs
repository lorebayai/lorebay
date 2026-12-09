use std::fs::{self, File};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child as ServerChild, Command as ServerCommand, Output, Stdio};
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStderr, Command};
use tokio::time::{Instant, sleep, timeout};
use url::Url;

const TEST_HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

mod addresses;
mod agent_files;
mod device;
mod knowledge;
mod knowledge_history;
mod output;
mod person_requests;
mod revisions;
mod task_deletion;
mod task_filters;
mod tasks;
mod team;
pub use addresses::*;
pub use agent_files::*;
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
    pub client: Client,
    pub directory: TempDir,
    pub url: String,
    pub internal_url: String,
    pub username: String,
}

pub struct SigningIn {
    pub link: Url,
    child: Child,
    stderr: BufReader<ChildStderr>,
    prefix: Vec<u8>,
}

pub struct DeviceSigningIn {
    pub code: String,
    pub link: Url,
    login: SigningIn,
}

impl Server {
    pub async fn start() -> Self {
        Self::configured(json!({})).await
    }

    pub async fn configured(settings: Value) -> Self {
        let directory = TempDir::new().unwrap();
        let username = directory
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_ascii_lowercase()
            .replace(|character: char| !character.is_ascii_alphanumeric(), "-")
            .trim_matches('-')
            .to_owned();
        let users = directory.path().join("users.json");
        write_users(&users, &username).await;
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(HTTP_WAIT)
            .build()
            .unwrap();
        for _ in 0..10 {
            let address = free_address().await;
            let internal_address = free_address().await;
            let url = format!("http://{address}");
            let internal_url = format!("http://{internal_address}");
            let mut config = json!({"listen_address": address.to_string(), "bases":{"web":url},
                "internal_listen_address": internal_address.to_string(),
                "render_listen_address": "127.0.0.1:0",
                "users_file": users, "data_directory": directory.path().join("data"),
                "database_url": format!("sqlite:{}", directory.path().join("data/lorebay.sqlite3").display()),
                "org": {"name":"Team", "slug":"team"},
                "identity": {"hash_key": TEST_HASH_KEY, "registration_rate_limit": 1000}});
            merge_settings(&mut config, &settings);
            let path = directory.path().join("server.json");
            fs::write(&path, config.to_string()).unwrap();
            let mut process = Daemon(
                ServerCommand::new(server_binary())
                    .args(["--config"])
                    .arg(path)
                    .env_clear()
                    .stdin(Stdio::null())
                    .stdout(File::create(directory.path().join("server.log")).unwrap())
                    .stderr(Stdio::inherit())
                    .spawn()
                    .unwrap(),
            );
            if ready(&client, &url, &mut process, &username).await {
                return Self {
                    client,
                    directory,
                    url,
                    internal_url,
                    username,
                    process,
                };
            }
        }
        panic!("lorebayd could not start on a free port");
    }

    pub fn home(&self) -> PathBuf {
        self.directory.path().join("cli")
    }

    pub fn credentials(&self) -> Value {
        serde_json::from_slice(&fs::read(self.home().join(CREDENTIALS_FILE)).unwrap()).unwrap()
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

    pub async fn signing_in(&self, arguments: &[&str]) -> SigningIn {
        let child = self.cli(arguments).spawn().unwrap();
        SigningIn::start(child).await
    }

    pub async fn login_as(&self, username: &str) -> Output {
        let login = self.device_signing_in_as(username).await;
        self.decide_device_as(&login, "confirm", username).await;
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
            .cli(&["login", &self.url, "--device", "--output", "json"])
            .spawn()
            .unwrap();
        DeviceSigningIn::start(child).await
    }

    async fn device_signing_in_as(&self, username: &str) -> DeviceSigningIn {
        let mut command = self.cli(&["login", &self.url, "--device", "--output", "json"]);
        command.env("LOREBAY_HOME", self.directory.path().join(username));
        DeviceSigningIn::start(command.spawn().unwrap()).await
    }

    pub async fn decide_device(&self, login: &DeviceSigningIn, decision: &str) {
        self.decide_device_as(login, decision, &self.username).await;
    }

    async fn decide_device_as(&self, login: &DeviceSigningIn, decision: &str, username: &str) {
        assert_eq!(
            self.client
                .get(login.link.clone())
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        let person = self.person_as(username).await;
        let read = self
            .internal_json(
                Method::GET,
                &format!("/v1/me/device-requests/{}", login.code),
                Value::Null,
                person["access_token"].as_str(),
            )
            .await;
        assert_eq!(read["user_code"], login.code);
        self.internal_json(
            Method::POST,
            &format!("/v1/me/device-requests/{}", login.code),
            json!({"decision": decision}),
            person["access_token"].as_str(),
        )
        .await;
        self.json(
            Method::DELETE,
            &api("/sign-in"),
            Value::Null,
            person["access_token"].as_str(),
        )
        .await;
    }

    pub async fn login(&self) -> Output {
        let login = self.device_signing_in().await;
        self.decide_device(&login, "confirm").await;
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
        let prefix = if path.starts_with("/v1/") { "/api" } else { "" };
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
        let mut request = self.client.request(method.clone(), url);
        if method != Method::GET && body != Value::Null {
            request = request.json(&body);
        }
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.unwrap();
        assert!(response.status().is_success(), "{}", response.status());
        response.json().await.unwrap()
    }

    pub async fn person(&self) -> Value {
        self.person_as(&self.username).await
    }

    async fn person_as(&self, username: &str) -> Value {
        self.json(
            Method::POST,
            &api("/sign-in"),
            json!({"username": username, "password": PASSWORD}),
            None,
        )
        .await
    }

    pub async fn decide(&self, link: &Url, decision: &str) {
        self.decide_as(link, decision, &self.username).await;
    }

    async fn decide_as(&self, link: &Url, decision: &str, username: &str) {
        assert_eq!(
            self.client.get(link.clone()).send().await.unwrap().status(),
            StatusCode::OK
        );
        let person = self.person_as(username).await;
        let mut request = parameters(link);
        self.json(
            Method::POST,
            &api("/authorization-request"),
            request.clone(),
            person["access_token"].as_str(),
        )
        .await;
        request["decision"] = json!(decision);
        let body = self
            .json(
                Method::POST,
                &api("/authorization-decision"),
                request,
                person["access_token"].as_str(),
            )
            .await;
        self.json(
            Method::DELETE,
            &api("/sign-in"),
            Value::Null,
            person["access_token"].as_str(),
        )
        .await;
        let redirect = body["redirect_url"].as_str().unwrap();
        assert_eq!(
            self.client.get(redirect).send().await.unwrap().status(),
            StatusCode::OK
        );
    }

    pub async fn agent(&self, name: &str) -> Value {
        self.agent_as(name, &self.username).await
    }

    pub async fn agent_as(&self, name: &str, username: &str) -> Value {
        let client = self
            .json(
                Method::POST,
                &oauth("/register"),
                json!({"client_name": "Scenario client",
            "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "none"}),
                None,
            )
            .await;
        let person = self.person_as(username).await;
        let body = self
            .json(
                Method::POST,
                &api("/authorization-decision"),
                json!({
            "client_id": client["client_id"], "redirect_uri": REDIRECT, "response_type": "code",
            "code_challenge": CHALLENGE, "code_challenge_method": "S256", "decision": "approve",
            "agent_name": name, "resource": format!("{}/mcp", self.url)}),
                person["access_token"].as_str(),
            )
            .await;
        let redirect = Url::parse(body["redirect_url"].as_str().unwrap()).unwrap();
        let code = query(&redirect, "code");
        self.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", client["client_id"].as_str().unwrap()),
            ("redirect_uri", REDIRECT),
            ("code", &code),
            ("code_verifier", VERIFIER),
        ])
        .await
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

    pub fn stop(&mut self) {
        self.process.0.kill().unwrap();
        self.process.0.wait().unwrap();
    }

    pub async fn set_access_lifetime(&mut self, seconds: u64) {
        self.stop();
        let path = self.directory.path().join("server.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        config["identity"]["access_token_lifetime_seconds"] = json!(seconds);
        fs::write(&path, config.to_string()).unwrap();
        self.process = Daemon(
            ServerCommand::new(server_binary())
                .arg("--config")
                .arg(path)
                .env_clear()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        assert!(ready(&self.client, &self.url, &mut self.process, &self.username).await);
    }
}

impl DeviceSigningIn {
    pub async fn start(mut child: Child) -> Self {
        let mut stderr = BufReader::new(child.stderr.take().unwrap());
        let mut lines = Vec::new();
        for _ in 0..4 {
            let mut line = String::new();
            assert_ne!(
                timeout(WAIT, stderr.read_line(&mut line))
                    .await
                    .unwrap()
                    .unwrap(),
                0
            );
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
        assert!(lines[3].contains("Check that the code in the browser matches"));
        assert_eq!(query(&complete, "user_code"), code);
        assert_eq!(link.origin(), complete.origin());
        Self {
            code,
            link: link.clone(),
            login: SigningIn {
                link,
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
    pub async fn start(mut child: Child) -> Self {
        let mut stderr = BufReader::new(child.stderr.take().unwrap());
        let mut prefix = String::new();
        timeout(WAIT, stderr.read_line(&mut prefix))
            .await
            .unwrap()
            .unwrap();
        let link = Url::parse(
            prefix
                .trim()
                .strip_prefix("Open this URL to sign in: ")
                .unwrap(),
        )
        .unwrap();
        Self {
            link,
            child,
            stderr,
            prefix: prefix.into_bytes(),
        }
    }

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

pub fn parameters(link: &Url) -> Value {
    Value::Object(
        link.query_pairs()
            .map(|(name, value)| (name.into_owned(), json!(value)))
            .collect(),
    )
}

async fn write_users(path: &PathBuf, username: &str) {
    let hash = password_hash().await;
    fs::write(
        path,
        json!([
            {"username": username, "password_hash": hash},
            {"username": SECOND_USERNAME, "password_hash": hash}
        ])
        .to_string(),
    )
    .unwrap();
}

async fn password_hash() -> String {
    let mut child = Command::new(server_binary())
        .arg("hash-password")
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(PASSWORD.as_bytes())
        .await
        .unwrap();
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

async fn ready(client: &Client, url: &str, process: &mut Daemon, username: &str) -> bool {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if process.0.try_wait().unwrap().is_some() {
            return false;
        }
        if let Ok(response) = client.get(format!("{url}/readyz")).send().await
            && response.status() == StatusCode::OK
            && owns_server(client, url, username).await
            && process.0.try_wait().unwrap().is_none()
        {
            return true;
        }
        sleep(Duration::from_millis(25)).await;
    }
    false
}

async fn owns_server(client: &Client, url: &str, username: &str) -> bool {
    let Ok(response) = client
        .post(format!("{url}/api{}", api("/sign-in")))
        .json(&json!({"username": username, "password": PASSWORD}))
        .send()
        .await
    else {
        return false;
    };
    if response.status() != StatusCode::OK {
        return false;
    }
    let Ok(body) = response.json::<Value>().await else {
        return false;
    };
    let Some(token) = body["access_token"].as_str() else {
        return false;
    };
    client
        .delete(format!("{url}/api{}", api("/sign-in")))
        .bearer_auth(token)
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

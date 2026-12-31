use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, timeout};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};

use crate::helpers::{
    AGENT_FILE_BYTES, CREDENTIALS_FILE, DeviceSigningIn, SECOND_USERNAME, Server, WAIT,
    agents_path, api, approve_on_step_up_page, ask_request, assert_json_error, assert_signed_out,
    assert_success, assert_usage, body, create, create_entry, create_person_request, create_task,
    expected_device_name, knowledge_json, list_items, next_command, oauth, output_args,
    path_commands, run_list_hint, show_entry, show_person_request, space_path,
};

#[tokio::test]
async fn path_arguments_fail_without_request_when_segment_is_empty_or_dot() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Keep team").await;
    let agent = proxy.server.agent("Keep agent").await;
    let path = proxy.server.home().join(CREDENTIALS_FILE);
    let original = fs::read(&path).unwrap();
    let mut saved = proxy.server.credentials();
    saved["expires_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    let unchanged = fs::read(&path).unwrap();
    let calls = proxy.calls.load(Ordering::SeqCst);
    for mode in ["human", "json"] {
        for mut arguments in ["..", ".", ""].into_iter().flat_map(path_commands) {
            arguments.extend(output_args(mode, &[]));
            let output = proxy.server.run(&arguments).await;
            assert_eq!(output.status.code(), Some(2), "{arguments:?}");
            assert!(output.stdout.is_empty());
            assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
            if mode == "json" {
                assert_usage(&output);
            }
            assert_eq!(proxy.calls.load(Ordering::SeqCst), calls, "{arguments:?}");
            assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 0);
        }
    }
    assert_eq!(fs::read(&path).unwrap(), unchanged);
    fs::write(&path, &original).unwrap();
    assert_context_refusals(&proxy, &space, &agent).await;
    for (group, verb, target, expected_calls) in [
        ("knowledge", "show", "missing /?&%+é", 1),
        ("request", "show", "missing /?&%+é", 1),
        ("file", "download", "missing ?&%+é", 1),
        ("file", "download", "missing /?&%+é", 0),
    ] {
        let before = proxy.calls.load(Ordering::SeqCst);
        let refused = proxy
            .server
            .run(&[group, verb, target, "--space", &space, "--json"])
            .await;
        assert_eq!(refused.status.code(), Some(4));
        assert_eq!(
            serde_json::from_slice::<Value>(&refused.stderr).unwrap()["code"],
            "not_found.generic"
        );
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before + expected_calls);
    }

    let shown = proxy.server.run(&["space", "show", &space, "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["name"], "Keep team");
    assert!(body(&shown)["about"].is_null());
    let agents = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_success(&agents);
    assert_eq!(list_items(&agents)[0]["name"], "Keep agent");
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires a continuation hint."
)]
pub(super) async fn assert_rule_continuation(proxy: &Proxy, space: &str, keys: &[String]) {
    for key in keys {
        knowledge_json(
            &proxy.server,
            &[
                "rule",
                key,
                "--space",
                space,
                "--version",
                "1",
                "--rule",
                "true",
            ],
        )
        .await;
    }
    proxy.fault.store(RULE_PAGE_ONE, Ordering::SeqCst);
    let args = ["knowledge", "rules", "--space", space];
    let human = proxy.server.run(&args).await;
    assert_success(&human);
    assert!(String::from_utf8_lossy(&human.stdout).contains("1 of 2 shown."));
    assert!(
        String::from_utf8_lossy(&human.stderr).starts_with("Next page: lorebay knowledge rules ")
    );
    let mut args = args.to_vec();
    args.push("--json");
    let first = proxy.server.run(&args).await;
    assert_success(&first);
    assert!(first.stderr.is_empty());
    let rows = list_items(&first);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["usage"]["count"], 2);
    assert_eq!(rows[1]["usage"]["share"], 1);
    let hint = next_command(&first).unwrap();
    let last = run_list_hint(&proxy.server, &hint).await;
    assert_success(&last);
    assert!(next_command(&last).is_none());
    assert_eq!(list_items(&last).len(), 2);
    proxy.fault.store(0, Ordering::SeqCst);
}

#[tokio::test]
async fn space_create_retries_in_progress_write_with_the_same_key() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    for (fault, name) in [
        (WRITE_IN_PROGRESS_ZERO, "Zero retry"),
        (WRITE_IN_PROGRESS, "Explicit retry"),
        (WRITE_IN_PROGRESS_DEFAULT, "Default retry"),
    ] {
        proxy.requests.lock().await.clear();
        proxy.fault.store(fault, Ordering::SeqCst);
        let output = proxy.server.run(&["space", "create", name, "--json"]).await;
        let requests = proxy.requests.lock().await;
        assert_success(&output);
        assert_eq!(body(&output)["name"], name);
        assert_eq!(
            requests.len(),
            if fault == WRITE_IN_PROGRESS { 4 } else { 2 }
        );
        for repeated in &requests[1..] {
            assert_eq!(requests[0]["key"], repeated["key"]);
            assert_eq!(requests[0]["body"], repeated["body"]);
        }
        assert_eq!(requests.last().unwrap()["status"], 201);
        if fault == WRITE_IN_PROGRESS {
            assert_eq!(requests[1]["status"], 401);
            assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 1);
        }
        assert!(pending_writes(&proxy).is_empty());
    }
}

#[tokio::test]
async fn agent_list_recovers_when_refresh_response_was_lost() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let mut saved = proxy.server.credentials();
    saved["expires_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    let before = fs::read(proxy.server.home().join(CREDENTIALS_FILE)).unwrap();
    proxy.fault.store(LOSE_REFRESH, Ordering::SeqCst);
    let first = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_eq!(first.status.code(), Some(8));
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 1);
    assert!(before == fs::read(proxy.server.home().join(CREDENTIALS_FILE)).unwrap());
    let retry = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_success(&retry);
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 2);
    let after = fs::read(proxy.server.home().join(CREDENTIALS_FILE)).unwrap();
    assert_ne!(after, before);
    let again = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_success(&again);
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 2);
    for mode in ["human", "json"] {
        proxy.login().await;
        let mut saved = proxy.server.credentials();
        saved["expires_at"] = json!(0);
        proxy.server.save_credentials(&saved);
        proxy.fault.store(REFRESH_ENDED, Ordering::SeqCst);
        let ended = proxy
            .server
            .run(&output_args(mode, &["agent", "list"]))
            .await;
        assert_eq!(ended.status.code(), Some(3));
        let expected = "This CLI's sign-in ended: Terminal was signed out. Run lorebay login --server 127.0.0.1.";
        if mode == "json" {
            let error: Value = serde_json::from_slice(&ended.stderr).unwrap();
            assert_eq!(error["code"], "cli_sign_in.ended");
            assert_eq!(error["detail"], expected);
        } else {
            assert_eq!(
                String::from_utf8_lossy(&ended.stderr),
                format!("{expected}\n")
            );
        }
        assert_signed_out(&proxy.server);
    }
}

#[tokio::test]
async fn refresh_reports_deleted_account_for_person_and_run() {
    let proxy = Proxy::start().await;
    for run in [false, true] {
        for mode in ["human", "json"] {
            proxy.login().await;
            let mut saved = proxy.server.credentials();
            saved["expires_at"] = json!(0);
            proxy.server.save_credentials(&saved);
            proxy.fault.store(REFRESH_DELETED, Ordering::SeqCst);
            let args = output_args(mode, &["agent", "list"]);
            let mut command = proxy.server.cli(&args);
            if run {
                command
                    .env("LOREBAY_RUN_CREDENTIAL", "client.credential")
                    .env("LOREBAY_SERVER", &proxy.url);
            }
            let output = timeout(WAIT, command.output()).await.unwrap().unwrap();
            assert_eq!(output.status.code(), Some(3));
            if mode == "json" {
                let error: Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(error["code"], "caller.account_deleted");
                assert_eq!(error["detail"], "This account was deleted.");
            } else {
                assert_eq!(
                    String::from_utf8_lossy(&output.stderr),
                    "This account was deleted.\n"
                );
            }
            if !run {
                assert_signed_out(&proxy.server);
            }
        }
    }
    proxy.login().await;
    let mut saved = proxy.server.credentials();
    saved["expires_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    proxy.fault.store(REFRESH_UNKNOWN, Ordering::SeqCst);
    let output = proxy.server.run(&["agent", "list", "--json"]).await;
    let error = assert_json_error(&output, 3, "cli.login_required");
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .starts_with("Not signed in to")
    );
    assert_signed_out(&proxy.server);
}

#[tokio::test]
async fn agent_list_refuses_redirect_to_another_server() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = trap.local_addr().unwrap();
    let saved = proxy.server.credentials();
    fs::write(
        proxy.server.directory.path().join("redirect"),
        format!("http://{address}/trap"),
    )
    .unwrap();
    proxy.fault.store(REDIRECT_CALL, Ordering::SeqCst);
    let output = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    assert!(
        timeout(Duration::from_millis(100), trap.accept())
            .await
            .is_err()
    );
    for key in ["access_token", "refresh_token"] {
        assert!(!String::from_utf8_lossy(&output.stderr).contains(saved[key].as_str().unwrap()));
    }
    assert_success(&proxy.server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn login_refuses_metadata_endpoint_on_another_server() {
    let proxy =
        Proxy::configured(json!({"sign_in": {"advanced": {"device": {"code": "3s"}}}})).await;
    for fault in [NO_CLI_SIGN_IN, NO_OAUTH] {
        proxy.fault.store(fault, Ordering::SeqCst);
        let calls = proxy.calls.load(Ordering::SeqCst);
        let output = proxy
            .server
            .run(&["login", "--server", &proxy.url, "--no-browser", "--json"])
            .await;
        assert_eq!(output.status.code(), Some(7));
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "server.feature_unsupported");
        assert_eq!(
            error["detail"],
            "This Lorebay server doesn't support `login`."
        );
        assert_eq!(proxy.calls.load(Ordering::SeqCst), calls + 1);
        assert!(!proxy.server.home().join(CREDENTIALS_FILE).exists());
    }
    proxy.fault.store(CHANGE_METADATA, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&["login", "--server", &proxy.url, "--no-browser", "--json"])
        .await;
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("Open this URL"));
    assert!(!proxy.server.home().join(CREDENTIALS_FILE).exists());
}

#[tokio::test]
async fn login_device_retries_when_connection_is_interrupted() {
    let device = json!({"poll": "2s"});
    let requests = approved_device_polls(device, DEVICE_DISCONNECT, 3).await;
    assert!(requests[0]["status"].is_null());
    assert_poll_order(&requests[1..], &[]);
    assert_minimum_spacing(&requests[..1], 2000);
    assert_minimum_spacing(&requests[1..2], 4000);
    assert_minimum_spacing(&requests[2..], 2000);
}

#[tokio::test]
async fn server_failure_escapes_control_characters_in_human_output() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    for mode in ["human", "json"] {
        proxy.fault.store(CONTROL_CHARACTERS, Ordering::SeqCst);
        let output = proxy
            .server
            .run(&output_args(mode, &["agent", "list"]))
            .await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
        if mode == "human" {
            assert_eq!(
                output.stderr,
                b"Refused\\n\\u{1b}[31m: Detail\\n\\t\\r\\u{0}\\u{7}\\u{202e}\n"
            );
        } else {
            assert_eq!(
                serde_json::from_slice::<Value>(&output.stderr).unwrap(),
                control_character_error()
            );
        }
    }
}

const CHANGE_METADATA: u8 = 1;
const LOSE_REFRESH: u8 = 2;
const REDIRECT_CALL: u8 = 3;
const DEVICE_DISCONNECT: u8 = 5;
const CONTROL_CHARACTERS: u8 = 16;
const NO_CLI_SIGN_IN: u8 = 32;
const NO_OAUTH: u8 = 33;
const WRITE_IN_PROGRESS: u8 = 34;
const WRITE_IN_PROGRESS_DEFAULT: u8 = 35;
const WRITE_IN_PROGRESS_AGAIN: u8 = 37;
const REFRESH_ENDED: u8 = 38;
const REFRESH_DELETED: u8 = 83;
const REFRESH_UNKNOWN: u8 = 84;
const WRITE_IN_PROGRESS_ZERO: u8 = 39;
const WRITE_UNAUTHORIZED: u8 = 40;
const WRITE_DELAY_BODY: u8 = 41;
const RULE_PAGE_ONE: u8 = 50;
const WRITE_WAITING: u8 = 51;
const WRITE_NOTICE_WAITING: u8 = 82;
const WRITE_NOTICE_DONE: u8 = 81;
const NOTICE_ID: &str = "f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const NOTICE_ADDRESS: &str =
    "https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const NOTICE_SAY: &str = "A request is waiting · open in Lorebay: https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const WRITE_PARTLY_DONE: u8 = 52;
const WRITE_REFUSED: u8 = 53;
const LOSE_MEMBER_REMOVE: u8 = 56;
pub(super) const LOSE_CONTEXT_WRITE: u8 = 57;
pub(super) const LOSE_PERSON_REMOVE: u8 = 74;
pub(super) const LOSE_TASK_NOT_ME: u8 = 75;
pub(super) const DROP_TASK_NOT_ME: u8 = 76;
const LOSE_PROPOSAL_APPROVAL: u8 = 77;
const LOSE_GOAL_APPROVAL: u8 = 86;
pub(super) const FILE_DELETE_WITHOUT_PREVIEW: u8 = 80;
pub(super) const LOSE_FILE_TRIM: u8 = 83;
pub(super) const REFUSE_ENCODED_SLASH: u8 = 85;
const HOLD_AGENTS_50S: u8 = 87;
const STREAM_CHUNKS: u8 = 88;
const LOSE_COMMENT_ADD: u8 = 89;
const WRITE_IN_PROGRESS_5S: u8 = 90;
const ANSWER_HELD_CHANGED: u8 = 91;
const LOSE_REFUSED_ANSWER: u8 = 92;
const REFUSED_ANSWER_OUTCOME: u8 = 93;
const LOSE_AGENT_DECLINE: u8 = 94;
const HELD_CHANGED_DETAIL: &str = "Nothing was changed. Another answer is held on R-1: 'Stable'.";

#[derive(Debug, Default)]
struct DiscoveryOverride {
    strip_limits: bool,
    fail_once: bool,
    limits_patch: Option<Value>,
    gate: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
}

pub(super) struct Proxy {
    pub(super) server: Server,
    pub(super) url: String,
    pub(super) fault: Arc<AtomicU8>,
    pub(super) calls: Arc<AtomicUsize>,
    pub(super) discovery_calls: Arc<AtomicUsize>,
    pub(super) refreshes: Arc<AtomicUsize>,
    pub(super) requests: Arc<Mutex<Vec<Value>>>,
    pub(super) record_space_gets: Arc<AtomicBool>,
    record_device_requests: Arc<AtomicBool>,
    record_polls: Arc<AtomicBool>,
    strip_interval: Arc<AtomicBool>,
    discovery_override: Arc<Mutex<DiscoveryOverride>>,
    poll_intervals: Arc<Mutex<VecDeque<Option<u64>>>>,
    last_poll: Arc<Mutex<Option<Instant>>>,
    task: JoinHandle<()>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ProxyState {
    upstream: String,
    team_id: String,
    fault: Arc<AtomicU8>,
    calls: Arc<AtomicUsize>,
    discovery_calls: Arc<AtomicUsize>,
    refreshes: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Value>>>,
    record_space_gets: Arc<AtomicBool>,
    record_device_requests: Arc<AtomicBool>,
    record_polls: Arc<AtomicBool>,
    strip_interval: Arc<AtomicBool>,
    discovery_override: Arc<Mutex<DiscoveryOverride>>,
    poll_intervals: Arc<Mutex<VecDeque<Option<u64>>>>,
    redirect_path: PathBuf,
    last_poll: Arc<Mutex<Option<Instant>>>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Proxy {
    pub(super) async fn start() -> Self {
        Self::configured(json!({})).await
    }

    pub(super) async fn configured(settings: Value) -> Self {
        Self::with_timeout(settings, WAIT).await
    }

    #[expect(
        clippy::unwrap_used,
        reason = "The scenario fails immediately when its proxy cannot start."
    )]
    pub(super) async fn with_timeout(mut settings: Value, connection_timeout: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        settings["bases"]["web"] = json!(url);
        let server = Server::configured(settings).await;
        let fault = Arc::new(AtomicU8::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let discovery_calls = Arc::new(AtomicUsize::new(0));
        let refreshes = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let record_space_gets = Arc::new(AtomicBool::new(false));
        let record_device_requests = Arc::new(AtomicBool::new(false));
        let record_polls = Arc::new(AtomicBool::new(false));
        let strip_interval = Arc::new(AtomicBool::new(false));
        let discovery_override = Arc::new(Mutex::new(DiscoveryOverride::default()));
        let poll_intervals = Arc::new(Mutex::new(VecDeque::new()));
        let last_poll = Arc::new(Mutex::new(None));
        let state = ProxyState::builder()
            .upstream(server.url.clone())
            .team_id(server.team_id().await)
            .fault(fault.clone())
            .calls(calls.clone())
            .discovery_calls(discovery_calls.clone())
            .refreshes(refreshes.clone())
            .requests(requests.clone())
            .record_space_gets(record_space_gets.clone())
            .record_device_requests(record_device_requests.clone())
            .record_polls(record_polls.clone())
            .strip_interval(strip_interval.clone())
            .discovery_override(discovery_override.clone())
            .poll_intervals(poll_intervals.clone())
            .redirect_path(server.directory.path().join("redirect"))
            .last_poll(last_poll.clone())
            .build();
        let task = spawn_proxy(listener, state, connection_timeout);
        Self {
            server,
            url,
            fault,
            calls,
            discovery_calls,
            refreshes,
            requests,
            record_space_gets,
            record_device_requests,
            record_polls,
            strip_interval,
            discovery_override,
            poll_intervals,
            last_poll,
            task,
        }
    }

    #[expect(
        clippy::unwrap_used,
        reason = "The scenario requires its CLI process to start."
    )]
    pub(super) async fn device_login(&self) -> DeviceSigningIn {
        let child = self
            .server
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

    #[expect(
        clippy::unwrap_used,
        reason = "The scenario must observe polling before its deadline."
    )]
    async fn wait_for_polls(&self, count: usize) {
        timeout(WAIT, async {
            while self.requests.lock().await.len() < count {
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
    }

    pub(super) async fn login(&self) {
        self.login_in("team").await;
    }

    pub(super) async fn login_in(&self, namespace: &str) {
        let login = self.device_login().await;
        self.server
            .decide_device_in(&login.code, "confirm", &self.server.username, namespace)
            .await;
        assert_success(&login.finish().await);
        self.requests.lock().await.clear();
    }
}

fn spawn_proxy(
    listener: TcpListener,
    state: ProxyState,
    connection_timeout: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                Ok((socket, _)) = listener.accept() => {
                    let state = state.clone();
                    connections.spawn(async move {
                        let _ = timeout(connection_timeout, forward(socket, state)).await;
                    });
                },
                Some(_) = connections.join_next(), if !connections.is_empty() => {},
            }
        }
    })
}

async fn approved_device_polls(device: Value, fault: u8, polls: usize) -> Vec<Value> {
    let proxy = Proxy::configured(json!({"sign_in": {"advanced": {"device": device}}})).await;
    proxy.fault.store(fault, Ordering::SeqCst);
    let login = proxy.device_login().await;
    proxy.wait_for_polls(polls).await;
    proxy.server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    assert_success(&proxy.server.run(&["agent", "list"]).await);
    proxy.requests.lock().await.clone()
}

fn assert_poll_order(requests: &[Value], prefix: &[u16]) {
    assert!(requests.len() >= prefix.len() + 2);
    for (request, status) in requests.iter().zip(prefix) {
        assert_eq!(request["status"], *status);
    }
    for request in &requests[prefix.len()..requests.len() - 1] {
        assert_eq!(request["status"], 400);
    }
    assert_eq!(requests[requests.len() - 1]["status"], 200);
}

fn assert_minimum_spacing(requests: &[Value], milliseconds: u64) {
    for request in requests {
        assert!(
            request["elapsed_ms"]
                .as_u64()
                .is_some_and(|elapsed| elapsed >= milliseconds),
            "Poll spacing {} ms is below {milliseconds} ms",
            request["elapsed_ms"]
        );
    }
}

async fn forward(mut socket: TcpStream, state: ProxyState) -> io::Result<()> {
    let (request, headers, body) = read_request(&mut socket).await?;
    // The faults and the recorded requests name the org by slug, whichever name the CLI sent.
    let headers = headers.replace(&state.team_id, "team");
    let request = limited_rule_request(request, &headers, state.fault.load(Ordering::SeqCst));
    state.calls.fetch_add(1, Ordering::SeqCst);
    let refresh = headers.starts_with(&format!("POST {} ", oauth("/token")))
        && form_value(&body, "grant_type").as_deref() == Some("refresh_token");
    if refresh {
        state.refreshes.fetch_add(1, Ordering::SeqCst);
    }
    let device = headers.starts_with(&format!("POST {} ", oauth("/token")))
        && form_value(&body, "grant_type").is_some_and(|grant| grant.starts_with("urn:"));
    let started = Instant::now();
    if headers.starts_with(&format!("POST {} ", oauth("/device"))) {
        *state.last_poll.lock().await = Some(started);
    }
    if let Some(response) = write_outcome_response(&state, &headers)
        .or_else(|| request_fault_response(&state, &headers, refresh))
        .or_else(|| file_delete_without_preview(&state, &headers))
        .or_else(|| refuse_encoded_slash(&state, &headers))
    {
        record_request(&state, &headers, &body, &response).await;
        return socket.write_all(&response).await;
    }
    let is_discovery = headers.starts_with("GET /v1/discovery ");
    if is_discovery {
        state.discovery_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(failed) = discovery_gate_or_fail(&state).await {
            return socket.write_all(&failed).await;
        }
    }
    if drop_decision(&state, &headers) {
        return Ok(());
    }
    if headers.starts_with("GET ")
        && headers.contains("/files/")
        && headers.contains("/content ")
        && take_fault(&state.fault, STREAM_CHUNKS)
    {
        return write_stream_chunks(&mut socket).await;
    }
    let response = upstream(&state.upstream, &request, &body).await?;
    let response = if device {
        device_response(&state, response)
    } else {
        change_response(&state, &headers, response).await?
    };
    record_request(&state, &headers, &body, &response).await;
    if device {
        record_poll_timing(&state, started, &response, true).await;
    }
    if lose_write_reply(&state, &headers) || (refresh && take_fault(&state.fault, LOSE_REFRESH)) {
        return Ok(());
    }
    write_response(&mut socket, &state, &headers, &response).await
}

fn drop_decision(state: &ProxyState, headers: &str) -> bool {
    if is_request_answer(headers) && take_fault(&state.fault, LOSE_REFUSED_ANSWER) {
        state.fault.store(REFUSED_ANSWER_OUTCOME, Ordering::SeqCst);
        return true;
    }
    is_task_not_me_write(headers) && take_fault(&state.fault, DROP_TASK_NOT_ME)
}

fn lose_write_reply(state: &ProxyState, headers: &str) -> bool {
    if !headers.contains("idempotency-key:") {
        return false;
    }
    let path = headers.lines().next().unwrap_or_default();
    if path.starts_with("POST ")
        && path.contains("/knowledge/proposals/")
        && path.contains("/approve ")
        && take_fault(&state.fault, LOSE_PROPOSAL_APPROVAL)
    {
        state.fault.store(WRITE_IN_PROGRESS_ZERO, Ordering::SeqCst);
        return true;
    }
    (headers.starts_with("DELETE ")
        && ((headers.contains("/members/") && take_fault(&state.fault, LOSE_MEMBER_REMOVE))
            || (path.contains("/people/") && take_fault(&state.fault, LOSE_PERSON_REMOVE))
            || (path.contains("/files/versions?superseded=true")
                && take_fault(&state.fault, LOSE_FILE_TRIM))))
        || (headers.starts_with("POST ")
            && ((headers.contains("/personal-context")
                && take_fault(&state.fault, LOSE_CONTEXT_WRITE))
                || (path.contains("/comments ") && take_fault(&state.fault, LOSE_COMMENT_ADD))
                || (path.contains("/agents/")
                    && path.contains("/decline ")
                    && take_fault(&state.fault, LOSE_AGENT_DECLINE))
                || (path.contains("/goals/")
                    && path.contains("/approve ")
                    && take_fault(&state.fault, LOSE_GOAL_APPROVAL))))
        || (is_task_not_me_write(headers) && take_fault(&state.fault, LOSE_TASK_NOT_ME))
}

fn is_task_not_me_write(headers: &str) -> bool {
    let path = headers.lines().next().unwrap_or_default();
    headers.starts_with("POST ")
        && headers.contains("idempotency-key:")
        && path.contains("/tasks/")
        && path.contains("/not-me")
}

fn is_request_answer(headers: &str) -> bool {
    let path = headers.lines().next().unwrap_or_default();
    path.starts_with("POST ") && path.contains("/requests/") && path.contains("/answer ")
}

fn limited_rule_request(request: Vec<u8>, headers: &str, fault: u8) -> Vec<u8> {
    let line = headers.lines().next().unwrap_or_default();
    if fault != RULE_PAGE_ONE
        || !headers.starts_with("GET ")
        || !line.contains("/knowledge/rules")
        || line.contains("limit=")
    {
        return request;
    }
    let separator = if line.contains('?') { "&" } else { "?" };
    String::from_utf8_lossy(&request)
        .replacen(" HTTP/1.1", &format!("{separator}limit=1 HTTP/1.1"), 1)
        .into_bytes()
}

async fn write_response(
    socket: &mut TcpStream,
    state: &ProxyState,
    headers: &str,
    response: &[u8],
) -> io::Result<()> {
    if headers.starts_with(&format!("GET /api{}", agents_path("team")))
        && take_fault(&state.fault, HOLD_AGENTS_50S)
    {
        sleep(Duration::from_secs(50)).await;
    }
    if take_fault(&state.fault, WRITE_DELAY_BODY) {
        let boundary = response
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
            + 4;
        socket.write_all(&response[..boundary]).await?;
        sleep(Duration::from_secs(1)).await;
        return socket.write_all(&response[boundary..]).await;
    }
    socket.write_all(response).await
}

async fn write_stream_chunks(socket: &mut TcpStream) -> io::Result<()> {
    let head = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Disposition: attachment; filename=\"chunked.txt\"\r\n",
        "Content-Length: 15\r\n",
        "Connection: close\r\n\r\n"
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(b"first").await?;
    sleep(Duration::from_secs(6)).await;
    socket.write_all(b"chunk").await?;
    sleep(Duration::from_secs(6)).await;
    socket.write_all(b"third").await
}

fn request_fault_response(state: &ProxyState, headers: &str, refresh: bool) -> Option<Vec<u8>> {
    if refresh && let Some(response) = deleted_refresh_response(state) {
        return Some(response);
    }
    if refresh && take_fault(&state.fault, REFRESH_ENDED) {
        let problem = json!({"code":"cli_sign_in.ended", "exit_code":3,
            "detail":"This CLI's sign-in ended: Terminal was signed out. Run lorebay login --server 127.0.0.1."}).to_string();
        let response = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}",
            problem.len()
        );
        return Some(response.into_bytes());
    }
    if take_fault(&state.fault, WRITE_UNAUTHORIZED) {
        state.fault.store(WRITE_IN_PROGRESS_AGAIN, Ordering::SeqCst);
        let problem = json!({"code":"auth.unauthorized", "exit_code":3, "status":401,
            "detail":"Refresh this sign-in."})
        .to_string();
        return Some(format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}", problem.len()).into_bytes());
    }
    let fault = state.fault.load(Ordering::SeqCst);
    if (headers.contains("idempotency-key: ")
        || (fault == WRITE_IN_PROGRESS_ZERO && write_outcome_lookup(headers)))
        && [
            WRITE_IN_PROGRESS,
            WRITE_IN_PROGRESS_DEFAULT,
            WRITE_IN_PROGRESS_AGAIN,
            WRITE_IN_PROGRESS_ZERO,
            WRITE_IN_PROGRESS_5S,
        ]
        .contains(&fault)
    {
        if fault == WRITE_IN_PROGRESS {
            state.fault.store(WRITE_UNAUTHORIZED, Ordering::SeqCst);
        } else if fault == WRITE_IN_PROGRESS_AGAIN {
            state.fault.store(WRITE_DELAY_BODY, Ordering::SeqCst);
        } else if fault != WRITE_IN_PROGRESS_5S {
            take_fault(&state.fault, fault);
        }
        let retry = match fault {
            WRITE_IN_PROGRESS | WRITE_IN_PROGRESS_AGAIN => "Retry-After: 2\r\n",
            WRITE_IN_PROGRESS_ZERO => "Retry-After: 0\r\n",
            WRITE_IN_PROGRESS_5S => "Retry-After: 5\r\n",
            _ => "",
        };
        let problem = json!({"code":"idempotency.in_progress", "exit_code":8,
            "detail":"A request with this Idempotency-Key is still running. Try again in a moment."}).to_string();
        let response = format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\n{retry}Content-Length: {}\r\nConnection: close\r\n\r\n{problem}", problem.len()).into_bytes();
        return Some(response);
    }
    None
}

async fn upstream(address: &str, request: &[u8], body: &[u8]) -> io::Result<Vec<u8>> {
    let mut target = TcpStream::connect(address.trim_start_matches("http://")).await?;
    let mut request = request[..request.len() - 2].to_vec();
    request.extend_from_slice(b"Connection: close\r\n\r\n");
    request.extend_from_slice(body);
    target.write_all(&request).await?;
    let mut response = Vec::new();
    target.read_to_end(&mut response).await?;
    Ok(response)
}

fn device_response(state: &ProxyState, response: Vec<u8>) -> Vec<u8> {
    if take_fault(&state.fault, DEVICE_DISCONNECT) {
        return Vec::new();
    }
    response
}

async fn change_response(
    state: &ProxyState,
    headers: &str,
    response: Vec<u8>,
) -> io::Result<Vec<u8>> {
    let agents = headers.starts_with(&format!("GET /api{}", agents_path("team")));
    if agents && take_fault(&state.fault, CONTROL_CHARACTERS) {
        let body = control_character_error().to_string();
        return Ok(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    if agents && take_fault(&state.fault, REDIRECT_CALL) {
        let location = fs::read_to_string(&state.redirect_path)?;
        return Ok(format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes());
    }
    if headers.starts_with("GET ")
        && headers.contains("/files/")
        && headers.contains("/content ")
        && let Some(response) = file_response(state)
    {
        return Ok(response);
    }
    if headers.starts_with("GET /v1/discovery ") {
        return discovery_response(state, response).await;
    }
    if let Some(edited) = poll_override_response(state, headers, &response).await? {
        return Ok(edited);
    }
    if state.strip_interval.load(Ordering::SeqCst) && !headers.contains("/me/cli-steps") {
        return strip_interval_field(response);
    }
    if !headers.starts_with("GET /.well-known/") || !take_fault(&state.fault, CHANGE_METADATA) {
        return Ok(response);
    }
    rewrite_json(response, |metadata| {
        metadata["token_endpoint"] = json!(format!("http://127.0.0.1:1{}", oauth("/device")));
    })
}

fn file_response(state: &ProxyState) -> Option<Vec<u8>> {
    let fault = &state.fault;
    let mode = fault.load(Ordering::SeqCst);
    let disposition = match mode {
        20 => "attachment; filename=\"fallback.txt\"; filename*=UTF-8''%C3%A9%20report.txt",
        21 => "attachment; filename=\"quoted\\\";report.txt\"",
        22 => "attachment; filename*=UTF-8''..%2F..%5Csafe.txt",
        23 => "attachment; filename=\"..\"",
        24 => "attachment; filename*=UTF-8''bad%00name",
        25 => "attachment; filename=\"truncated.txt\"",
        26 => "attachment; filename*=UTF-8''%FF; filename=\"fallback.txt\"",
        27 => "attachment; filename*=UTF-8''bad%0Aname",
        28 => "attachment",
        29 => "attachment; filename=\"\"",
        30 => "attachment; filename=\".\"",
        31 => "attachment; filename=\"redirect.txt\"",
        _ => return None,
    };
    if !take_fault(fault, mode) {
        return None;
    }
    if mode == 31 {
        let location = fs::read_to_string(&state.redirect_path).ok()?;
        return Some(format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes());
    }
    let body = AGENT_FILE_BYTES;
    let length = body.len() + usize::from(mode == 25);
    Some(format!("HTTP/1.1 200 OK\r\nContent-Disposition: {disposition}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}").into_bytes())
}

fn rewrite_json(response: Vec<u8>, edit: impl FnOnce(&mut Value)) -> io::Result<Vec<u8>> {
    let Some(start) = response.windows(4).position(|bytes| bytes == b"\r\n\r\n") else {
        return Ok(response);
    };
    let status_line = String::from_utf8_lossy(&response[..start])
        .lines()
        .next()
        .unwrap_or("HTTP/1.1 200 OK")
        .to_owned();
    let mut value: Value = serde_json::from_slice(&response[start + 4..])?;
    edit(&mut value);
    let body = value.to_string();
    Ok(format!("{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

async fn discovery_gate_or_fail(state: &ProxyState) -> Option<Vec<u8>> {
    let (gate, fail_once) = {
        let mut guard = state.discovery_override.lock().await;
        let fail = guard.fail_once;
        guard.fail_once = false;
        (guard.gate.take(), fail)
    };
    if let Some((arrived_tx, release_rx)) = gate {
        let _ = arrived_tx.send(());
        let _ = release_rx.await;
    }
    fail_once.then(|| {
        let body = json!({"code":"server.unavailable","detail":"Unavailable","exit_code":8}).to_string();
        format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
    })
}

async fn discovery_response(state: &ProxyState, response: Vec<u8>) -> io::Result<Vec<u8>> {
    let missing = if take_fault(&state.fault, NO_CLI_SIGN_IN) {
        Some("cli_sign_in")
    } else if take_fault(&state.fault, NO_OAUTH) {
        Some("oauth")
    } else {
        None
    };
    let (strip, patch) = {
        let guard = state.discovery_override.lock().await;
        (guard.strip_limits, guard.limits_patch.clone())
    };
    if missing.is_none() && !strip && patch.is_none() {
        return Ok(response);
    }
    rewrite_json(response, |discovery| {
        if let Some(missing) = missing
            && let Some(surfaces) = discovery["surfaces"].as_array_mut()
        {
            surfaces.retain(|surface| surface != missing);
        }
        if strip && let Some(object) = discovery.as_object_mut() {
            object.remove("limits");
        } else if let Some(patch) = &patch {
            merge_json(&mut discovery["limits"], patch);
        }
    })
}

fn merge_json(target: &mut Value, patch: &Value) {
    let (Some(target_map), Some(patch_map)) = (target.as_object_mut(), patch.as_object()) else {
        *target = patch.clone();
        return;
    };
    for (key, value) in patch_map {
        merge_json(target_map.entry(key).or_insert(Value::Null), value);
    }
}

async fn record_poll_timing(
    state: &ProxyState,
    started: Instant,
    response: &[u8],
    is_device: bool,
) {
    let mut last = state.last_poll.lock().await;
    let elapsed = last.map(|last| started.duration_since(last).as_millis());
    *last = Some(started);
    let status = String::from_utf8_lossy(response)
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok());
    let error = is_device
        .then(|| {
            response
                .windows(4)
                .position(|bytes| bytes == b"\r\n\r\n")
                .and_then(|start| serde_json::from_slice::<Value>(&response[start + 4..]).ok())
                .map(|body| body["error"].clone())
        })
        .flatten();
    state
        .requests
        .lock()
        .await
        .push(json!({"status": status, "error": error, "elapsed_ms": elapsed}));
}

async fn poll_override_response(
    state: &ProxyState,
    headers: &str,
    response: &[u8],
) -> io::Result<Option<Vec<u8>>> {
    if !state.record_polls.load(Ordering::SeqCst) || !response.starts_with(b"HTTP/1.1 2") {
        return Ok(None);
    }
    let line = headers.lines().next().unwrap_or_default();
    let is_export = line.contains("/exports") && !line.contains("/content");
    let has_started_poll = state.last_poll.lock().await.is_some();
    let is_approval = (headers.starts_with("POST ") && line.contains("/approve"))
        || (has_started_poll && headers.starts_with("GET ") && line.contains("/requests/"));
    if !is_export && !is_approval {
        return Ok(None);
    }
    record_poll_timing(state, Instant::now(), response, false).await;
    let Some(interval) = state.poll_intervals.lock().await.pop_front() else {
        return Ok(None);
    };
    let edited = rewrite_json(response.to_vec(), |body| {
        if is_export {
            body["state"] = json!("running");
            body["progress"] = json!({"done": 0, "total": 1});
        }
        if let Some(map) = body.as_object_mut() {
            match interval {
                Some(seconds) => {
                    map.insert("interval".to_owned(), json!(seconds));
                }
                None => {
                    map.remove("interval");
                }
            }
        }
    })?;
    Ok(Some(edited))
}

fn strip_interval_field(response: Vec<u8>) -> io::Result<Vec<u8>> {
    let Some(start) = response.windows(4).position(|bytes| bytes == b"\r\n\r\n") else {
        return Ok(response);
    };
    let Ok(value) = serde_json::from_slice::<Value>(&response[start + 4..]) else {
        return Ok(response);
    };
    if !value.is_object() || value.get("interval").is_none() {
        return Ok(response);
    }
    rewrite_json(response, |body| {
        if let Some(map) = body.as_object_mut() {
            map.remove("interval");
        }
    })
}

fn control_character_error() -> Value {
    json!({"detail":"Refused\n\u{1b}[31m", "status":422, "code":"validation.failed", "exit_code":2,
        "errors":[{"field":"cursor", "detail":"Detail\n\t\r\u{0}\u{7}\u{202e}"}]})
}

fn take_fault(fault: &AtomicU8, value: u8) -> bool {
    fault
        .compare_exchange(value, 0, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

fn write_outcome_lookup(headers: &str) -> bool {
    let path = headers.lines().next().unwrap_or_default();
    path.starts_with("POST ")
        && path.contains("/write-keys/")
        && path.ends_with("/outcome HTTP/1.1")
}

async fn record_request(state: &ProxyState, headers: &str, body: &[u8], response: &[u8]) {
    if state.record_polls.load(Ordering::SeqCst) {
        return;
    }
    let record_get = state.record_space_gets.load(Ordering::SeqCst)
        && headers.starts_with(&format!("GET /api{}", api("/namespaces/team/spaces")));
    let record_device = state.record_device_requests.load(Ordering::SeqCst)
        && headers.starts_with(&format!("POST {} ", oauth("/device")));
    if record_get
        || write_outcome_lookup(headers)
        || record_device
        || headers.starts_with(&format!("PATCH /api{} ", api("/me/profile")))
        || headers.starts_with(&format!("POST /api{}/", agents_path("team")))
        || (headers.starts_with("POST ") && headers.contains("/comments "))
        || ["POST", "PATCH", "DELETE"].iter().any(|method| {
            headers.starts_with(&format!("{method} /api{}", api("/namespaces/team/spaces")))
        })
    {
        let status = String::from_utf8_lossy(response)
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(0);
        let content_type = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-type: "))
            .unwrap_or_default();
        state
            .requests
            .lock()
            .await
            .push(json!({"body": String::from_utf8_lossy(body),
            "content_type": content_type, "status": status, "path":headers.lines().next(),
            "key": headers.lines().find_map(|line| line.strip_prefix("idempotency-key: ")).unwrap_or_default()}));
    }
}

async fn read_request(socket: &mut TcpStream) -> io::Result<(Vec<u8>, String, Vec<u8>)> {
    let mut request = Vec::new();
    let mut byte = [0];
    while request.len() < 65536 && !request.ends_with(b"\r\n\r\n") {
        if socket.read(&mut byte).await? == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        request.push(byte[0]);
    }
    let headers = String::from_utf8_lossy(&request).into_owned();
    let length = headers
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length: ")
                .and_then(|value| value.parse::<usize>().ok())
        })
        .unwrap_or(0);
    let mut body = vec![0; length.min(65536)];
    socket.read_exact(&mut body).await?;
    Ok((request, headers, body))
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario observes its saved sign-ins and refusals."
)]
async fn assert_context_refusals(proxy: &Proxy, space: &str, agent: &Value) {
    create_task(&proxy.server, space, agent, "Reference context").await;
    let path = proxy.server.home().join(CREDENTIALS_FILE);
    let original = fs::read(&path).unwrap();
    let calls = proxy.calls.load(Ordering::SeqCst);
    assert_reference_refusals(proxy, space).await;
    assert_link_refusals(proxy, space).await;
    assert_eq!(
        proxy.calls.load(Ordering::SeqCst),
        calls + 4,
        "A versioned child link checks membership before refusing the version."
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_namespace_context(proxy, space).await;
    let calls = proxy.calls.load(Ordering::SeqCst);
    let mut selected = proxy.server.credentials();
    selected["surfaces"] = json!([]);
    proxy.server.save_credentials(&selected);
    assert_missing_surfaces(proxy, space, &format!("team/{space}#T-1")).await;
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 0);
    fs::write(path, original).unwrap();
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario reads its saved web base and the refusals' JSON."
)]
async fn assert_link_refusals(proxy: &Proxy, space: &str) {
    let web = Url::parse(proxy.server.credentials()["bases"]["web"].as_str().unwrap()).unwrap();
    let signed_in = format!("{}:{}", web.host_str().unwrap(), web.port().unwrap());
    for (link, host, address) in [
        (
            format!("https://other.example/team/{space}/tasks/T-1"),
            "other.example",
            "other.example",
        ),
        (
            "other.example:8443/r/7hq2xk4p".to_owned(),
            "other.example:8443",
            "other.example:8443",
        ),
        (
            format!("http://127.0.0.1:9/team/{space}/tasks/T-1"),
            "127.0.0.1:9",
            "http://127.0.0.1:9",
        ),
    ] {
        for mut command in [
            vec!["open"],
            vec!["request", "approve"],
            vec!["task", "show"],
        ] {
            command.extend([link.as_str(), "--json"]);
            let refused = proxy.server.run(&command).await;
            assert_eq!(refused.status.code(), Some(3));
            assert!(refused.stdout.is_empty());
            let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
            assert_eq!(error["code"], "cli.login_required");
            assert_eq!(
                error["detail"],
                format!(
                    "This link is for {host}, and this CLI is signed in to {signed_in}. Run lorebay login --server {address} first."
                )
            );
        }
    }
    let base = format!("{}/team/{space}", proxy.url);
    for (group, verb, link, noun) in [
        (
            "request",
            "approve",
            format!("{}/t/9kd3mx2q", proxy.url),
            "a request",
        ),
        ("task", "show", format!("{base}/requests/R-1"), "a task"),
    ] {
        let refused = proxy.server.run(&[group, verb, &link, "--json"]).await;
        assert_usage(&refused);
        assert_eq!(
            serde_json::from_slice::<Value>(&refused.stderr).unwrap()["detail"],
            format!("This command takes {noun}. Give its key, ID, address or short link.")
        );
    }
    assert_local_link_answers(proxy, space).await;
}

#[expect(clippy::unwrap_used, reason = "The scenario reads the refusals' JSON.")]
async fn assert_local_link_answers(proxy: &Proxy, space: &str) {
    let base = format!("{}/team/{space}", proxy.url);
    let conflict = proxy
        .server
        .run(&[
            "task",
            "show",
            &format!("{base}/tasks/T-1"),
            "--space",
            space,
            "--json",
        ])
        .await;
    assert_usage(&conflict);
    for link in [
        format!("{base}/tasks/T-1#x"),
        format!("{}/t/9kd3mx2i", proxy.url),
        "not a link".to_owned(),
        ".".to_owned(),
    ] {
        assert_usage(&proxy.server.run(&["open", &link, "--json"]).await);
    }
    let missing_ns = proxy.server.run(&["open", "kitchen#T-1", "--json"]).await;
    assert_usage(&missing_ns);
    let missing_ns_detail = serde_json::from_slice::<Value>(&missing_ns.stderr).unwrap()["detail"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        missing_ns_detail,
        "Include the namespace before '/': use namespace/space#key, or #key with --space."
    );
    assert_local_open_errors(proxy, &base).await;
}

#[expect(clippy::unwrap_used, reason = "The scenario reads the refusals' JSON.")]
async fn assert_local_open_errors(proxy: &Proxy, base: &str) {
    let mut answers = Vec::new();
    for (link, exit, code) in [
        (format!("{base}/goals/G-1"), 4, "not_found.generic"),
        (
            format!("{base}/files/F-1?compare=1..2"),
            4,
            "not_found.generic",
        ),
        (format!("{base}/tasks/T-1?v=2"), 4, "not_found.generic"),
        (format!("{}/g/3vb8yt6c", proxy.url), 4, "not_found.generic"),
        (
            format!("{}/settings/profile", proxy.url),
            4,
            "not_found.generic",
        ),
        (
            format!("{base}/files/other/report.txt"),
            4,
            "not_found.generic",
        ),
        (format!("{}/u/7hq2xk4p", proxy.url), 5, "cli.browser_step"),
    ] {
        let refused = proxy.server.run(&["open", &link, "--json"]).await;
        let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
        answers.push((
            link,
            refused.status.code(),
            error["code"].clone(),
            exit,
            code,
        ));
    }
    assert!(
        answers
            .iter()
            .all(|(_, actual, code, exit, expected)| *actual == Some(*exit) && code == expected),
        "{answers:#?}"
    );
}

async fn assert_reference_refusals(proxy: &Proxy, space: &str) {
    assert_record_reference_refusals(proxy, space).await;
    for reference in [
        "T-1",
        "#T-1",
        "019b9c68-350a-7000-8000-000000000001",
        "team#T-1",
        "team/a/b#T-1",
        "/a#T-1",
        "team/#T-1",
        "team/a#",
        "#",
        "team/a#T-1#T-2",
    ] {
        assert_usage(
            &proxy
                .server
                .run(&["task", "show", reference, "--json"])
                .await,
        );
    }
    let full = format!("team/{space}#T-1");
    for supplied in ["another", "missing-namespace/team"] {
        assert_usage(
            &proxy
                .server
                .run(&["task", "show", &full, "--space", supplied, "--json"])
                .await,
        );
    }
    assert_usage(
        &proxy
            .server
            .run(&[
                "task",
                "show",
                &full,
                "--space",
                space,
                "--namespace",
                "another",
                "--json",
            ])
            .await,
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario prepares and restores its saved namespace choices."
)]
async fn assert_namespace_context(proxy: &Proxy, space: &str) {
    let path = proxy.server.home().join(CREDENTIALS_FILE);
    let original = fs::read(&path).unwrap();
    let mut saved: Value = serde_json::from_slice(&original).unwrap();
    let mut other = saved["sign_ins"][0].clone();
    other["id"] = json!(uuid::Uuid::now_v7());
    other["namespace"] = json!("another");
    other["namespace_id"] = json!(uuid::Uuid::now_v7());
    saved["current"]["namespace"] = Value::Null;
    saved["sign_ins"].as_array_mut().unwrap().push(other);
    fs::write(&path, saved.to_string()).unwrap();
    let calls = proxy.calls.load(Ordering::SeqCst);
    let ambiguous = proxy.server.run(&["space", "list", "--json"]).await;
    assert_usage(&ambiguous);
    let detail = String::from_utf8(ambiguous.stderr).unwrap();
    assert!(detail.contains("team") && detail.contains("another"));
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);
    let full = format!("team/{space}#T-1");
    assert_qualified_context(proxy, space).await;
    fs::write(path, original).unwrap();
    let matched = proxy
        .server
        .run(&["task", "show", &full, "--space", space, "--json"])
        .await;
    assert_success(&matched);
    assert_eq!(body(&matched)["title"], "Reference context");
}

async fn assert_qualified_context(proxy: &Proxy, space: &str) {
    let qualified = format!("team/{space}");
    let full = format!("{qualified}#T-1");
    let shown = proxy
        .server
        .run(&["space", "show", &qualified, "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["slug"], space);
    for arguments in [
        vec!["task", "show", &full, "--json"],
        vec![
            "task",
            "show",
            &full,
            "--space",
            space,
            "--namespace",
            "team",
            "--json",
        ],
    ] {
        let shown = proxy.server.run(&arguments).await;
        assert_success(&shown);
        assert_eq!(body(&shown)["key"], "T-1");
        assert_eq!(body(&shown)["title"], "Reference context");
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates the complete CLI problem."
)]
async fn assert_missing_surfaces(proxy: &Proxy, space: &str, full: &str) {
    let invalid = format!("team/{space}#..");
    for args in [
        vec!["task", "show", &invalid],
        vec!["task", "show", "..", "--space", space],
        vec!["task", "show", "#..", "--space", space],
        vec!["member", "remove", "..", "--space", space],
        vec![
            "member", "change", "..", "--space", space, "--role", "viewer",
        ],
        vec!["person", "change", "..", "--name", "Unchanged"],
    ] {
        assert_usage(&proxy.server.run(&output_args("json", &args)).await);
    }
    for args in [
        vec!["account", "delete"],
        vec!["space", "list"],
        vec!["person", "list"],
        vec!["person", "change", "person-id", "--name", "Unchanged"],
        vec!["profile", "change", "--name", "Unchanged"],
        vec!["member", "list", "--space", space],
        vec!["task", "show", full],
        vec!["namespace", "list"],
        vec!["namespace", "show", "team"],
        vec!["file", "list", "--space", space],
        vec!["request", "list"],
        vec!["inbox", "list"],
    ] {
        let output = proxy.server.run(&output_args("json", &args)).await;
        assert_eq!(output.status.code(), Some(7));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["exit_code"], 7);
        assert_eq!(error["code"], "server.feature_unsupported");
        assert!(error["detail"].as_str().unwrap().contains(args[0]));
    }
    for (group, verb, key) in [
        ("knowledge", "show", "K-1"),
        ("request", "show", "R-1"),
        ("file", "download", "F-1"),
        ("file", "show", "F-1"),
    ] {
        let output = proxy
            .server
            .run(&[group, verb, key, "--space", space, "--json"])
            .await;
        assert_eq!(output.status.code(), Some(7));
        let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(problem["code"], "server.feature_unsupported");
    }
    assert_missing_surface_help(proxy).await;
}

async fn assert_missing_surface_help(proxy: &Proxy) {
    let help = proxy.server.run(&["--help"]).await;
    assert_success(&help);
    assert!(help.stderr.is_empty());
    let text = String::from_utf8_lossy(&help.stdout);
    for description in [
        "Read and change a space's Knowledge",
        "Read, submit and decide requests",
        "List, show and download task files",
        "List and show your namespaces",
        "Manage your spaces",
        "Manage a space's members",
        "Read and manage a space's tasks",
        "List an org's people and change a name or role",
        "Read and change your profile",
        "Read your Inbox in the namespace the CLI acts in",
    ] {
        assert!(!text.contains(description), "{text}");
    }
}

#[tokio::test]
async fn space_member_writes_send_keys_and_replay_lost_removal() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    assert_success(
        &proxy
            .server
            .run(&["space", "create", "Retry team", "--json"])
            .await,
    );
    assert_space_write_keys(&proxy).await;
}

#[tokio::test]
async fn request_approve_checks_an_edited_write_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Release team").await;
    let request = create_person_request(server, &space, "guide.md", "Guide", "First draft").await;
    let key = request["key"].as_str().unwrap();
    let reviewed = show_person_request(server, &space, key).await;
    let file = server.home().join("guide.md");
    fs::write(&file, "Final draft").unwrap();
    let command = [
        "request",
        "approve",
        key,
        "--space",
        &space,
        "--hash",
        reviewed["proposals"][0]["hash"].as_str().unwrap(),
        "--content-file",
        file.to_str().unwrap(),
        "--json",
    ];
    proxy.fault.store(LOSE_PROPOSAL_APPROVAL, Ordering::SeqCst);
    let lost = server.run(&command).await;
    assert_success(&lost);
    assert_eq!(body(&lost)["state"], "accepted");
    let requests = proxy.requests.lock().await;
    let lookups: Vec<_> = requests
        .iter()
        .filter(|request| {
            request["path"]
                .as_str()
                .is_some_and(|path| path.contains("/write-keys/"))
        })
        .collect();
    assert_eq!(lookups.len(), 2);
    assert_eq!(lookups[0]["status"], 503);
    assert_eq!(lookups[0]["path"], lookups[1]["path"]);
    assert!(lookups.iter().all(|request| request["key"] == ""));
    drop(requests);
    let entry = show_entry(server, &space, "guide.md").await;
    assert_eq!(entry["content"], "Final draft");
    assert_eq!(entry["version"], 1);
}

#[tokio::test]
async fn request_answer_explains_a_changed_hold_and_a_refused_outcome() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Release team").await;
    let agent = server.agent("Release agent").await;
    let request = ask_request(
        server,
        &space,
        &agent,
        (
            "ask",
            json!({"question":"Which release?", "options":[{"label":"Stable"}]}),
        ),
    )
    .await;
    let key = request["key"].as_str().unwrap();
    let args = [
        "request",
        "answer",
        key,
        "Next release",
        "--space",
        &space,
        "--json",
    ];

    proxy.fault.store(ANSWER_HELD_CHANGED, Ordering::SeqCst);
    let output = server.run(&args).await;
    let problem = assert_json_error(&output, 1, "request.held_changed");
    assert_eq!(problem["detail"], HELD_CHANGED_DETAIL);

    proxy.fault.store(LOSE_REFUSED_ANSWER, Ordering::SeqCst);
    let output = server.run(&args).await;
    assert_json_error(&output, 1, "cli.decision_refused");
    let requests = proxy.requests.lock().await;
    assert_eq!(
        requests
            .iter()
            .filter(|request| request["path"]
                .as_str()
                .is_some_and(|path| path.contains("/write-keys/")))
            .count(),
        1
    );
    drop(requests);
    proxy.fault.store(LOSE_REFUSED_ANSWER, Ordering::SeqCst);
    let output = server.run(&args[..args.len() - 1]).await;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("That didn’t go through."), "{stderr}");
    assert!(stderr.contains(&format!("{key} is pending.")), "{stderr}");
}

#[tokio::test]
async fn agent_decline_checks_the_original_key_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Release team").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (agent, _, _) = server.pending_agent_join(&space, "Release agent").await;
    proxy.requests.lock().await.clear();
    proxy.fault.store(LOSE_AGENT_DECLINE, Ordering::SeqCst);
    let output = server
        .run(&["agent", "decline", &agent, "--space", &space, "--json"])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["state"], "accepted");
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2, "{requests:?}");
    let key = requests[0]["key"].as_str().unwrap();
    assert!(!key.is_empty());
    assert!(
        requests[1]["path"]
            .as_str()
            .unwrap()
            .contains(&format!("/write-keys/{key}/outcome "))
    );
}

#[tokio::test]
async fn goal_approve_checks_the_reviewed_request_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Goal replay").await;
    assert_success(&super::goals::set(server, &space, &["--check", "Ready"]).await);
    let goal = super::goals::propose_goal_change(
        server,
        &space,
        "goal-replay",
        &["--title", "Small launch", "--rationale", "Focus"],
    )
    .await;
    let key = goal["waiting"][0]["request"]["key"].as_str().unwrap();
    assert_success(
        &server
            .run(&["request", "show", key, "--space", &space])
            .await,
    );
    let command = ["goal", "approve", "G-1", "--space", &space, "--json"];
    proxy.fault.store(LOSE_GOAL_APPROVAL, Ordering::SeqCst);
    let checked = server.run(&command).await;
    assert_success(&checked);
    assert_eq!(body(&checked)["state"], "accepted");
    let current = server
        .run(&["goal", "show", "G-1", "--space", &space, "--json"])
        .await;
    assert_success(&current);
    assert_eq!(body(&current)["terms"]["version"], 2);
    assert_eq!(body(&current)["title"], "Small launch");
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates captured headers from each actual writer."
)]
#[expect(
    clippy::too_many_lines,
    reason = "One member lifecycle checks preview, refusal and confirmation through the CLI."
)]
async fn assert_space_write_keys(proxy: &Proxy) {
    let commands = [
        vec!["space", "change", "team/retry-team", "--about", "Changed"],
        vec![
            "member",
            "add",
            SECOND_USERNAME,
            "--space",
            "team/retry-team",
            "--role",
            "viewer",
        ],
        vec![
            "member",
            "change",
            SECOND_USERNAME,
            "--space",
            "team/retry-team",
            "--role",
            "contributor",
        ],
        vec![
            "member",
            "remove",
            "--yes",
            SECOND_USERNAME,
            "--space",
            "team/retry-team",
        ],
    ];
    proxy.server.login_as(SECOND_USERNAME).await;
    for arguments in commands {
        let before = proxy.requests.lock().await.len();
        let removal = arguments[0..2] == ["member", "remove"];
        let mut confirm_arguments = arguments.clone();
        let confirmation;
        if removal {
            let preview = proxy.server.run(&output_args("json", &arguments)).await;
            assert_eq!(preview.status.code(), Some(2));
            let problem: Value = serde_json::from_slice(&preview.stderr).unwrap();
            confirmation = problem["confirmation"].as_str().unwrap().to_owned();
            confirm_arguments.extend(["--confirmation", confirmation.as_str()]);
            proxy.fault.store(LOSE_MEMBER_REMOVE, Ordering::SeqCst);
            let lost = proxy
                .server
                .run(&output_args("json", &confirm_arguments))
                .await;
            assert_eq!(lost.status.code(), Some(8));
            assert_eq!(pending_writes(proxy).len(), 1);
        }
        assert_success(
            &proxy
                .server
                .run(&output_args("json", &confirm_arguments))
                .await,
        );
        let requests = proxy.requests.lock().await;
        assert_eq!(requests.len(), before + if removal { 3 } else { 1 });
        let confirmed = before + usize::from(removal);
        if removal {
            assert_eq!(requests[before]["key"], "");
            assert_eq!(requests[before]["status"], 422);
            assert_eq!(requests[confirmed]["key"], requests[before + 2]["key"]);
            assert_eq!(requests[before + 2]["status"], 200);
            for (offset, confirm) in [(0, false), (1, true), (2, true)] {
                let body: Value =
                    serde_json::from_str(requests[before + offset]["body"].as_str().unwrap())
                        .unwrap();
                assert_eq!(body["confirm"], confirm);
            }
        }
        assert_eq!(
            uuid::Uuid::parse_str(requests[confirmed]["key"].as_str().unwrap())
                .unwrap()
                .get_version_num(),
            7
        );
        assert!(pending_writes(proxy).is_empty());
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario inspects its pending writes."
)]
fn pending_writes(proxy: &Proxy) -> Vec<Value> {
    proxy.server.credentials()["pending"]
        .as_array()
        .unwrap()
        .clone()
}

fn form_value(body: &[u8], key: &str) -> Option<String> {
    form_urlencoded::parse(body).find_map(|(name, value)| (name == key).then(|| value.into_owned()))
}

async fn assert_record_reference_refusals(proxy: &Proxy, space: &str) {
    for (group, verb, key) in [
        ("knowledge", "show", "K-1"),
        ("request", "show", "R-1"),
        ("file", "download", "F-1"),
    ] {
        for reference in [
            key,
            "#key",
            "team#key",
            "team/a/b#key",
            "/a#key",
            "team/#key",
            "team/a#",
            "#",
            "team/a#key#other",
        ] {
            assert_usage(&proxy.server.run(&[group, verb, reference, "--json"]).await);
        }
        let full = format!("team/{space}#{key}");
        for supplied in ["another", "missing-namespace/team"] {
            assert_usage(
                &proxy
                    .server
                    .run(&[group, verb, &full, "--space", supplied, "--json"])
                    .await,
            );
        }
        assert_usage(
            &proxy
                .server
                .run(&[
                    group,
                    verb,
                    &full,
                    "--space",
                    space,
                    "--namespace",
                    "another",
                    "--json",
                ])
                .await,
        );
    }
}

#[tokio::test]
async fn write_takes_exit_code_from_outcome() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    for (fault, exit, expected) in [
        (
            WRITE_PARTLY_DONE,
            6,
            "done: first\nrefused: Cannot\\nwrite\n",
        ),
        (
            WRITE_WAITING,
            5,
            "Waiting on: Team\\nlead\nDestination: /team/team/requests/R-1\nRequest ID: request-1\n",
        ),
        (
            WRITE_NOTICE_WAITING,
            5,
            concat!(
                "A request is waiting · open in Lorebay: https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df",
                "\n"
            ),
        ),
        (WRITE_REFUSED, 1, ""),
    ] {
        for mode in ["human", "json"] {
            proxy.fault.store(fault, Ordering::SeqCst);
            let output = proxy
                .server
                .run(&output_args(mode, &["space", "create", "Receipt"]))
                .await;
            assert_eq!(
                output.status.code(),
                Some(exit),
                "{fault} {mode}: {output:?}"
            );
            assert!(pending_writes(&proxy).is_empty());
            if fault == WRITE_REFUSED {
                assert!(output.stdout.is_empty());
            } else {
                assert!(output.stderr.is_empty());
            }
            match (fault, mode) {
                (WRITE_REFUSED, "json") => {
                    let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
                    assert_eq!(problem, write_outcome_body(fault));
                }
                (WRITE_REFUSED, _) => {
                    assert!(String::from_utf8_lossy(&output.stderr).contains("Cannot\\nwrite"));
                }
                (_, "json") => {
                    assert_eq!(body(&output), write_outcome_body(fault));
                    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
                }
                _ => assert_eq!(String::from_utf8_lossy(&output.stdout), expected),
            }
        }
    }
}

fn write_outcome_body(fault: u8) -> Value {
    match fault {
        WRITE_NOTICE_WAITING | WRITE_NOTICE_DONE => json!({
            "outcome":if fault == WRITE_NOTICE_WAITING { "waiting" } else { "done" },
            "say":NOTICE_SAY,"address":NOTICE_ADDRESS
        }),
        WRITE_WAITING => {
            json!({"outcome":"waiting", "waiting_on":"Team\nlead", "destination":"/team/team/requests/R-1", "request_id":"request-1"})
        }
        WRITE_PARTLY_DONE => {
            json!({"outcome":"partly_done", "items":[{"outcome":"done", "result":null, "id":"first"}, {"outcome":"refused", "code":"access.role_not_allowed", "detail":"Cannot\nwrite"}]})
        }
        _ => {
            json!({"status":409, "code":"conflict.generic", "detail":"Cannot\nwrite", "exit_code":1, "errors":[{"id":"first", "code":"conflict.generic", "detail":"Cannot\nwrite"}]})
        }
    }
}

fn write_outcome_response(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    if write_outcome_lookup(headers) && take_fault(&state.fault, REFUSED_ANSWER_OUTCOME) {
        let body = r#"{"state":"refused"}"#;
        return Some(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    if is_request_answer(headers) && take_fault(&state.fault, ANSWER_HELD_CHANGED) {
        let body =
            json!({"status":409, "code":"request.held_changed", "detail":HELD_CHANGED_DETAIL})
                .to_string();
        return Some(format!("HTTP/1.1 409 Conflict\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    let fault = state.fault.load(Ordering::SeqCst);
    if fault == WRITE_NOTICE_DONE && headers.starts_with("GET ") && headers.contains(NOTICE_ID) {
        let body = json!({"id":NOTICE_ID,"kind":"question"}).to_string();
        return Some(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    let answer = fault == WRITE_NOTICE_DONE
        && headers.starts_with("POST ")
        && headers.contains(&format!("{NOTICE_ID}/answer "));
    if !answer && !headers.starts_with(&format!("POST /api{} ", api("/namespaces/team/spaces"))) {
        return None;
    }
    if ![
        WRITE_WAITING,
        WRITE_PARTLY_DONE,
        WRITE_REFUSED,
        WRITE_NOTICE_WAITING,
        WRITE_NOTICE_DONE,
    ]
    .contains(&fault)
        || !take_fault(&state.fault, fault)
    {
        return None;
    }
    let (status, content_type) = match fault {
        WRITE_WAITING | WRITE_NOTICE_WAITING => ("202 Accepted", "application/json"),
        WRITE_PARTLY_DONE | WRITE_NOTICE_DONE => ("200 OK", "application/json"),
        _ => ("409 Conflict", "application/problem+json"),
    };
    let body = write_outcome_body(fault).to_string();
    Some(format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

#[tokio::test]
async fn request_answer_prints_repeat_notice() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.fault.store(WRITE_NOTICE_DONE, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&["request", "answer", NOTICE_ID, "Done"])
        .await;
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{NOTICE_SAY}\n")
    );
}

fn refuse_encoded_slash(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    let path = headers.split_whitespace().nth(1)?.split('?').next()?;
    if state.fault.load(Ordering::SeqCst) != REFUSE_ENCODED_SLASH
        || !(path.contains("%2F") || path.contains("%2f"))
    {
        return None;
    }
    let body = "<html>Not Found</html>";
    Some(format!("HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

fn file_delete_without_preview(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    if !headers.starts_with("DELETE ")
        || !headers.contains("/files/")
        || !headers.contains("/versions/")
        || !take_fault(&state.fault, FILE_DELETE_WITHOUT_PREVIEW)
    {
        return None;
    }
    let body = json!({"outcome":"done"}).to_string();
    Some(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

fn deleted_refresh_response(state: &ProxyState) -> Option<Vec<u8>> {
    let fault = state.fault.load(Ordering::SeqCst);
    if ![REFRESH_DELETED, REFRESH_UNKNOWN].contains(&fault) || !take_fault(&state.fault, fault) {
        return None;
    }
    let mut body =
        json!({"error":"invalid_grant", "error_description":"This account was deleted."});
    if fault == REFRESH_DELETED {
        body["code"] = json!("caller.account_deleted");
    }
    let body = body.to_string();
    Some(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

#[tokio::test]
async fn agent_list_waits_fifty_seconds_when_request_timeout_is_sixty_seconds() {
    let proxy = Proxy::with_timeout(
        json!({"capacity": {"request_timeout": "60s"}}),
        Duration::from_secs(90),
    )
    .await;
    proxy.login().await;
    proxy.fault.store(HOLD_AGENTS_50S, Ordering::SeqCst);
    let output = timeout(
        Duration::from_secs(90),
        proxy.server.cli(&["agent", "list", "--json"]).output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_success(&output);
    assert!(list_items(&output).is_empty());
}

#[tokio::test]
async fn file_download_streams_slow_chunks_under_request_timeout_idle_limit() {
    let proxy = Proxy::configured(json!({"capacity": {"request_timeout": "5s"}})).await;
    proxy.login().await;
    let space = create(&proxy.server, "Slow download").await;
    let dir = proxy.server.directory.path().join("slow-dl");
    fs::create_dir(&dir).unwrap();
    proxy.fault.store(STREAM_CHUNKS, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&[
            "file",
            "download",
            "F-1",
            "--space",
            &space,
            "--to",
            dir.to_str().unwrap(),
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(
        fs::read(dir.join("chunked.txt")).unwrap(),
        b"firstchunkthird"
    );
}

#[tokio::test]
async fn write_replay_follows_server_window_and_keeps_recorded_window_across_refresh() {
    let proxy = Proxy::configured(json!({
        "release": {"comments": true},
        "history": {"advanced": {"write_replay": "60d"}}
    }))
    .await;
    proxy.login().await;
    let space = create(&proxy.server, "Replay 60d").await;
    create_entry(&proxy.server, &space, "page.md", "Page", "Body").await;
    proxy.fault.store(LOSE_COMMENT_ADD, Ordering::SeqCst);
    let args = [
        "comment", "add", "K-1", "--body", "First", "--space", &space, "--json",
    ];
    assert_eq!(proxy.server.run(&args).await.status.code(), Some(8));
    let first_key = proxy.server.credentials()["pending"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    age_pending_write(&proxy.server, "pending", 40 * 86_400);
    proxy.requests.lock().await.clear();
    assert_success(&proxy.server.run(&args).await);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["key"], first_key);
    drop(requests);
    let listed = proxy
        .server
        .run(&["comment", "list", "K-1", "--space", &space, "--json"])
        .await;
    assert_eq!(list_items(&listed).len(), 1);
    assert_private_replay_direction().await;
}

#[expect(clippy::unwrap_used, reason = "The scenario reads its revision.")]
async fn context_rev(server: &Server, space: &str) -> String {
    body(
        &server
            .run(&["context", "show", "--space", space, "--json"])
            .await,
    )["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario inspects its pending writes."
)]
async fn assert_private_replay_direction() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = create(&proxy.server, "Replay 30d to 1d").await;
    let rev = context_rev(&proxy.server, &space).await;
    let args = [
        "context",
        "set",
        "--space",
        &space,
        "--revision",
        &rev,
        "--text",
        "Keep",
    ];
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&args).await.status.code(), Some(8));
    age_pending_write(&proxy.server, "private_pending", 2 * 86_400);
    proxy.discovery_override.lock().await.limits_patch = Some(json!({"write_replay": "1d"}));
    clear_limits_fetched_at(&proxy.server);
    let old_key = proxy.server.credentials()["private_pending"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    proxy.requests.lock().await.clear();
    assert_success(&proxy.server.run(&args).await);
    assert_eq!(proxy.requests.lock().await[0]["key"], old_key);
    let rev2 = context_rev(&proxy.server, &space).await;
    let args2 = [
        "context",
        "set",
        "--space",
        &space,
        "--revision",
        &rev2,
        "--text",
        "Next",
    ];
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&args2).await.status.code(), Some(8));
    let key_1d = proxy.server.credentials()["private_pending"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    age_pending_write(&proxy.server, "private_pending", 2 * 86_400);
    proxy.requests.lock().await.clear();
    let replay2 = proxy.server.run(&args2).await;
    assert_eq!(replay2.status.code(), Some(1));
    assert_ne!(proxy.requests.lock().await[0]["key"], key_1d);
}

#[tokio::test]
async fn login_truncates_device_name_to_server_texts_name_limit() {
    let expected = expected_device_name();
    assert_ne!(expected, "Command line on an unnamed computer");
    let limit = expected.chars().count() - 1;
    assert!(limit >= 1);
    let proxy = Proxy::start().await;
    proxy.record_device_requests.store(true, Ordering::SeqCst);
    proxy.discovery_override.lock().await.limits_patch = Some(json!({"texts": {"name": limit}}));
    let login = proxy.device_login().await;
    proxy.server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    let truncated: String = expected.chars().take(limit).collect();
    let truncated = truncated.trim_end();
    assert_eq!(proxy.server.credentials()["device"], truncated);
    let sent = proxy.requests.lock().await;
    let device_call = sent
        .iter()
        .find(|req| {
            req["path"]
                .as_str()
                .is_some_and(|p| p.contains("/oauth/device"))
        })
        .unwrap();
    let sent_name = form_value(
        device_call["body"].as_str().unwrap().as_bytes(),
        "device_name",
    );
    assert_eq!(sent_name.as_deref(), Some(truncated));
}

#[tokio::test]
async fn export_poll_follows_interval_and_defaults_to_two_seconds() {
    let proxy = Proxy::configured(json!({"sign_in": {"fresh_for": "15m"}})).await;
    proxy.login().await;
    let space1 = create(&proxy.server, "Export paced").await;
    create_entry(&proxy.server, &space1, "a.md", "A", "Body").await;
    proxy.record_polls.store(true, Ordering::SeqCst);
    *proxy.poll_intervals.lock().await = VecDeque::from([Some(2), Some(1)]);
    proxy.requests.lock().await.clear();
    *proxy.last_poll.lock().await = None;
    run_paced_export(&proxy, &space1, "a.zip").await;
    let reqs = proxy.requests.lock().await.clone();
    assert!(reqs.len() >= 3, "{reqs:?}");
    assert_minimum_spacing(&reqs[1..2], 2000);
    assert_minimum_spacing(&reqs[2..3], 1000);

    let space2 = create(&proxy.server, "Export default").await;
    create_entry(&proxy.server, &space2, "b.md", "B", "Body").await;
    proxy.strip_interval.store(true, Ordering::SeqCst);
    *proxy.poll_intervals.lock().await = VecDeque::from([None]);
    proxy.requests.lock().await.clear();
    *proxy.last_poll.lock().await = None;
    run_paced_export(&proxy, &space2, "b.zip").await;
    let reqs = proxy.requests.lock().await.clone();
    assert!(reqs.len() >= 2, "{reqs:?}");
    assert_minimum_spacing(&reqs[1..2], 2000);
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario spawns export and confirms any step-ups."
)]
async fn run_paced_export(proxy: &Proxy, space: &str, to: &str) {
    proxy.record_polls.store(true, Ordering::SeqCst);
    let (opener, _) = proxy.server.browser_opener();
    let mut child = proxy
        .server
        .cli(&["export", "--space", space, "--to", to, "--json"])
        .env("BROWSER", opener)
        .spawn()
        .unwrap();
    let browser = proxy.server.web_session(&proxy.server.username).await;
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut log = String::new();
    let mut line = String::new();
    while stderr.read_line(&mut line).await.unwrap() > 0 {
        log.push_str(&line);
        if let Some(code) = line.trim().strip_prefix("Enter this code: ") {
            proxy
                .server
                .internal_json(
                    Method::POST,
                    &format!("/v1/me/device-requests/{code}"),
                    json!({"decision": "confirm"}),
                    Some(&browser),
                )
                .await;
        }
        line.clear();
    }
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "status {:?}\nstdout: {}\nstderr: {log}\nreqs: {:?}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        proxy.requests.lock().await,
    );
    proxy.record_polls.store(false, Ordering::SeqCst);
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn approval_poll_follows_interval_and_defaults_to_one_second() {
    let proxy = Proxy::configured(json!({"sign_in": {"fresh_for": "15m"}})).await;
    proxy.login().await;
    let space = create(&proxy.server, "Approval paced").await;
    let agent = proxy.server.agent("Juno").await;
    let task = create_task(&proxy.server, &space, &agent, "Set rules").await;
    for name in ["rule-1.md", "rule-2.md"] {
        create_entry(&proxy.server, &space, name, "Rule", "Body").await;
    }
    run_paced_rule_approval(
        &proxy,
        (&space, &agent, &task, "K-1"),
        VecDeque::from([Some(2), Some(1)]),
        false,
    )
    .await;
    let reqs = proxy.requests.lock().await.clone();
    assert!(reqs.len() >= 3, "{reqs:?}");
    assert_minimum_spacing(&reqs[1..2], 2000);
    assert_minimum_spacing(&reqs[2..3], 1000);

    run_paced_rule_approval(
        &proxy,
        (&space, &agent, &task, "K-2"),
        VecDeque::from([None]),
        true,
    )
    .await;
    let reqs = proxy.requests.lock().await.clone();
    assert!(reqs.len() >= 2, "{reqs:?}");
    assert_minimum_spacing(&reqs[1..2], 1000);
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario spawns and awaits its approval command."
)]
async fn run_paced_rule_approval(
    proxy: &Proxy,
    (space, agent, task, entry_key): (&str, &Value, &Value, &str),
    intervals: VecDeque<Option<u64>>,
    strip: bool,
) {
    let submitted = proxy
        .server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(space)),
            json!({
                "task_id": task["task_id"],
                "proposals": [{
                    "action": "change", "target_key": entry_key, "version": 1,
                    "rule": true, "rationale": "Make it binding"
                }]
            }),
            agent["access_token"].as_str(),
        )
        .await;
    let key = submitted["requests"][0]["key"].as_str().unwrap();
    let reviewed = show_person_request(&proxy.server, space, key).await;
    let (opener, _) = proxy.server.browser_opener();
    proxy.strip_interval.store(strip, Ordering::SeqCst);
    proxy.record_polls.store(true, Ordering::SeqCst);
    *proxy.poll_intervals.lock().await = intervals;
    proxy.requests.lock().await.clear();
    *proxy.last_poll.lock().await = None;
    let expected = proxy.poll_intervals.lock().await.len() + 1;
    let child = proxy
        .server
        .cli(&["request", "approve", key, "--space", space, "--json"])
        .env("BROWSER", opener)
        .spawn()
        .unwrap();
    proxy.wait_for_polls(expected).await;
    proxy.record_polls.store(false, Ordering::SeqCst);
    approve_on_step_up_page(&proxy.server, space, &reviewed, &reviewed["proposals"][0]).await;
    assert_success(
        &timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap(),
    );
}

#[tokio::test]
async fn cli_env_variables_enforce_waits_and_refuse_multiple_invalid_values() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let before = proxy.calls.load(Ordering::SeqCst);
    let bad = proxy
        .server
        .cli(&["agent", "list", "--json"])
        .env("LOREBAY_CONNECT_TIMEOUT", "0s")
        .env("LOREBAY_RETRY_FOR", "500ms")
        .env("LOREBAY_LOCK_WAIT", "bad")
        .env("LOREBAY_AGENT_SHELL_TIMEOUT", "10m")
        .env("LOREBAY_AGENT_SHELL_OUTPUT", "512B")
        .output()
        .await
        .unwrap();
    let err = assert_json_error(&bad, 2, "cli.usage");
    let detail = err["detail"].as_str().unwrap();
    for var in [
        "LOREBAY_CONNECT_TIMEOUT",
        "LOREBAY_RETRY_FOR",
        "LOREBAY_LOCK_WAIT",
        "LOREBAY_AGENT_SHELL_TIMEOUT",
        "LOREBAY_AGENT_SHELL_OUTPUT",
    ] {
        assert!(detail.contains(var), "{detail}");
    }
    assert_eq!(proxy.calls.load(Ordering::SeqCst), before);
    assert_lock_and_retry_env(&proxy).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario holds the lock and awaits the timed-out command."
)]
async fn assert_lock_and_retry_env(proxy: &Proxy) {
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(proxy.server.home().join("credentials.lock"))
        .unwrap();
    lock_file.lock().unwrap();
    let locked = timeout(
        WAIT,
        proxy
            .server
            .cli(&["space", "create", "Locked", "--json"])
            .env("LOREBAY_LOCK_WAIT", "100ms")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_json_error(&locked, 1, "cli.timeout");
    drop(lock_file);

    proxy.fault.store(WRITE_IN_PROGRESS_5S, Ordering::SeqCst);
    let before_retry = proxy.calls.load(Ordering::SeqCst);
    let retried = timeout(
        WAIT,
        proxy
            .server
            .cli(&["space", "create", "Retried", "--json"])
            .env("LOREBAY_RETRY_FOR", "1s")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_json_error(&retried, 8, "idempotency.in_progress");
    assert_eq!(proxy.calls.load(Ordering::SeqCst), before_retry + 1);
    assert_eq!(pending_writes(proxy).len(), 1);
    proxy.fault.store(0, Ordering::SeqCst);
}

#[tokio::test]
async fn discovery_refresh_caches_applies_new_limits_and_handles_old_or_failing_server() {
    let proxy = Proxy::configured(json!({"texts": {"title": 400}})).await;
    proxy.discovery_override.lock().await.limits_patch = Some(json!({"texts": {"title": 200}}));
    proxy.login().await;
    let space = create(&proxy.server, "Refresh team").await;
    let before = proxy.discovery_calls.load(Ordering::SeqCst);
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), before);

    proxy.discovery_override.lock().await.limits_patch = Some(json!({"request_timeout": "60s"}));
    let mut saved = proxy.server.credentials();
    saved["limits_fetched_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    let outcome = format!("{}end", "word ".repeat(59));
    let created = proxy
        .server
        .run(&[
            "goal",
            "set",
            "--space",
            &space,
            "--outcome",
            &outcome,
            "--check",
            "Ready",
            "--due",
            "2027-01-15",
            "--json",
        ])
        .await;
    assert_success(&created);
    assert_eq!(body(&created)["title"], outcome);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), before + 1);
    assert_eq!(
        proxy.server.credentials()["limits"]["request_timeout"],
        "60s"
    );
    assert_old_and_failing_discovery(&proxy, &space, &outcome).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario reads the created goal title."
)]
async fn assert_old_and_failing_discovery(proxy: &Proxy, space: &str, outcome: &str) {
    {
        let mut guard = proxy.discovery_override.lock().await;
        guard.fail_once = true;
        guard.limits_patch = None;
    }
    let mut saved = proxy.server.credentials();
    saved["limits_fetched_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    let kept = proxy
        .server
        .run(&[
            "goal",
            "set",
            "--space",
            space,
            "--outcome",
            outcome,
            "--check",
            "Ready",
            "--due",
            "2027-01-15",
            "--json",
        ])
        .await;
    assert_success(&kept);
    assert_eq!(body(&kept)["title"], outcome);

    {
        let mut guard = proxy.discovery_override.lock().await;
        guard.strip_limits = true;
    }
    proxy.strip_interval.store(true, Ordering::SeqCst);
    clear_limits_fetched_at(&proxy.server);
    let calls = proxy.discovery_calls.load(Ordering::SeqCst);
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 1);
    let updated = proxy.server.credentials();
    assert!(updated.get("limits").is_none());
    assert!(updated["limits_fetched_at"].is_u64());
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 1);
    let defaulted = proxy
        .server
        .run(&[
            "goal",
            "set",
            "--space",
            space,
            "--outcome",
            outcome,
            "--check",
            "Ready",
            "--due",
            "2027-01-15",
            "--json",
        ])
        .await;
    assert_success(&defaulted);
    assert!(body(&defaulted)["title"].as_str().unwrap().chars().count() <= 200);
}

#[tokio::test]
async fn discovery_refresh_racing_token_rotation_and_pending_write_keeps_both() {
    let proxy = Proxy::configured(json!({"release": {"comments": true}})).await;
    proxy.login().await;
    let space = create(&proxy.server, "Race team").await;
    create_entry(&proxy.server, &space, "race.md", "Race", "Body").await;
    let original_fetched_at = proxy.server.credentials()["limits_fetched_at"].clone();
    clear_limits_fetched_at(&proxy.server);
    let (arrived_tx, arrived_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    {
        let mut guard = proxy.discovery_override.lock().await;
        guard.gate = Some((arrived_tx, release_rx));
        guard.limits_patch = Some(json!({"request_timeout": "60s"}));
    }
    let cmd_a = proxy
        .server
        .cli(&["agent", "list", "--json"])
        .spawn()
        .unwrap();
    timeout(WAIT, arrived_rx).await.unwrap().unwrap();

    let mut expired = proxy.server.credentials();
    expired["expires_at"] = json!(0);
    expired["limits_fetched_at"] = original_fetched_at;
    proxy.server.save_credentials(&expired);
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    let rotated = proxy.server.credentials()["refresh_token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(rotated, expired["refresh_token"].as_str().unwrap());
    proxy.fault.store(LOSE_COMMENT_ADD, Ordering::SeqCst);
    assert_eq!(
        proxy
            .server
            .run(&[
                "comment", "add", "K-1", "--body", "Race", "--space", &space, "--json"
            ])
            .await
            .status
            .code(),
        Some(8)
    );
    assert_eq!(pending_writes(&proxy).len(), 1);
    let _ = release_tx.send(());
    assert_success(
        &timeout(WAIT, cmd_a.wait_with_output())
            .await
            .unwrap()
            .unwrap(),
    );
    let final_creds = proxy.server.credentials();
    assert_eq!(final_creds["refresh_token"], rotated);
    assert_eq!(final_creds["pending"].as_array().unwrap().len(), 1);
    assert_eq!(final_creds["limits"]["request_timeout"], "60s");
    assert!(final_creds["limits_fetched_at"].is_u64());
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario ages its own pending write."
)]
fn age_pending_write(server: &Server, field: &str, age_seconds: u64) {
    let mut saved = server.credentials();
    let entry = &mut saved[field][0];
    let old_s = entry["created_at"]
        .as_u64()
        .unwrap()
        .saturating_sub(age_seconds);
    entry["created_at"] = json!(old_s);
    if let Some(ms) = entry["created_at_ms"].as_u64() {
        entry["created_at_ms"] = json!(ms.saturating_sub(age_seconds * 1000));
    }
    server.save_credentials(&saved);
}

fn clear_limits_fetched_at(server: &Server) {
    let mut saved = server.credentials();
    if let Some(map) = saved.as_object_mut() {
        map.remove("limits_fetched_at");
    }
    server.save_credentials(&saved);
}

#[tokio::test]
async fn unsupported_surface_and_local_usage_do_not_refresh_stale_limits() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let mut saved = proxy.server.credentials();
    let web = saved["bases"]["web"]
        .as_str()
        .unwrap()
        .trim_end_matches('/')
        .to_owned();
    let short_link = format!("{web}/f/abcd");
    saved["surfaces"] = json!(["web_api"]);
    saved["commands"] = json!([]);
    if let Some(map) = saved.as_object_mut() {
        map.remove("limits_fetched_at");
    }
    proxy.server.save_credentials(&saved);
    let before = proxy.calls.load(Ordering::SeqCst);
    for command in [
        vec!["feed", "list", "--space", "team", "--json"],
        vec!["search", "needle", "--space", "team", "--json"],
        vec!["pin", "list", "--space", "team", "--json"],
        vec!["pin", "add", &short_link, "--json"],
        vec!["file", "search", "needle", "--space", "team", "--json"],
        vec!["server", "setup-link", "alice", "--json"],
    ] {
        let out = proxy.server.run(&command).await;
        assert_json_error(&out, 7, "server.feature_unsupported");
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before, "{command:?}");
    }

    saved["surfaces"] = json!(["web_api", "feed", "goals"]);
    saved["limits_fetched_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    for command in [
        vec!["feed", "list", "--since", "not-a-date", "--json"],
        vec![
            "goal",
            "set",
            "--space",
            "team",
            "--outcome",
            "Test",
            "--check",
            "Ready",
            "--gate",
            "Missing person",
            "--json",
        ],
    ] {
        let out = proxy.server.run(&command).await;
        assert_json_error(&out, 2, "cli.usage");
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before, "{command:?}");
    }
}

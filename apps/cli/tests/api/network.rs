use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, timeout};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};

use crate::helpers::{
    AGENT_FILE_BYTES, CREDENTIALS_FILE, DeviceSigningIn, SECOND_USERNAME, Server, WAIT,
    agents_path, api, assert_json_error, assert_signed_out, assert_success, assert_usage, body,
    create, create_person_request, create_task, knowledge_json, list_items, next_command, oauth,
    output_args, path_commands, run_list_hint, show_entry, show_person_request,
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

pub(super) struct Proxy {
    pub(super) server: Server,
    pub(super) url: String,
    pub(super) fault: Arc<AtomicU8>,
    pub(super) calls: Arc<AtomicUsize>,
    pub(super) refreshes: Arc<AtomicUsize>,
    pub(super) requests: Arc<Mutex<Vec<Value>>>,
    pub(super) record_space_gets: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ProxyState {
    upstream: String,
    team_id: String,
    fault: Arc<AtomicU8>,
    calls: Arc<AtomicUsize>,
    refreshes: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Value>>>,
    record_space_gets: Arc<AtomicBool>,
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

    #[expect(
        clippy::unwrap_used,
        reason = "The scenario fails immediately when its proxy cannot start."
    )]
    pub(super) async fn configured(mut settings: Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        settings["bases"]["web"] = json!(url);
        let server = Server::configured(settings).await;
        let fault = Arc::new(AtomicU8::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let refreshes = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let record_space_gets = Arc::new(AtomicBool::new(false));
        let state = ProxyState::builder()
            .upstream(server.url.clone())
            .team_id(server.team_id().await)
            .fault(fault.clone())
            .calls(calls.clone())
            .refreshes(refreshes.clone())
            .requests(requests.clone())
            .record_space_gets(record_space_gets.clone())
            .redirect_path(server.directory.path().join("redirect"))
            .last_poll(Arc::new(Mutex::new(None)))
            .build();
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    Ok((socket, _)) = listener.accept() => {
                        let state = state.clone();
                        connections.spawn(async move { let _ = timeout(WAIT, forward(socket, state)).await; });
                    },
                    Some(_) = connections.join_next(), if !connections.is_empty() => {},
                }
            }
        });
        Self {
            server,
            url,
            fault,
            calls,
            refreshes,
            requests,
            record_space_gets,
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
    if is_task_not_me_write(&headers) && take_fault(&state.fault, DROP_TASK_NOT_ME) {
        return Ok(());
    }
    let response = upstream(&state.upstream, &request, &body).await?;
    let response = if device {
        device_response(&state, response)
    } else {
        change_response(&state, &headers, response)?
    };
    record_request(&state, &headers, &body, &response).await;
    if device {
        let mut last = state.last_poll.lock().await;
        let elapsed = last.map(|last| started.duration_since(last).as_millis());
        *last = Some(started);
        let status = String::from_utf8_lossy(&response)
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u16>().ok());
        let error = response
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
            .and_then(|start| serde_json::from_slice::<Value>(&response[start + 4..]).ok())
            .map(|body| body["error"].clone());
        state
            .requests
            .lock()
            .await
            .push(json!({"status": status, "error": error, "elapsed_ms": elapsed}));
    }
    if lose_write_reply(&state, &headers) || (refresh && take_fault(&state.fault, LOSE_REFRESH)) {
        return Ok(());
    }
    write_response(&mut socket, &state, &response).await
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
    response: &[u8],
) -> io::Result<()> {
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
        ]
        .contains(&fault)
    {
        if fault == WRITE_IN_PROGRESS {
            state.fault.store(WRITE_UNAUTHORIZED, Ordering::SeqCst);
        } else if fault == WRITE_IN_PROGRESS_AGAIN {
            state.fault.store(WRITE_DELAY_BODY, Ordering::SeqCst);
        } else {
            take_fault(&state.fault, fault);
        }
        let retry = match fault {
            WRITE_IN_PROGRESS | WRITE_IN_PROGRESS_AGAIN => "Retry-After: 2\r\n",
            WRITE_IN_PROGRESS_ZERO => "Retry-After: 0\r\n",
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

fn change_response(state: &ProxyState, headers: &str, response: Vec<u8>) -> io::Result<Vec<u8>> {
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
        return discovery_response(state, response);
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
    let start = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap_or(response.len());
    let mut value: Value =
        serde_json::from_slice(&response[start.saturating_add(4).min(response.len())..])?;
    edit(&mut value);
    let body = value.to_string();
    Ok(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

fn discovery_response(state: &ProxyState, response: Vec<u8>) -> io::Result<Vec<u8>> {
    let missing = if take_fault(&state.fault, NO_CLI_SIGN_IN) {
        "cli_sign_in"
    } else if take_fault(&state.fault, NO_OAUTH) {
        "oauth"
    } else {
        return Ok(response);
    };
    rewrite_json(response, |discovery| {
        if let Some(surfaces) = discovery["surfaces"].as_array_mut() {
            surfaces.retain(|surface| surface != missing);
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
    let record_get = state.record_space_gets.load(Ordering::SeqCst)
        && headers.starts_with(&format!("GET /api{}", api("/namespaces/team/spaces")));
    if record_get
        || write_outcome_lookup(headers)
        || headers.starts_with(&format!("PATCH /api{} ", api("/me/profile")))
        || headers.starts_with(&format!("POST /api{}/", agents_path("team")))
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
        if removal {
            proxy.fault.store(LOSE_MEMBER_REMOVE, Ordering::SeqCst);
            let lost = proxy.server.run(&output_args("json", &arguments)).await;
            assert_eq!(lost.status.code(), Some(8));
            assert_eq!(pending_writes(proxy).len(), 1);
        }
        assert_success(&proxy.server.run(&output_args("json", &arguments)).await);
        let requests = proxy.requests.lock().await;
        assert_eq!(requests.len(), before + if removal { 4 } else { 1 });
        let confirmed = before + usize::from(removal);
        if removal {
            assert_eq!(requests[before]["key"], "");
            assert_eq!(requests[before]["status"], 422);
            assert_eq!(requests[before + 2]["status"], 404);
            assert_eq!(requests[confirmed]["key"], requests[before + 3]["key"]);
            assert_eq!(requests[before + 3]["status"], 200);
            for (offset, confirm) in [(0, false), (1, true), (2, false), (3, true)] {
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

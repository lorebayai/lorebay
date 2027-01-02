use std::fs::{self, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::process::Output;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::Uuid;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    AGENT_FILE_BYTES, CREDENTIALS_FILE, FakeServer, agents_path, api, assert_json_error,
    assert_signed_out, assert_success, assert_usage, body, expected_device_name, list_items, oauth,
    output_args, path_commands,
};

pub(super) const LOSE_CONTEXT_WRITE: u8 = 57;
pub(super) const LOSE_PERSON_REMOVE: u8 = 74;
pub(super) const LOSE_TASK_NOT_ME: u8 = 75;
pub(super) const DROP_TASK_NOT_ME: u8 = 76;
pub(super) const FILE_DELETE_WITHOUT_PREVIEW: u8 = 80;
pub(super) const LOSE_FILE_TRIM: u8 = 83;
pub(super) const REFUSE_ENCODED_SLASH: u8 = 85;

const CHANGE_METADATA: u8 = 1;
const LOSE_REFRESH: u8 = 2;
const REDIRECT_CALL: u8 = 3;
const CONTROL_CHARACTERS: u8 = 16;
const NO_CLI_SIGN_IN: u8 = 32;
const NO_OAUTH: u8 = 33;
const WRITE_IN_PROGRESS: u8 = 34;
const WRITE_IN_PROGRESS_DEFAULT: u8 = 35;
const WRITE_IN_PROGRESS_AGAIN: u8 = 37;
const REFRESH_ENDED: u8 = 38;
const WRITE_IN_PROGRESS_ZERO: u8 = 39;
const WRITE_UNAUTHORIZED: u8 = 40;
const WRITE_WAITING: u8 = 51;
const WRITE_PARTLY_DONE: u8 = 52;
const WRITE_REFUSED: u8 = 53;
const LOSE_MEMBER_REMOVE: u8 = 56;
const LOSE_PROPOSAL_APPROVAL: u8 = 77;
const WRITE_NOTICE_DONE: u8 = 81;
const WRITE_NOTICE_WAITING: u8 = 82;
const REFRESH_DELETED: u8 = 83;
const REFRESH_UNKNOWN: u8 = 84;
const LOSE_GOAL_APPROVAL: u8 = 86;
const LOSE_COMMENT_ADD: u8 = 89;
const WRITE_IN_PROGRESS_5S: u8 = 90;

const NOTICE_ID: &str = "f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const NOTICE_ADDRESS: &str =
    "https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const NOTICE_SAY: &str = "A request is waiting · open in Lorebay: https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const WAIT: Duration = Duration::from_secs(30);
const ANSWER_HELD_CHANGED: u8 = 91;
const LOSE_REFUSED_ANSWER: u8 = 92;
const REFUSED_ANSWER_OUTCOME: u8 = 93;
const LOSE_AGENT_DECLINE: u8 = 94;
const LOSE_KNOWLEDGE_ERASE: u8 = 95;
const HELD_CHANGED_DETAIL: &str = "Nothing was changed. Another answer is held on R-1: 'Stable'.";

#[derive(Debug, Default)]
pub(super) struct DiscoveryOverride {
    pub(super) strip_limits: bool,
    pub(super) fail_once: bool,
    pub(super) limits_patch: Option<Value>,
    pub(super) gate: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
}

type WriteGate = Arc<Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>>;

pub(super) struct Proxy {
    pub(super) server: FakeServer,
    pub(super) url: String,
    pub(super) fault: Arc<AtomicU8>,
    pub(super) calls: Arc<AtomicUsize>,
    pub(super) discovery_calls: Arc<AtomicUsize>,
    pub(super) refreshes: Arc<AtomicUsize>,
    pub(super) requests: Arc<Mutex<Vec<Value>>>,
    pub(super) record_space_gets: Arc<AtomicBool>,
    pub(super) record_device_requests: Arc<AtomicBool>,
    pub(super) discovery_override: Arc<Mutex<DiscoveryOverride>>,
    write_gate: WriteGate,
    limits: Option<Value>,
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
    discovery_override: Arc<Mutex<DiscoveryOverride>>,
    write_gate: WriteGate,
    redirect_path: PathBuf,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Proxy {
    pub(super) async fn start() -> Self {
        Self::with_limits(None).await
    }

    pub(super) async fn with_limits(limits: Option<Value>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = FakeServer::unauthenticated().await;
        Self::mount_proxy_discovery(&server, &url, limits.clone()).await;
        let fault = Arc::new(AtomicU8::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let discovery_calls = Arc::new(AtomicUsize::new(0));
        let refreshes = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let record_space_gets = Arc::new(AtomicBool::new(false));
        let record_device_requests = Arc::new(AtomicBool::new(false));
        let discovery_override = Arc::new(Mutex::new(DiscoveryOverride::default()));
        let write_gate = Arc::new(Mutex::new(None));
        let state = ProxyState::builder()
            .upstream(server.url.clone())
            .team_id(server.namespace_id.clone())
            .fault(fault.clone())
            .calls(calls.clone())
            .discovery_calls(discovery_calls.clone())
            .refreshes(refreshes.clone())
            .requests(requests.clone())
            .record_space_gets(record_space_gets.clone())
            .record_device_requests(record_device_requests.clone())
            .discovery_override(discovery_override.clone())
            .write_gate(write_gate.clone())
            .redirect_path(server.home.directory.path().join("redirect"))
            .build();
        let task = spawn_proxy(listener, state);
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
            discovery_override,
            write_gate,
            limits,
            task,
        }
    }

    async fn mount_proxy_discovery(server: &FakeServer, proxy_url: &str, limits: Option<Value>) {
        let mut discovery = server.default_discovery();
        discovery["bases"] = json!({
            "web": proxy_url,
            "api": format!("{proxy_url}/api"),
            "mcp": format!("{proxy_url}/mcp"),
        });
        if let Some(limits) = limits {
            discovery["limits"] = limits;
        }
        let metadata = json!({
            "issuer": format!("{proxy_url}/api"),
            "authorization_endpoint": format!("{proxy_url}{}", oauth("/authorize")),
            "token_endpoint": format!("{proxy_url}{}", oauth("/token")),
            "device_authorization_endpoint": format!("{proxy_url}{}", oauth("/device")),
        });
        server.server.reset().await;
        server.mount_discovery(discovery).await;
        Mock::given(method("GET"))
            .and(path("/.well-known/oauth-authorization-server/api"))
            .respond_with(ResponseTemplate::new(200).set_body_json(metadata))
            .mount(&server.server)
            .await;
    }

    pub(super) async fn login(&self) {
        let mut discovery = self.server.default_discovery();
        discovery["bases"] = json!({
            "web": self.url,
            "api": format!("{}/api", self.url),
            "mcp": format!("{}/mcp", self.url),
        });
        if let Some(limits) = &self.limits {
            merge_json(&mut discovery["limits"], limits);
        }
        let tokens = json!({
            "access_token": self.server.access_token,
            "refresh_token": self.server.refresh_token,
            "expires_in": 900,
            "token_type": "Bearer",
            "namespace": "team",
            "namespace_id": self.server.namespace_id,
        });
        let namespace = json!({
            "id": self.server.namespace_id,
            "slug": "team",
            "name": "Team",
            "kind": "org",
            "person_id": self.server.person_id,
        });
        self.server.home.write_fixture_credentials(
            &self.server.home.home().join(CREDENTIALS_FILE),
            &self.url,
            (&discovery, &tokens, &namespace),
        );
        self.requests.lock().await.clear();
    }

    pub(super) fn discovery_for_proxy(&self, surfaces: &[&str], limits: Option<Value>) -> Value {
        let mut discovery = self.server.discovery_with(surfaces, limits);
        discovery["bases"] = json!({
            "web": self.url,
            "api": format!("{}/api", self.url),
            "mcp": format!("{}/mcp", self.url),
        });
        discovery
    }
}

fn spawn_proxy(listener: TcpListener, state: ProxyState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                Ok((socket, _)) = listener.accept() => {
                    let state = state.clone();
                    connections.spawn(async move {
                        let _ = timeout(WAIT, forward(socket, state)).await;
                    });
                },
                Some(_) = connections.join_next(), if !connections.is_empty() => {},
            }
        }
    })
}

async fn forward(mut socket: TcpStream, state: ProxyState) -> io::Result<()> {
    let (request, headers, body) = read_request(&mut socket).await?;
    let headers = headers.replace(&state.team_id, "team");
    state.calls.fetch_add(1, Ordering::SeqCst);
    let refresh = headers.starts_with(&format!("POST {} ", oauth("/token")))
        && form_value(&body, "grant_type").as_deref() == Some("refresh_token");
    if refresh {
        state.refreshes.fetch_add(1, Ordering::SeqCst);
    }
    if let Some(response) = write_outcome_response(&state, &headers)
        .or_else(|| request_fault_response(&state, &headers, refresh))
        .or_else(|| file_delete_without_preview(&state, &headers))
        .or_else(|| refuse_encoded_slash(&state, &headers))
    {
        record_request(&state, &headers, &body, &response).await;
        return socket.write_all(&response).await;
    }
    if headers.starts_with("GET /v1/discovery ") {
        state.discovery_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(failed) = discovery_gate_or_fail(&state).await {
            return socket.write_all(&failed).await;
        }
    }
    if drop_decision(&state, &headers) {
        return Ok(());
    }
    if headers.contains("idempotency-key:")
        && let Some((arrived_tx, release_rx)) = state.write_gate.lock().await.take()
    {
        let _ = arrived_tx.send(());
        let _ = release_rx.await;
    }
    let response = upstream(&state.upstream, &request, &body).await?;
    let response = change_response(&state, &headers, response).await?;
    record_request(&state, &headers, &body, &response).await;
    if lose_write_reply(&state, &headers) || (refresh && take_fault(&state.fault, LOSE_REFRESH)) {
        return Ok(());
    }
    socket.write_all(&response).await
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
                && take_fault(&state.fault, LOSE_FILE_TRIM))
            || (path.contains("/knowledge/")
                && path.contains("/history ")
                && take_fault(&state.fault, LOSE_KNOWLEDGE_ERASE))))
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
fn request_fault_response(state: &ProxyState, headers: &str, refresh: bool) -> Option<Vec<u8>> {
    if refresh && let Some(response) = deleted_refresh_response(state) {
        return Some(response);
    }
    if refresh && take_fault(&state.fault, REFRESH_ENDED) {
        let problem = json!({"code":"cli_sign_in.ended", "exit_code":3,
            "detail":"This CLI's sign-in ended: Terminal was signed out. Run lorebay login --server 127.0.0.1."}).to_string();
        return Some(json_http(
            "401 Unauthorized",
            "application/problem+json",
            &problem,
        ));
    }
    if take_fault(&state.fault, WRITE_UNAUTHORIZED) {
        state.fault.store(WRITE_IN_PROGRESS_AGAIN, Ordering::SeqCst);
        let problem = json!({"code":"auth.unauthorized", "exit_code":3, "status":401,
            "detail":"Refresh this sign-in."})
        .to_string();
        return Some(json_http(
            "401 Unauthorized",
            "application/problem+json",
            &problem,
        ));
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
        } else if fault != WRITE_IN_PROGRESS_5S {
            take_fault(&state.fault, fault);
        }
        let retry = match fault {
            WRITE_IN_PROGRESS_AGAIN => "Retry-After: 1\r\n",
            WRITE_IN_PROGRESS | WRITE_IN_PROGRESS_ZERO => "Retry-After: 0\r\n",
            WRITE_IN_PROGRESS_5S => "Retry-After: 5\r\n",
            _ => "",
        };
        let problem = json!({"code":"idempotency.in_progress", "exit_code":8,
            "detail":"A request with this Idempotency-Key is still running. Try again in a moment."})
        .to_string();
        return Some(
            format!(
                "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\n{retry}Content-Length: {}\r\nConnection: close\r\n\r\n{problem}",
                problem.len()
            )
            .into_bytes(),
        );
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

async fn change_response(
    state: &ProxyState,
    headers: &str,
    response: Vec<u8>,
) -> io::Result<Vec<u8>> {
    let agents = headers.starts_with(&format!("GET /api{}", agents_path("team")));
    if agents && take_fault(&state.fault, CONTROL_CHARACTERS) {
        let body = control_character_error().to_string();
        return Ok(json_http("400 Bad Request", "application/json", &body));
    }
    if agents && take_fault(&state.fault, REDIRECT_CALL) {
        let location = fs::read_to_string(&state.redirect_path)?;
        return Ok(
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .into_bytes(),
        );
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
        return Some(
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .into_bytes(),
        );
    }
    let body = AGENT_FILE_BYTES;
    let length = body.len() + usize::from(mode == 25);
    Some(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Disposition: {disposition}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
        )
        .into_bytes(),
    )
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
    Ok(format!(
        "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes())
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
        let body =
            json!({"code":"server.unavailable","detail":"Unavailable","exit_code":8}).to_string();
        json_http("503 Service Unavailable", "application/problem+json", &body)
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

fn json_http(status: &str, content_type: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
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
    let record_device = state.record_device_requests.load(Ordering::SeqCst)
        && headers.starts_with(&format!("POST {} ", oauth("/device")));
    if record_get
        || write_outcome_lookup(headers)
        || record_device
        || headers.starts_with(&format!("PATCH /api{} ", api("/me/profile")))
        || headers.starts_with(&format!("POST /api{}/", agents_path("team")))
        || (headers.starts_with("POST ") && headers.contains("/comments "))
        || headers.starts_with(&format!("DELETE /api{}", api("/namespaces/team/people/")))
        || (headers.starts_with("DELETE ")
            && headers.contains("/knowledge/")
            && headers.contains("/history "))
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
        state.requests.lock().await.push(json!({
            "body": String::from_utf8_lossy(body),
            "content_type": content_type,
            "status": status,
            "path": headers.lines().next(),
            "key": headers.lines().find_map(|line| line.strip_prefix("idempotency-key: ")).unwrap_or_default(),
        }));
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

fn form_value(body: &[u8], key: &str) -> Option<String> {
    form_urlencoded::parse(body).find_map(|(name, value)| (name == key).then(|| value.into_owned()))
}

fn pending_writes(proxy: &Proxy) -> Vec<Value> {
    proxy.server.credentials()["pending"]
        .as_array()
        .unwrap()
        .clone()
}

fn age_pending_write(server: &FakeServer, field: &str, age_seconds: u64) {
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

fn clear_limits_fetched_at(server: &FakeServer) {
    let mut saved = server.credentials();
    if let Some(map) = saved.as_object_mut() {
        map.remove("limits_fetched_at");
    }
    server.save_credentials(&saved);
}

#[tokio::test]
async fn path_arguments_fail_without_request_when_segment_is_empty_or_dot() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    mount_path_argument_routes(&proxy).await;
    assert_success(
        &proxy
            .server
            .run(&["space", "create", "Keep team", "--json"])
            .await,
    );
    let path = proxy.server.home.home().join(CREDENTIALS_FILE);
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
    assert_context_refusals(&proxy, "keep-team").await;
    assert_encoded_segment_reads(&proxy, "keep-team").await;
    let shown = proxy
        .server
        .run(&["space", "show", "keep-team", "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["name"], "Keep team");
    let agents = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_success(&agents);
    assert_eq!(list_items(&agents)[0]["name"], "Keep agent");
}

async fn mount_path_argument_routes(proxy: &Proxy) {
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    let space_id = Uuid::now_v7();
    let space_id_str = space_id.to_string();
    let keep_space = json!({"id": space_id, "slug": "keep-team", "name": "Keep team", "role": "owner", "about": null, "namespace": {"id": proxy.server.namespace_id}});
    proxy
        .server
        .mount_json(
            "POST",
            &format!("{ns_path}/spaces"),
            201,
            keep_space.clone(),
        )
        .await;
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{ns_path}/spaces"),
            200,
            json!({"items": [], "next_cursor": null}),
        )
        .await;
    proxy.server.mount_json("GET", &format!("{ns_path}/agents"), 200, json!({"items": [{"id": Uuid::now_v7(), "name": "Keep agent", "state": "connected"}], "next_cursor": null})).await;
    let not_found =
        json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."});
    for ns in [proxy.server.namespace_id.as_str(), "team"] {
        mount_keep_team_routes(proxy, ns, &space_id_str, &keep_space, &not_found).await;
    }
    proxy
        .server
        .mount_json(
            "GET",
            &format!("/api{}", api("/namespaces/settings")),
            404,
            not_found.clone(),
        )
        .await;
    proxy
        .server
        .mount_json("GET", &format!("{ns_path}/links/3vb8yt6c"), 404, not_found)
        .await;
}

async fn mount_keep_team_routes(
    proxy: &Proxy,
    ns: &str,
    space_id: &str,
    keep_space: &Value,
    not_found: &Value,
) {
    let ns_root = format!("/api{}", api(&format!("/namespaces/{ns}")));
    for space_ref in ["keep-team", space_id] {
        let keep = format!("{ns_root}/spaces/{space_ref}");
        proxy
            .server
            .mount_json("GET", &keep, 200, keep_space.clone())
            .await;
        proxy
            .server
            .mount_json(
                "GET",
                &format!("{keep}/tasks/T-1"),
                200,
                json!({"key": "T-1", "task_id": Uuid::now_v7(), "title": "Reference context"}),
            )
            .await;
        for suffix in [
            "knowledge/missing%20/%3F&%25+%C3%A9",
            "requests/missing%20%2F%3F&%25+%C3%A9",
            "files/missing%20%3F&%25+%C3%A9/content",
            "tasks/other/files",
            "goals/G-1",
            "files/F-1",
            "files/F-1/compare",
        ] {
            proxy
                .server
                .mount_json("GET", &format!("{keep}/{suffix}"), 404, not_found.clone())
                .await;
        }
    }
}

async fn assert_encoded_segment_reads(proxy: &Proxy, space: &str) {
    for (group, verb, target, expected_calls) in [
        ("knowledge", "show", "missing /?&%+é", 1),
        ("request", "show", "missing /?&%+é", 1),
        ("file", "download", "missing ?&%+é", 1),
        ("file", "download", "missing /?&%+é", 0),
    ] {
        let before = proxy.calls.load(Ordering::SeqCst);
        let refused = proxy
            .server
            .run(&[group, verb, target, "--space", space, "--json"])
            .await;
        assert_eq!(refused.status.code(), Some(4));
        assert_eq!(
            serde_json::from_slice::<Value>(&refused.stderr).unwrap()["code"],
            "not_found.generic"
        );
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before + expected_calls);
    }
}

async fn assert_context_refusals(proxy: &Proxy, space: &str) {
    let path = proxy.server.home.home().join(CREDENTIALS_FILE);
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

async fn assert_link_refusals(proxy: &Proxy, space: &str) {
    let creds = proxy.server.credentials();
    let web = Url::parse(creds["bases"]["web"].as_str().unwrap()).unwrap();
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
    assert_eq!(
        serde_json::from_slice::<Value>(&missing_ns.stderr).unwrap()["detail"],
        "Include the namespace before '/': use namespace/space#key, or #key with --space."
    );
    assert_local_open_errors(proxy, &base).await;
}

async fn assert_local_open_errors(proxy: &Proxy, base: &str) {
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
        assert_json_error(&refused, exit, code);
    }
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

async fn assert_namespace_context(proxy: &Proxy, space: &str) {
    let path = proxy.server.home.home().join(CREDENTIALS_FILE);
    let original = fs::read(&path).unwrap();
    let mut saved: Value = serde_json::from_slice(&original).unwrap();
    let mut other = saved["sign_ins"][0].clone();
    other["id"] = json!(Uuid::now_v7());
    other["namespace"] = json!("another");
    other["namespace_id"] = json!(Uuid::now_v7());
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
        assert_json_error(&output, 7, "server.feature_unsupported");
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
        assert_json_error(&output, 7, "server.feature_unsupported");
    }
    assert_missing_surface_help(proxy).await;
}

async fn assert_missing_surface_help(proxy: &Proxy) {
    let help = proxy.server.run(&["--help"]).await;
    assert_success(&help);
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
async fn space_create_retries_in_progress_write_with_the_same_key() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    proxy
        .server
        .mount_json(
            "POST",
            "/api/oauth/token",
            200,
            json!({
                "access_token": "refreshed-access",
                "refresh_token": "refreshed-refresh",
                "expires_in": 900,
                "token_type": "Bearer",
            }),
        )
        .await;
    for (fault, name) in [
        (WRITE_IN_PROGRESS_ZERO, "Zero retry"),
        (WRITE_IN_PROGRESS, "Explicit retry"),
        (WRITE_IN_PROGRESS_DEFAULT, "Default retry"),
    ] {
        assert_in_progress_retry(&proxy, &ns_path, fault, name).await;
    }
}

async fn assert_in_progress_retry(proxy: &Proxy, ns_path: &str, fault: u8, name: &str) {
    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/spaces")))
        .respond_with(ResponseTemplate::new(201).set_body_json(
            json!({"outcome": "done", "id": Uuid::now_v7(), "slug": "created", "name": name, "about": null, "role": "owner"}),
        ))
        .up_to_n_times(1)
        .mount(&proxy.server.server)
        .await;
    proxy.requests.lock().await.clear();
    proxy.fault.store(fault, Ordering::SeqCst);
    let (arrived_tx, arrived_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    *proxy.write_gate.lock().await = Some((arrived_tx, release_rx));
    let child = proxy
        .server
        .cli(&["space", "create", name, "--json"])
        .spawn()
        .unwrap();
    timeout(WAIT, arrived_rx).await.unwrap().unwrap();
    let _ = release_tx.send(());
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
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
    assert!(pending_writes(proxy).is_empty());
}

#[tokio::test]
async fn agent_list_recovers_when_refresh_response_was_lost() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{ns_path}/agents"),
            200,
            json!({"items": [], "next_cursor": null}),
        )
        .await;
    proxy.server.mount_json("POST", "/api/oauth/token", 200, json!({"access_token": "new-tok", "refresh_token": "new-ref", "expires_in": 900, "token_type": "Bearer"})).await;
    let mut saved = proxy.server.credentials();
    saved["expires_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    let before = fs::read(proxy.server.home.home().join(CREDENTIALS_FILE)).unwrap();
    proxy.fault.store(LOSE_REFRESH, Ordering::SeqCst);
    assert_eq!(
        proxy
            .server
            .run(&["agent", "list", "--json"])
            .await
            .status
            .code(),
        Some(8)
    );
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 1);
    assert_eq!(
        before,
        fs::read(proxy.server.home.home().join(CREDENTIALS_FILE)).unwrap()
    );
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 2);
    assert_ne!(
        fs::read(proxy.server.home.home().join(CREDENTIALS_FILE)).unwrap(),
        before
    );
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 2);
    assert_refresh_ended_modes(&proxy).await;
}

async fn assert_refresh_ended_modes(proxy: &Proxy) {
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
        assert_signed_out(&proxy.server.home);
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
                assert_signed_out(&proxy.server.home);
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
    assert_signed_out(&proxy.server.home);
}

#[tokio::test]
async fn agent_list_refuses_redirect_to_another_server() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{ns_path}/agents"),
            200,
            json!({"items": [], "next_cursor": null}),
        )
        .await;
    let trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = trap.local_addr().unwrap();
    let saved = proxy.server.credentials();
    fs::write(
        proxy.server.home.directory.path().join("redirect"),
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
    let proxy = Proxy::start().await;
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
        assert!(!proxy.server.home.home().join(CREDENTIALS_FILE).exists());
    }
    proxy.fault.store(CHANGE_METADATA, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&["login", "--server", &proxy.url, "--no-browser", "--json"])
        .await;
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    assert!(!proxy.server.home.home().join(CREDENTIALS_FILE).exists());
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

#[tokio::test]
async fn space_member_writes_send_keys_and_replay_lost_removal() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    mount_space_member_writes(&proxy).await;

    for arguments in [
        vec!["space", "change", "team/retry-team", "--about", "Changed"],
        vec![
            "member",
            "add",
            "user-two",
            "--space",
            "team/retry-team",
            "--role",
            "viewer",
        ],
        vec![
            "member",
            "change",
            "user-two",
            "--space",
            "team/retry-team",
            "--role",
            "contributor",
        ],
    ] {
        assert_keyed_space_write(&proxy, &arguments).await;
    }
    assert_lost_member_removal_replay(&proxy).await;
}

async fn mount_space_member_writes(proxy: &Proxy) {
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    let (space_id, member_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    for ns in [proxy.server.namespace_id.as_str(), "team"] {
        let space_path = format!(
            "/api{}/spaces/retry-team",
            api(&format!("/namespaces/{ns}"))
        );
        proxy.server.mount_json("GET", &space_path, 200, json!({"id": space_id, "slug": "retry-team", "namespace": {"id": proxy.server.namespace_id}})).await;
        proxy.server.mount_json("PATCH", &space_path, 200, json!({"outcome": "done", "id": space_id, "slug": "retry-team", "name": "Retry team", "role": "owner", "namespace": {"id": proxy.server.namespace_id}})).await;
        proxy
            .server
            .mount_json(
                "POST",
                &format!("{space_path}/members"),
                200,
                json!({"outcome": "done", "username": "user-two", "role": "viewer"}),
            )
            .await;
        proxy
            .server
            .mount_json(
                "PATCH",
                &format!("{space_path}/members/user-two"),
                200,
                json!({"outcome": "done", "username": "user-two", "role": "contributor"}),
            )
            .await;
    }
    proxy.server.mount_json("GET", &format!("{ns_path}/spaces/{space_id}/members"), 200, json!({"items": [{"person": {"id": member_id, "username": "user-two"}}], "next_cursor": null})).await;
    mount_member_delete_mocks(
        &proxy.server,
        &format!("{ns_path}/spaces/{space_id}/members/{member_id}"),
    )
    .await;
}

async fn mount_member_delete_mocks(server: &FakeServer, member_path: &str) {
    use wiremock::matchers::body_json;
    Mock::given(method("DELETE"))
        .and(path(member_path))
        .and(body_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(
            json!({"code": "validation.failed", "preview": [], "confirmation": "confirm-token"}),
        ))
        .up_to_n_times(1)
        .mount(&server.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(member_path))
        .and(body_json(
            json!({"confirm": true, "confirmation": "confirm-token"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .mount(&server.server)
        .await;
}

async fn assert_keyed_space_write(proxy: &Proxy, arguments: &[&str]) {
    let before = proxy.requests.lock().await.len();
    assert_success(&proxy.server.run(&output_args("json", arguments)).await);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), before + 1);
    assert_eq!(
        Uuid::parse_str(requests[before]["key"].as_str().unwrap())
            .unwrap()
            .get_version_num(),
        7
    );
    assert!(pending_writes(proxy).is_empty());
}

async fn assert_lost_member_removal_replay(proxy: &Proxy) {
    let arguments = [
        "member",
        "remove",
        "--yes",
        "user-two",
        "--space",
        "team/retry-team",
    ];
    let before = proxy.requests.lock().await.len();
    let preview = proxy.server.run(&output_args("json", &arguments)).await;
    assert_eq!(preview.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&preview.stderr).unwrap();
    let confirmation = problem["confirmation"].as_str().unwrap().to_owned();
    let confirm_arguments = [
        "member",
        "remove",
        "--yes",
        "--confirmation",
        confirmation.as_str(),
        "user-two",
        "--space",
        "team/retry-team",
    ];
    proxy.fault.store(LOSE_MEMBER_REMOVE, Ordering::SeqCst);
    let lost = proxy
        .server
        .run(&output_args("json", &confirm_arguments))
        .await;
    assert_eq!(lost.status.code(), Some(8));
    assert_eq!(pending_writes(proxy).len(), 1);
    assert_success(
        &proxy
            .server
            .run(&output_args("json", &confirm_arguments))
            .await,
    );
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), before + 3);
    assert_eq!(requests[before]["key"], "");
    assert_eq!(requests[before]["status"], 422);
    assert_eq!(requests[before + 1]["key"], requests[before + 2]["key"]);
    assert_eq!(requests[before + 2]["status"], 200);
    for (offset, confirm) in [(0, false), (1, true), (2, true)] {
        let req_body: Value =
            serde_json::from_str(requests[before + offset]["body"].as_str().unwrap()).unwrap();
        assert_eq!(req_body["confirm"], confirm);
    }
    assert!(pending_writes(proxy).is_empty());
}

#[tokio::test]
async fn request_approve_checks_an_edited_write_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    mount_edited_proposal_approval(&proxy.server).await;
    proxy
        .server
        .mount_write_outcome(json!({"state": "accepted", "key": "R-1"}))
        .await;
    assert_success(
        &proxy
            .server
            .run(&[
                "request",
                "show",
                "R-1",
                "--space",
                "release-team",
                "--json",
            ])
            .await,
    );

    let file = proxy.server.home.home().join("guide.md");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "Final draft").unwrap();
    let command = [
        "request",
        "approve",
        "R-1",
        "--space",
        "release-team",
        "--hash",
        "hash-1",
        "--content-file",
        file.to_str().unwrap(),
        "--json",
    ];
    proxy.fault.store(LOSE_PROPOSAL_APPROVAL, Ordering::SeqCst);
    let lost = proxy.server.run(&command).await;
    assert_success(&lost);
    assert_eq!(body(&lost)["state"], "accepted");
    let requests = proxy.requests.lock().await;
    assert!(
        requests[0]["body"]
            .as_str()
            .unwrap()
            .contains("Final draft")
    );
    assert_outcome_lookups(&requests, &[503, 200]);
}

fn assert_outcome_lookups(requests: &[Value], statuses: &[u16]) {
    let key = requests[0]["key"].as_str().unwrap();
    assert!(!key.is_empty());
    let lookups: Vec<_> = requests
        .iter()
        .filter(|request| {
            request["path"]
                .as_str()
                .is_some_and(|path| path.contains("/write-keys/"))
        })
        .collect();
    assert_eq!(lookups.len(), statuses.len(), "{requests:?}");
    for (lookup, status) in lookups.iter().zip(statuses) {
        assert_eq!(lookup["status"], *status);
        assert_eq!(lookup["key"], "");
        assert!(
            lookup["path"]
                .as_str()
                .unwrap()
                .contains(&format!("/write-keys/{key}/outcome "))
        );
    }
}

#[tokio::test]
async fn request_answer_explains_a_changed_hold_and_a_refused_outcome() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    let req_id = Uuid::now_v7().to_string();
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{ns_path}/spaces/release-team/requests/R-1"),
            200,
            json!({"id": req_id, "key": "R-1", "kind": "question", "status": "pending"}),
        )
        .await;
    let args = [
        "request",
        "answer",
        "R-1",
        "Next release",
        "--space",
        "release-team",
        "--json",
    ];

    proxy.fault.store(ANSWER_HELD_CHANGED, Ordering::SeqCst);
    let output = proxy.server.run(&args).await;
    let problem = assert_json_error(&output, 1, "request.held_changed");
    assert_eq!(problem["detail"], HELD_CHANGED_DETAIL);

    proxy.fault.store(LOSE_REFUSED_ANSWER, Ordering::SeqCst);
    let output = proxy.server.run(&args).await;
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
    let output = proxy.server.run(&args[..args.len() - 1]).await;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("That didn’t go through."), "{stderr}");
    assert!(stderr.contains("R-1 is pending."), "{stderr}");
}

#[tokio::test]
async fn agent_decline_checks_the_original_key_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    let agent = Uuid::now_v7().to_string();
    proxy
        .server
        .mount_json(
            "POST",
            &format!("{ns_path}/agents/{agent}/decline"),
            200,
            json!({}),
        )
        .await;
    proxy
        .server
        .mount_write_outcome(json!({"state": "accepted", "key": agent}))
        .await;
    proxy.requests.lock().await.clear();
    proxy.fault.store(LOSE_AGENT_DECLINE, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&[
            "agent",
            "decline",
            &agent,
            "--space",
            "release-team",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["state"], "accepted");
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert_outcome_lookups(&requests, &[200]);
}

async fn mount_edited_proposal_approval(fake: &FakeServer) {
    let (proposal_id, req_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let space_path = format!(
        "/api{}",
        api(&format!(
            "/namespaces/{}/spaces/release-team",
            fake.namespace_id
        ))
    );
    fake.mount_json("GET", &format!("{space_path}/requests/R-1"), 200, json!({
        "id": req_id, "key": "R-1", "kind": "proposal", "status": "pending", "approval_version": "av-1",
        "proposals": [{"id": proposal_id, "hash": "hash-1", "action": "create", "revision": 1, "status": "pending", "entry_path": "guide.md", "decisions": [{"operation": "approve_knowledge"}]}],
    })).await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{space_path}/knowledge/proposals/{proposal_id}/approve"
        )))
        .and(body_partial_json(
            json!({"edit": {"content": "Final draft"}, "hash": "hash-1"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"outcome": "done", "applied": {"edited_by": {"name": fake.username}}}),
        ))
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn goal_approve_checks_the_reviewed_request_after_a_lost_reply() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    mount_goal_replay_approval(&proxy.server).await;
    proxy
        .server
        .mount_write_outcome(json!({"state": "accepted", "key": "G-1"}))
        .await;
    assert_success(
        &proxy
            .server
            .run(&["request", "show", "R-1", "--space", "goal-replay"])
            .await,
    );

    let command = ["goal", "approve", "G-1", "--space", "goal-replay", "--json"];
    proxy.fault.store(LOSE_GOAL_APPROVAL, Ordering::SeqCst);
    let checked = proxy.server.run(&command).await;
    assert_success(&checked);
    assert_eq!(body(&checked)["state"], "accepted");
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert_outcome_lookups(&requests, &[200]);
}

#[tokio::test]
async fn knowledge_erase_replays_pending_write_for_target_namespace() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let org_b_ns_id = Uuid::now_v7().to_string();
    let history_path = mount_org_b_knowledge_erase(&proxy.server, &org_b_ns_id).await;
    add_secondary_sign_in(&proxy.server, "org-b", &org_b_ns_id);

    let confirm_args = [
        "knowledge",
        "erase",
        "Guide",
        "--space",
        "org-b/docs",
        "--name",
        "Guide",
        "--yes",
        "--confirmation",
        "erase-tok",
        "--json",
    ];
    proxy.fault.store(LOSE_KNOWLEDGE_ERASE, Ordering::SeqCst);
    let lost = proxy.server.run(&confirm_args).await;
    assert_eq!(lost.status.code(), Some(8));
    assert_eq!(pending_writes_for(&proxy.server, "team").len(), 0);
    assert_eq!(pending_writes_for(&proxy.server, "org-b").len(), 1);

    let replayed = proxy.server.run(&confirm_args).await;
    assert_success(&replayed);
    assert_eq!(pending_writes_for(&proxy.server, "org-b").len(), 0);

    let requests = proxy.requests.lock().await;
    let expected_line = format!("DELETE {history_path} HTTP/1.1");
    let deletes: Vec<_> = requests
        .iter()
        .filter(|req| req["path"].as_str() == Some(expected_line.as_str()))
        .collect();
    assert_eq!(deletes.len(), 2, "{requests:?}");
    assert!(!deletes[0]["key"].as_str().unwrap_or_default().is_empty());
    assert_eq!(deletes[0]["key"], deletes[1]["key"]);
    assert_eq!(deletes[0]["body"], deletes[1]["body"]);
}

fn add_secondary_sign_in(server: &FakeServer, namespace: &str, namespace_id: &str) {
    let path = server.home.home().join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut other = saved["sign_ins"][0].clone();
    other["id"] = json!(Uuid::now_v7());
    other["namespace"] = json!(namespace);
    other["namespace_id"] = json!(namespace_id);
    other["pending"] = json!([]);
    saved["sign_ins"].as_array_mut().unwrap().push(other);
    fs::write(path, saved.to_string()).unwrap();
}

fn pending_writes_for(server: &FakeServer, namespace: &str) -> Vec<Value> {
    let path = server.home.home().join(CREDENTIALS_FILE);
    let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    saved["sign_ins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["namespace"] == namespace)
        .unwrap()["pending"]
        .as_array()
        .unwrap()
        .clone()
}

async fn mount_org_b_knowledge_erase(server: &FakeServer, org_b_ns_id: &str) -> String {
    use wiremock::matchers::body_json;
    let space_id = Uuid::now_v7().to_string();
    let entry_id = Uuid::now_v7().to_string();
    let entry_path = format!(
        "/api{}/spaces/docs/knowledge/Guide",
        api("/namespaces/org-b")
    );
    Mock::given(method("GET"))
        .and(path(&entry_path))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": entry_id,
            "key": "K-1",
            "path": "Guide",
            "name": "Guide",
            "version": 1,
            "space": {"id": space_id},
        })))
        .up_to_n_times(1)
        .mount(&server.server)
        .await;
    server
        .mount_json(
            "GET",
            &entry_path,
            404,
            json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."}),
        )
        .await;
    let history_path = format!(
        "/api{}/spaces/{space_id}/knowledge/{entry_id}/history",
        api(&format!("/namespaces/{org_b_ns_id}"))
    );
    Mock::given(method("DELETE"))
        .and(path(&history_path))
        .and(body_json(
            json!({"confirm": true, "name": "Guide", "confirmation": "erase-tok"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .mount(&server.server)
        .await;
    history_path
}

async fn mount_goal_replay_approval(fake: &FakeServer) {
    let (goal_id, req_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let space_path = format!(
        "/api{}",
        api(&format!(
            "/namespaces/{}/spaces/goal-replay",
            fake.namespace_id
        ))
    );
    fake.mount_json(
        "GET",
        &format!("{space_path}/goals/G-1"),
        200,
        json!({
            "id": goal_id, "key": "G-1", "title": "Small launch", "terms": {"version": 1},
            "waiting": [{"kind": "proposal", "request": {"id": req_id, "key": "R-1"}}],
        }),
    )
    .await;
    let req_body = json!({"id": req_id, "key": "R-1", "kind": "proposal", "status": "pending", "target": {"kind": "goal", "id": goal_id, "key": "G-1", "version": 1}});
    for suffix in ["R-1", &req_id] {
        fake.mount_json(
            "GET",
            &format!("{space_path}/requests/{suffix}"),
            200,
            req_body.clone(),
        )
        .await;
    }
    fake.mount_json(
        "POST",
        &format!("{space_path}/goals/{goal_id}/approve"),
        200,
        json!({"outcome": "done", "terms": {"version": 2}, "title": "Small launch"}),
    )
    .await;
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
        (WRITE_NOTICE_WAITING, 5, &format!("{NOTICE_SAY}\n")),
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
            match (fault, mode) {
                (WRITE_REFUSED, "json") => {
                    assert_eq!(
                        serde_json::from_slice::<Value>(&output.stderr).unwrap(),
                        write_outcome_body(fault)
                    );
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
            "outcome": if fault == WRITE_NOTICE_WAITING { "waiting" } else { "done" },
            "say": NOTICE_SAY,
            "address": NOTICE_ADDRESS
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
        let body = json!({"id": NOTICE_ID, "kind": "question"}).to_string();
        return Some(json_http("200 OK", "application/json", &body));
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
    Some(json_http(status, content_type, &body))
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
    Some(json_http(
        "404 Not Found",
        "text/html",
        "<html>Not Found</html>",
    ))
}

fn file_delete_without_preview(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    if !headers.starts_with("DELETE ")
        || !headers.contains("/files/")
        || !headers.contains("/versions/")
        || !take_fault(&state.fault, FILE_DELETE_WITHOUT_PREVIEW)
    {
        return None;
    }
    Some(json_http(
        "200 OK",
        "application/json",
        &json!({"outcome":"done"}).to_string(),
    ))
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
    Some(json_http(
        "400 Bad Request",
        "application/json",
        &body.to_string(),
    ))
}

#[tokio::test]
async fn write_replay_follows_server_window_and_keeps_recorded_window_across_refresh() {
    let proxy = Proxy::with_limits(Some(json!({"write_replay": "60d"}))).await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    let space_id = Uuid::now_v7().to_string();
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{ns_path}/spaces/replay-60d/knowledge/K-1"),
            200,
            json!({"id": Uuid::now_v7(), "key": "K-1", "space": {"id": space_id}}),
        )
        .await;
    proxy
        .server
        .mount_json(
            "POST",
            &format!("{ns_path}/spaces/{space_id}/knowledge/K-1/comments"),
            201,
            json!({"comment": {"number": 1}, "body": "First"}),
        )
        .await;
    let args = [
        "comment",
        "add",
        "K-1",
        "--body",
        "First",
        "--space",
        "replay-60d",
        "--json",
    ];
    proxy.fault.store(LOSE_COMMENT_ADD, Ordering::SeqCst);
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
    assert_private_replay_direction().await;
}

async fn assert_private_replay_direction() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let (rev1, rev2) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let space_path = mount_private_replay_space(&proxy.server, &rev1, &rev2).await;

    let args = [
        "context",
        "set",
        "--space",
        "replay-30d-to-1d",
        "--revision",
        &rev1,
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

    proxy.server.mount_json("POST", &format!("{space_path}/personal-context"), 409, json!({"code": "knowledge.context_changed", "status": 409, "exit_code": 1, "detail": "Changed."})).await;
    let args2 = [
        "context",
        "set",
        "--space",
        "replay-30d-to-1d",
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
    assert_eq!(proxy.server.run(&args2).await.status.code(), Some(1));
    assert_ne!(proxy.requests.lock().await[0]["key"], key_1d);
}

async fn mount_private_replay_space(fake: &FakeServer, rev1: &str, rev2: &str) -> String {
    let space_id = Uuid::now_v7().to_string();
    let space_path = format!(
        "/api{}",
        api(&format!(
            "/namespaces/{}/spaces/replay-30d-to-1d",
            fake.namespace_id
        ))
    );
    fake.mount_json("GET", &space_path, 200, json!({"id": space_id, "slug": "replay-30d-to-1d", "name": "Replay team", "role": "owner", "namespace": {"id": fake.namespace_id}})).await;
    fake.mount_json(
        "GET",
        &format!("{space_path}/personal-context"),
        200,
        json!({"revision": rev1, "text": null}),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(format!("{space_path}/personal-context")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"revision": rev2, "text": "Keep"})),
        )
        .up_to_n_times(2)
        .mount(&fake.server)
        .await;
    space_path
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
    proxy
        .server
        .mount_json(
            "POST",
            "/api/oauth/device",
            200,
            json!({
                "device_code": "dev-team",
                "user_code": "ABCD-1234",
                "verification_uri": format!("{}/sign-in/code", proxy.url),
                "verification_uri_complete": format!("{}/sign-in/code?code=ABCD-1234", proxy.url),
                "expires_in": 600,
                "interval": 1,
            }),
        )
        .await;
    proxy
        .server
        .mount_device_login("team", &proxy.server.namespace_id, "tok-trunc")
        .await;
    assert_success(
        &proxy
            .server
            .run(&["login", "--server", &proxy.url, "--device", "--no-browser"])
            .await,
    );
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

async fn assert_lock_and_retry_env(proxy: &Proxy) {
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(proxy.server.home.home().join("credentials.lock"))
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
    let proxy = Proxy::with_limits(Some(json!({"texts": {"title": 200}}))).await;
    proxy.login().await;
    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    proxy
        .server
        .mount_json(
            "GET",
            &format!("{ns_path}/agents"),
            200,
            json!({"items": [], "next_cursor": null}),
        )
        .await;
    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/spaces/refresh-team/goals")))
        .respond_with(|req: &wiremock::Request| {
            let input: Value = serde_json::from_slice(&req.body).unwrap();
            ResponseTemplate::new(201)
                .set_body_json(json!({"outcome": "done", "key": "G-1", "title": input["title"]}))
        })
        .up_to_n_times(2)
        .mount(&proxy.server.server)
        .await;

    let before = proxy.discovery_calls.load(Ordering::SeqCst);
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), before);

    proxy.discovery_override.lock().await.limits_patch =
        Some(json!({"request_timeout": "60s", "texts": {"title": 400}}));
    expire_limits_timestamp(&proxy.server);
    let outcome = format!("{}end", "word ".repeat(59));
    let created = run_goal_set(&proxy.server, "refresh-team", &outcome).await;
    assert_eq!(body(&created)["title"], outcome);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), before + 1);
    assert_eq!(
        proxy.server.credentials()["limits"]["request_timeout"],
        "60s"
    );
    assert_old_and_failing_discovery(&proxy, "refresh-team", &outcome).await;
}

fn expire_limits_timestamp(fake: &FakeServer) {
    let mut saved = fake.credentials();
    saved["limits_fetched_at"] = json!(0);
    fake.save_credentials(&saved);
}

async fn run_goal_set(fake: &FakeServer, space: &str, outcome: &str) -> Output {
    let out = fake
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
    assert_success(&out);
    out
}

async fn assert_old_and_failing_discovery(proxy: &Proxy, space: &str, outcome: &str) {
    {
        let mut guard = proxy.discovery_override.lock().await;
        guard.fail_once = true;
        guard.limits_patch = None;
    }
    expire_limits_timestamp(&proxy.server);
    assert_eq!(
        body(&run_goal_set(&proxy.server, space, outcome).await)["title"],
        outcome
    );

    proxy.discovery_override.lock().await.strip_limits = true;
    clear_limits_fetched_at(&proxy.server);
    let calls = proxy.discovery_calls.load(Ordering::SeqCst);
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 1);
    let updated = proxy.server.credentials();
    assert!(updated.get("limits").is_none() && updated["limits_fetched_at"].is_u64());
    assert_success(&proxy.server.run(&["agent", "list", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 1);

    let ns_path = format!(
        "/api{}",
        api(&format!("/namespaces/{}", proxy.server.namespace_id))
    );
    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/spaces/{space}/goals")))
        .respond_with(|req: &wiremock::Request| {
            let input: Value = serde_json::from_slice(&req.body).unwrap();
            ResponseTemplate::new(201)
                .set_body_json(json!({"outcome": "done", "key": "G-2", "title": input["title"]}))
        })
        .mount(&proxy.server.server)
        .await;
    assert!(
        body(&run_goal_set(&proxy.server, space, outcome).await)["title"]
            .as_str()
            .unwrap()
            .chars()
            .count()
            <= 200
    );
}

#[tokio::test]
async fn discovery_refresh_racing_token_rotation_and_pending_write_keeps_both() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    mount_racing_discovery_routes(&proxy.server).await;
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

    let rotated = rotate_token_and_lose_comment(&proxy, original_fetched_at).await;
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

async fn mount_racing_discovery_routes(fake: &FakeServer) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "GET",
        &format!("{ns_path}/agents"),
        200,
        json!({"items": [], "next_cursor": null}),
    )
    .await;
    let race_space_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/race-team/knowledge/K-1"),
        200,
        json!({"id": Uuid::now_v7(), "key": "K-1", "space": {"id": race_space_id}}),
    )
    .await;
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{race_space_id}/knowledge/K-1/comments"),
        201,
        json!({"comment": {"number": 1}, "body": "Race"}),
    )
    .await;
    fake.mount_json("POST", "/api/oauth/token", 200, json!({"access_token": "rotated-access", "refresh_token": "rotated-refresh", "expires_in": 900, "token_type": "Bearer"})).await;
}

async fn rotate_token_and_lose_comment(proxy: &Proxy, original_fetched_at: Value) -> String {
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
                "comment",
                "add",
                "K-1",
                "--body",
                "Race",
                "--space",
                "race-team",
                "--json"
            ])
            .await
            .status
            .code(),
        Some(8)
    );
    rotated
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

async fn mount_remove_blocker_links(
    fake: &FakeServer,
    (space_id, other_space_id): (&str, &str),
    (task_id, blocker_id): (&str, &str),
) {
    fake.mount_namespace_reads().await;
    for ns_ref in ["team", fake.namespace_id.as_str()] {
        let prefix = format!("/api{}", api(&format!("/namespaces/{ns_ref}")));
        fake.mount_json(
            "GET",
            &format!("{prefix}/spaces/team"),
            200,
            json!({"id": space_id, "slug": "team", "name": "Team", "role": "admin", "namespace": {"id": fake.namespace_id}}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{prefix}/spaces/other"),
            200,
            json!({"id": other_space_id, "slug": "other", "name": "Other", "role": "admin", "namespace": {"id": fake.namespace_id}}),
        )
        .await;
        for space_ref in ["team", space_id] {
            fake.mount_json(
                "GET",
                &format!("{prefix}/spaces/{space_ref}/tasks/T-2"),
                200,
                json!({"task_id": task_id, "key": "T-2", "space": {"id": space_id, "slug": "team"}}),
            )
            .await;
        }
        fake.mount_json(
            "GET",
            &format!("{prefix}/links/abcd1234"),
            200,
            json!({
                "kind": "task",
                "id": blocker_id,
                "key": "T-1",
                "address": format!("{}/team/team/tasks/T-1", fake.url),
                "space": {"id": space_id, "slug": "team"},
                "namespace": {"id": fake.namespace_id, "slug": "team"},
            }),
        )
        .await;
    }
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    Mock::given(method("DELETE"))
        .and(path(format!(
            "{ns_path}/spaces/{space_id}/tasks/{task_id}/blockers/T-1"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "outcome": "done",
            "task_id": task_id,
            "key": "T-2",
            "title": "After",
        })))
        .expect(2)
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn remove_blocker_accepts_address_and_short_link_in_same_space() {
    let fake = FakeServer::start().await;
    let (space_id, other_space_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let (task_id, blocker_id) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    mount_remove_blocker_links(&fake, (&space_id, &other_space_id), (&task_id, &blocker_id)).await;

    let task_address = format!("{}/team/team/tasks/T-2", fake.url);
    let blocker_address = format!("{}/team/team/tasks/T-1", fake.url);
    let blocker_short = format!("{}/t/abcd1234", fake.url);
    let by_short = fake
        .run(&[
            "task",
            "remove-blocker",
            &task_address,
            &blocker_short,
            "--json",
        ])
        .await;
    assert_success(&by_short);
    assert_eq!(body(&by_short)["key"], "T-2");

    let by_address = fake
        .run(&[
            "task",
            "remove-blocker",
            "T-2",
            &blocker_address,
            "--space",
            "team",
            "--json",
        ])
        .await;
    assert_success(&by_address);

    let cross_space = fake
        .run(&[
            "task",
            "remove-blocker",
            "T-2",
            &format!("{}/team/other/tasks/T-9", fake.url),
            "--space",
            "team",
            "--json",
        ])
        .await;
    assert_json_error(&cross_space, 2, "cli.usage");
}

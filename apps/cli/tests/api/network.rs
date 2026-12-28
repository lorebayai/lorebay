use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use httpdate::fmt_http_date;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Notify};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, timeout};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};

use crate::helpers::{
    AGENT_FILE_BYTES, CREDENTIALS_FILE, DeviceSigningIn, SECOND_USERNAME, Server, WAIT,
    agents_path, api, assert_signed_out, assert_success, assert_usage, body, create, create_task,
    knowledge_json, list_items, next_command, oauth, output_args, path_commands, run_list_hint,
};

#[tokio::test]
async fn audit_csv_rejects_invalid_counts_and_incomplete_body() {
    let proxy = Proxy::configured(json!({"audit": true})).await;
    proxy.login().await;
    let valid = proxy.server.run(&["audit", "list", "--csv"]).await;
    assert_success(&valid);
    for fault in [
        CSV_MISSING_EVENTS,
        CSV_MISSING_SPACES,
        CSV_NEGATIVE,
        CSV_GROUPED,
        CSV_QUOTED,
        CSV_TRUNCATED,
    ] {
        proxy.fault.store(fault, Ordering::SeqCst);
        let output = proxy.server.run(&["audit", "list", "--csv"]).await;
        assert_eq!(output.status.code(), Some(8), "fault {fault}: {:?}", output);
        assert!(
            output.stdout.is_empty(),
            "fault {fault}: {:?}",
            output.stdout
        );
        let text = String::from_utf8_lossy(&output.stderr);
        if fault == CSV_TRUNCATED {
            assert_eq!(
                text,
                "Could not connect to 127.0.0.1 or verify its certificate.\n"
            );
        } else {
            assert_eq!(text, "The server returned an invalid response.\n");
        }
    }
}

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
    for (group, verb) in [
        ("knowledge", "show"),
        ("request", "show"),
        ("file", "download"),
    ] {
        let before = proxy.calls.load(Ordering::SeqCst);
        let refused = proxy
            .server
            .run(&[group, verb, "missing /?&%+é", "--space", &space, "--json"])
            .await;
        assert_eq!(refused.status.code(), Some(4));
        assert_eq!(
            serde_json::from_slice::<Value>(&refused.stderr).unwrap()["code"],
            "not_found.generic"
        );
        assert_eq!(proxy.calls.load(Ordering::SeqCst), before + 1);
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
async fn agent_list_reports_delayed_pool_timeout_without_retry() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let path = proxy.server.home().join(CREDENTIALS_FILE);
    let credentials = fs::read(&path).unwrap();
    let calls = proxy.calls.load(Ordering::SeqCst);
    proxy.fault.store(DELAYED_POOL_TIMEOUT, Ordering::SeqCst);

    let output = proxy.server.run(&["agent", "list", "--json"]).await;

    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(problem["code"], "server.timeout");
    assert_eq!(problem["title"], "Server busy");
    assert_eq!(problem["status"], 503);
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls + 1);
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 0);
    assert_eq!(fs::read(path).unwrap(), credentials);
}

#[tokio::test]
async fn agent_disconnect_sends_confirmed_control_body() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.server.agent("No body").await;
    let listed = proxy.server.run(&["agent", "list", "--json"]).await;
    assert_success(&listed);
    let id = list_items(&listed)[0]["id"].as_str().unwrap().to_owned();
    proxy.requests.lock().await.clear();
    let output = proxy
        .server
        .run(&["agent", "disconnect", &id, "--yes", "--json"])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["agent"]["id"], id);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(requests[0]["body"].as_str().unwrap()).unwrap(),
        json!({"confirm":true})
    );
    assert_eq!(requests[0]["content_type"], "application/json");
    assert_eq!(requests[0]["status"], 200);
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
async fn login_device_waits_at_slower_pace_when_server_requests_slow_down() {
    let device = json!({"poll": "1s", "code": "25s"});
    let requests = approved_device_polls(device, DEVICE_SLOW_DOWN, 2).await;
    assert!(requests.len() >= 2);
    assert_eq!(requests[0]["status"], 400);
    assert_eq!(requests[0]["error"], "slow_down");
    for request in &requests[1..requests.len() - 1] {
        assert_eq!(request["status"], 400);
        assert_eq!(request["error"], "authorization_pending");
    }
    let last = requests.last().unwrap();
    assert_eq!(last["status"], 200);
    assert!(last["error"].is_null());
    assert_minimum_spacing(&requests[..1], 1000);
    assert_minimum_spacing(&requests[1..], 6000);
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
async fn login_device_retries_when_server_returns_errors() {
    let device = json!({"poll": "1s", "code": "20s"});
    let requests = approved_device_polls(device, DEVICE_UNAVAILABLE, 3).await;
    assert_poll_order(&requests, &[503, 500]);
    assert_minimum_spacing(&requests[1..2], 2000);
    assert_minimum_spacing(&requests[2..3], 4000);
    assert_minimum_spacing(&requests[3..], 1000);
}

#[tokio::test]
async fn login_device_restores_slower_pace_when_server_recovers() {
    let device = json!({"poll": "1s", "code": "45s"});
    let requests = approved_device_polls(device, DEVICE_SLOW_DOWN_OUTAGE, 3).await;
    assert_eq!(requests.len(), 4);
    assert_eq!(
        requests
            .iter()
            .map(|r| r["status"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![400, 503, 400, 200]
    );
    assert!(requests[1]["elapsed_ms"].as_u64().unwrap() >= 6000);
    assert!(requests[2]["elapsed_ms"].as_u64().unwrap() >= 12000);
    assert!((6000..9000).contains(&requests[3]["elapsed_ms"].as_u64().unwrap()));
}

#[tokio::test]
async fn login_device_retries_at_server_pace_when_rate_limited() {
    let device = json!({"poll": "1s"});
    let requests = approved_device_polls(device, DEVICE_RATE_LIMIT, 3).await;
    assert_poll_order(&requests, &[429, 429]);
    assert_minimum_spacing(&requests[1..2], 2000);
    assert_minimum_spacing(&requests[2..], 1000);
}

#[tokio::test]
async fn login_device_waits_until_date_when_rate_limited() {
    let device = json!({"poll": "1s"});
    let requests = approved_device_polls(device, DEVICE_RATE_LIMIT_DATE, 3).await;
    assert_poll_order(&requests, &[429, 429]);
    assert_minimum_spacing(&requests[1..2], 2000);
    assert_minimum_spacing(&requests[2..], 1000);
}

#[tokio::test]
async fn login_device_stops_at_expiry_when_token_request_does_not_return() {
    let proxy = Proxy::configured(json!({"sign_in": {"advanced": {"device":
        {"poll": "1s", "code": "3s"}}}}))
    .await;
    proxy.fault.store(DEVICE_STALL, Ordering::SeqCst);
    let started = Instant::now();
    let login = proxy.device_login().await;
    let output = login.finish().await;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("expired_token"));
    assert!(started.elapsed() < HTTP_DEADLINE);
    assert!(!proxy.server.home().join(CREDENTIALS_FILE).exists());
}

#[tokio::test]
async fn login_device_refuses_metadata_endpoint_on_another_server() {
    let proxy = Proxy::start().await;
    proxy.fault.store(CHANGE_DEVICE_METADATA, Ordering::SeqCst);
    let output = proxy
        .server
        .run(&["login", "--server", &proxy.url, "--device", "--json"])
        .await;
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("Open this address"));
    assert!(!proxy.server.home().join(CREDENTIALS_FILE).exists());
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
const DEVICE_SLOW_DOWN: u8 = 4;
const DEVICE_DISCONNECT: u8 = 5;
const DEVICE_RATE_LIMIT: u8 = 6;
const DEVICE_RATE_LIMIT_AGAIN: u8 = 7;
const DEVICE_STALL: u8 = 8;
const CHANGE_DEVICE_METADATA: u8 = 9;
const DEVICE_UNAVAILABLE: u8 = 10;
const DEVICE_SERVER_ERROR: u8 = 11;
const DEVICE_SLOW_DOWN_OUTAGE: u8 = 12;
const DEVICE_OUTAGE_ONCE: u8 = 13;
const DEVICE_RATE_LIMIT_DATE: u8 = 14;
const DEVICE_RATE_LIMIT_PAST_DATE: u8 = 15;
const CONTROL_CHARACTERS: u8 = 16;
const DELAYED_POOL_TIMEOUT: u8 = 18;
const WRITE_UNAVAILABLE: u8 = 19;
const NO_CLI_SIGN_IN: u8 = 32;
const NO_OAUTH: u8 = 33;
const WRITE_IN_PROGRESS: u8 = 34;
const WRITE_IN_PROGRESS_DEFAULT: u8 = 35;
const WRITE_IN_PROGRESS_AGAIN: u8 = 37;
const REFRESH_ENDED: u8 = 38;
const WRITE_IN_PROGRESS_ZERO: u8 = 39;
const WRITE_UNAUTHORIZED: u8 = 40;
const WRITE_DELAY_BODY: u8 = 41;
const CSV_MISSING_EVENTS: u8 = 42;
const CSV_MISSING_SPACES: u8 = 43;
const CSV_NEGATIVE: u8 = 44;
const CSV_GROUPED: u8 = 45;
const CSV_QUOTED: u8 = 46;
const CSV_TRUNCATED: u8 = 47;
const STALE_KNOWLEDGE_READ: u8 = 48;
pub(super) const LOSE_KNOWLEDGE_WRITE: u8 = 49;
const RULE_PAGE_ONE: u8 = 50;
const WRITE_WAITING: u8 = 51;
const WRITE_NOTICE_WAITING: u8 = 74;
const WRITE_NOTICE_DONE: u8 = 75;
const NOTICE_ID: &str = "f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const NOTICE_ADDRESS: &str =
    "https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const NOTICE_SAY: &str = "A request is waiting · open in Lorebay: https://lorebay.test/team/team/requests/f781ed92-b0de-4cfb-b8a0-80203b9ae5df";
const WRITE_PARTLY_DONE: u8 = 52;
const WRITE_REFUSED: u8 = 53;
const STALE_REQUEST_READ: u8 = 54;
pub(super) const LOSE_REQUEST_WRITE: u8 = 55;
const LOSE_MEMBER_REMOVE: u8 = 56;
pub(super) const LOSE_CONTEXT_WRITE: u8 = 57;
pub(super) const LOSE_CONTEXT_DELETE: u8 = 58;
pub(super) const FAIL_CONTEXT_WRITE_KEYED: u8 = 59;
pub(super) const LOSE_PIN_WRITE: u8 = 60;
pub(super) const HOLD_PIN_LOOKUP: u8 = 61;
pub(super) const SELF_HOSTED_EDITION: u8 = 62;
pub(super) const CLOUD_EDITION: u8 = 63;
pub(super) const LOSE_PROFILE_WRITE: u8 = 64;
pub(super) const PROFILE_EMAIL_LINKS_SENT: u8 = 65;
pub(super) const PROFILE_EMAIL_BROWSER_ONLY: u8 = 66;
pub(super) const LOSE_PROFILE_EMAIL: u8 = 67;
pub(super) const PROFILE_EMAIL_INVALID: u8 = 68;
const PERSON_PAGE_ONE: u8 = 69;
const AGENT_PAGE_ONE: u8 = 70;
const AGENT_FAIL_FALLBACK: u8 = 71;
const AGENT_IMPOSSIBLE_TOTAL: u8 = 72;
const AGENT_MISSING_TOTAL: u8 = 73;
pub(super) const LOSE_PERSON_REMOVE: u8 = 74;
pub(super) const REFUSE_SIGN_IN_END: u8 = 75;
pub(super) const HOLD_SIGN_IN_END: u8 = 76;
pub(super) const LOSE_COMMENT_ADD: u8 = 77;
pub(super) const SPACE_LESS_REQUEST: u8 = 78;
pub(super) const REFUSE_NAMESPACE_READ: u8 = 79;
const POOL_TIMEOUT_DELAY: Duration = Duration::from_secs(11);
const HTTP_DEADLINE: Duration = Duration::from_secs(8);

pub(super) struct Proxy {
    pub(super) server: Server,
    pub(super) url: String,
    pub(super) fault: Arc<AtomicU8>,
    pub(super) calls: Arc<AtomicUsize>,
    pub(super) refreshes: Arc<AtomicUsize>,
    pub(super) requests: Arc<Mutex<Vec<Value>>>,
    pub(super) record_space_gets: Arc<AtomicBool>,
    pub(super) pin_lookup_held: Arc<Notify>,
    pub(super) release_pin_lookup: Arc<Notify>,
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
    pin_lookup_held: Arc<Notify>,
    release_pin_lookup: Arc<Notify>,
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
        let pin_lookup_held = Arc::new(Notify::new());
        let release_pin_lookup = Arc::new(Notify::new());
        let state = ProxyState::builder()
            .upstream(server.url.clone())
            .team_id(server.team_id().await)
            .fault(fault.clone())
            .calls(calls.clone())
            .refreshes(refreshes.clone())
            .requests(requests.clone())
            .record_space_gets(record_space_gets.clone())
            .pin_lookup_held(pin_lookup_held.clone())
            .release_pin_lookup(release_pin_lookup.clone())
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
            pin_lookup_held,
            release_pin_lookup,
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
    hold_pin_lookup(&state, &headers).await;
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
    if let Some(response) = csv_response(&state, &headers)
        .or_else(|| write_outcome_response(&state, &headers))
        .or_else(|| request_fault_response(&state, &headers, refresh))
        .or_else(|| profile_email_response(&state, &headers, &body))
    {
        record_request(&state, &headers, &body, &response).await;
        return socket.write_all(&response).await;
    }
    let response = upstream(&state.upstream, &request, &body).await?;
    if state.fault.load(Ordering::SeqCst) == DELAYED_POOL_TIMEOUT {
        sleep(POOL_TIMEOUT_DELAY).await;
    }
    let response = if device {
        device_response(&state, &request, &body, response).await?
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

fn ends_sign_in(headers: &str) -> bool {
    headers.starts_with(&format!("DELETE /api{} ", api("/sign-in")))
}

async fn hold_pin_lookup(state: &ProxyState, headers: &str) {
    if headers.starts_with("GET ")
        && headers
            .lines()
            .next()
            .is_some_and(|line| line.contains("/knowledge/"))
        && take_fault(&state.fault, HOLD_PIN_LOOKUP)
        || ends_sign_in(headers) && take_fault(&state.fault, HOLD_SIGN_IN_END)
    {
        state.pin_lookup_held.notify_one();
        state.release_pin_lookup.notified().await;
    }
}

fn lose_write_reply(state: &ProxyState, headers: &str) -> bool {
    if !headers.contains("idempotency-key:") {
        return false;
    }
    let path = headers.lines().next().unwrap_or_default();
    ((headers.starts_with("POST ") || headers.starts_with("DELETE "))
        && (path.contains("/pins/") || path.ends_with("/pins HTTP/1.1"))
        && take_fault(&state.fault, LOSE_PIN_WRITE))
        || (headers.starts_with("DELETE ")
            && ((headers.contains("/members/") && take_fault(&state.fault, LOSE_MEMBER_REMOVE))
                || (path.contains("/people/") && take_fault(&state.fault, LOSE_PERSON_REMOVE))
                || (headers.contains("/personal-context")
                    && take_fault(&state.fault, LOSE_CONTEXT_DELETE))))
        || (headers.starts_with("POST ")
            && path.contains("/comments ")
            && take_fault(&state.fault, LOSE_COMMENT_ADD))
        || (headers.starts_with("PATCH ")
            && headers.contains("/me/profile")
            && take_fault(&state.fault, LOSE_PROFILE_WRITE))
        || (headers.starts_with("POST ")
            && [
                ("/knowledge/", LOSE_KNOWLEDGE_WRITE),
                ("/requests/", LOSE_REQUEST_WRITE),
                ("/goals/", LOSE_REQUEST_WRITE),
                ("/personal-context", LOSE_CONTEXT_WRITE),
            ]
            .into_iter()
            .any(|(path, fault)| headers.contains(path) && take_fault(&state.fault, fault)))
}

fn limited_rule_request(request: Vec<u8>, headers: &str, fault: u8) -> Vec<u8> {
    let target = match fault {
        RULE_PAGE_ONE => "/knowledge/rules",
        PERSON_PAGE_ONE => "/people",
        AGENT_PAGE_ONE | AGENT_FAIL_FALLBACK | AGENT_IMPOSSIBLE_TOTAL | AGENT_MISSING_TOTAL => {
            "/agents"
        }
        _ => return request,
    };
    let line = headers.lines().next().unwrap_or_default();
    if !headers.starts_with("GET ") || !line.contains(target) || line.contains("limit=") {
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

fn csv_response(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    if headers.contains("/audit-events") {
        let fault = state.fault.load(Ordering::SeqCst);
        if (CSV_MISSING_EVENTS..=CSV_TRUNCATED).contains(&fault) && take_fault(&state.fault, fault)
        {
            let events = match fault {
                CSV_MISSING_EVENTS => "",
                CSV_NEGATIVE => "Lorebay-Hidden-Events: -1\r\n",
                CSV_GROUPED => "Lorebay-Hidden-Events: 1,000\r\n",
                CSV_QUOTED => "Lorebay-Hidden-Events: \"1\"\r\n",
                _ => "Lorebay-Hidden-Events: 0\r\n",
            };
            let spaces = if fault == CSV_MISSING_SPACES {
                ""
            } else {
                "Lorebay-Hidden-Private-Spaces: 0\r\n"
            };
            let body = if fault == CSV_TRUNCATED {
                "8\r\nevent_id\r\n"
            } else {
                "0\r\n\r\n"
            };
            return Some(format!("HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\n{events}{spaces}Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n{body}").into_bytes());
        }
    }
    None
}

fn agent_fallback_fault_response(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    if !headers.starts_with("GET ") {
        return None;
    }
    let line = headers.lines().next()?;
    if !line.contains("/agents")
        || !line.contains("limit=1")
        || line.contains("cursor=")
        || !take_fault(&state.fault, AGENT_FAIL_FALLBACK)
    {
        return None;
    }
    let problem = json!({"code":"server.timeout","detail":"Try again.","exit_code":8}).to_string();
    Some(format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}", problem.len()).into_bytes())
}

fn context_fault_response(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    if !headers.contains("idempotency-key:")
        || !headers.contains("/personal-context")
        || !take_fault(&state.fault, FAIL_CONTEXT_WRITE_KEYED)
    {
        return None;
    }
    let problem =
        json!({"code":"server.timeout","detail":"Try this write again.","exit_code":8}).to_string();
    Some(format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}", problem.len()).into_bytes())
}

// Refuses every time: the CLI refreshes and tries once more.
fn sign_in_end_response(state: &ProxyState, headers: &str) -> Option<Vec<u8>> {
    let refused = match state.fault.load(Ordering::SeqCst) {
        REFUSE_NAMESPACE_READ => {
            headers.starts_with(&format!("GET /api{} ", api("/namespaces/team")))
        }
        REFUSE_SIGN_IN_END => ends_sign_in(headers),
        _ => false,
    };
    if !refused {
        return None;
    }
    let problem = json!({"code":"auth.unauthorized", "exit_code":3, "status":401,
        "detail":"Refresh this sign-in."})
    .to_string();
    let response = format!(
        "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}",
        problem.len()
    );
    Some(response.into_bytes())
}

fn request_fault_response(state: &ProxyState, headers: &str, refresh: bool) -> Option<Vec<u8>> {
    if let Some(response) = context_fault_response(state, headers)
        .or_else(|| agent_fallback_fault_response(state, headers))
        .or_else(|| sign_in_end_response(state, headers))
    {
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
    if ["POST", "PATCH", "DELETE"].iter().any(|method| {
        headers.starts_with(&format!("{method} /api{}", api("/namespaces/team/spaces")))
    }) && take_fault(&state.fault, WRITE_UNAVAILABLE)
    {
        let problem =
            json!({"code":"server.timeout","detail":"Try this write again.","exit_code":8})
                .to_string();
        let response = format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}", problem.len()).into_bytes();
        return Some(response);
    }
    if take_fault(&state.fault, WRITE_UNAUTHORIZED) {
        state.fault.store(WRITE_IN_PROGRESS_AGAIN, Ordering::SeqCst);
        let problem = json!({"code":"auth.unauthorized", "exit_code":3, "status":401,
            "detail":"Refresh this sign-in."})
        .to_string();
        return Some(format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{problem}", problem.len()).into_bytes());
    }
    let fault = state.fault.load(Ordering::SeqCst);
    if headers.contains("idempotency-key: ")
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

async fn device_response(
    state: &ProxyState,
    request: &[u8],
    body: &[u8],
    response: Vec<u8>,
) -> io::Result<Vec<u8>> {
    if take_fault(&state.fault, DEVICE_SLOW_DOWN) {
        let body = json!({"error": "slow_down"}).to_string();
        return Ok(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    if state
        .fault
        .compare_exchange(
            DEVICE_SLOW_DOWN_OUTAGE,
            DEVICE_OUTAGE_ONCE,
            Ordering::SeqCst,
            Ordering::SeqCst,
        )
        .is_ok()
    {
        return upstream(&state.upstream, request, body).await;
    }
    if let Some(response) = dated_rate_limit_response(&state.fault) {
        return Ok(response);
    }
    if let Some(response) = server_error_response(&state.fault) {
        return Ok(response);
    }
    if take_fault(&state.fault, DEVICE_DISCONNECT) {
        return Ok(Vec::new());
    }
    if take_fault(&state.fault, DEVICE_STALL) {
        sleep(WAIT).await;
    }
    if state
        .fault
        .compare_exchange(
            DEVICE_RATE_LIMIT,
            DEVICE_RATE_LIMIT_AGAIN,
            Ordering::SeqCst,
            Ordering::SeqCst,
        )
        .is_ok()
    {
        return Ok(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec());
    }
    if take_fault(&state.fault, DEVICE_RATE_LIMIT_AGAIN) {
        return Ok(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec());
    }
    Ok(response)
}

fn dated_rate_limit_response(fault: &AtomicU8) -> Option<Vec<u8>> {
    let deadline = if take_fault(fault, DEVICE_RATE_LIMIT_DATE) {
        fault.store(DEVICE_RATE_LIMIT_PAST_DATE, Ordering::SeqCst);
        SystemTime::now() + Duration::from_secs(3)
    } else if take_fault(fault, DEVICE_RATE_LIMIT_PAST_DATE) {
        UNIX_EPOCH
    } else {
        return None;
    };
    let date = fmt_http_date(deadline);
    Some(format!("HTTP/1.1 429 Too Many Requests\r\nRetry-After: {date}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes())
}

fn server_error_response(fault: &AtomicU8) -> Option<Vec<u8>> {
    let (status, content_type, body) = if take_fault(fault, DEVICE_UNAVAILABLE) {
        fault.store(DEVICE_SERVER_ERROR, Ordering::SeqCst);
        (
            "503 Service Unavailable",
            "text/html",
            "<html>Temporarily unavailable</html>",
        )
    } else if take_fault(fault, DEVICE_SERVER_ERROR) {
        (
            "500 Internal Server Error",
            "application/json",
            "{\"error\":\"server_error\"}",
        )
    } else if take_fault(fault, DEVICE_OUTAGE_ONCE) {
        (
            "503 Service Unavailable",
            "text/html",
            "<html>Temporarily unavailable</html>",
        )
    } else {
        return None;
    };
    Some(format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

fn change_response(state: &ProxyState, headers: &str, response: Vec<u8>) -> io::Result<Vec<u8>> {
    let response = knowledge_response(state, headers, response)?;
    let path = headers.lines().next().unwrap_or_default();
    if state.fault.load(Ordering::SeqCst) == SPACE_LESS_REQUEST
        && (path.contains("/links/") || path.contains("/requests/"))
    {
        return space_less_response(&response);
    }
    let agents = headers.starts_with(&format!("GET /api{}", agents_path("team")));
    if agents && take_fault(&state.fault, AGENT_IMPOSSIBLE_TOTAL) {
        return rewrite_json(response, |body| body["total"] = json!(1));
    }
    if agents && take_fault(&state.fault, AGENT_MISSING_TOTAL) {
        return rewrite_json(response, |body| {
            body.as_object_mut().map(|map| map.remove("total"));
        });
    }
    if agents && take_fault(&state.fault, DELAYED_POOL_TIMEOUT) {
        let body = json!({"type": "about:blank", "code": "server.timeout",
            "title": "Server busy", "status": 503, "detail":"The server is busy.", "exit_code":8, "errors": []})
        .to_string();
        return Ok(format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\nRetry-After: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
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
    if !headers.starts_with("GET /.well-known/") {
        return Ok(response);
    }
    let field = if take_fault(&state.fault, CHANGE_METADATA) {
        "token_endpoint"
    } else if take_fault(&state.fault, CHANGE_DEVICE_METADATA) {
        "device_authorization_endpoint"
    } else {
        return Ok(response);
    };
    rewrite_json(response, |metadata| {
        metadata[field] = json!(format!("http://127.0.0.1:1{}", oauth("/device")));
    })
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

#[expect(
    clippy::unwrap_used,
    reason = "The scenario controls the response and retry captures."
)]
fn knowledge_response(state: &ProxyState, headers: &str, response: Vec<u8>) -> io::Result<Vec<u8>> {
    let knowledge = headers.contains("/knowledge/");
    let request = headers.contains("/requests/");
    if !headers.starts_with("GET ")
        || !((knowledge && take_fault(&state.fault, STALE_KNOWLEDGE_READ))
            || (request && take_fault(&state.fault, STALE_REQUEST_READ)))
    {
        return Ok(response);
    }
    let start = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let mut entry: Value = serde_json::from_slice(&response[start + 4..])?;
    if knowledge {
        entry["version"] = json!(entry["version"].as_i64().unwrap() - 1);
    } else if entry["kind"] == "proposal" {
        entry["proposals"][0]["revision"] =
            json!(entry["proposals"][0]["revision"].as_i64().unwrap() - 1);
        entry["proposals"][0]["hash"] = json!("stale");
    } else {
        for decision in entry["decisions"].as_array_mut().unwrap() {
            if let Some(version) = decision["bound"]["version"].as_i64() {
                decision["bound"]["version"] = json!(version - 1);
            }
        }
    }
    let body = entry.to_string();
    Ok(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

/// Answers as for a request in no space, which no server without a request kind of its own holds.
fn space_less_response(response: &[u8]) -> io::Result<Vec<u8>> {
    let start = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let head = String::from_utf8_lossy(&response[..start]);
    let status = head.lines().next().unwrap_or_default();
    let mut answer: Value = serde_json::from_slice(&response[start + 4..])?;
    for field in ["space", "key"] {
        if let Some(value) = answer.get_mut(field) {
            *value = Value::Null;
        }
    }
    let body = answer.to_string();
    Ok(format!("{status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

fn discovery_response(state: &ProxyState, response: Vec<u8>) -> io::Result<Vec<u8>> {
    let missing = if take_fault(&state.fault, NO_CLI_SIGN_IN) {
        Some("cli_sign_in")
    } else if take_fault(&state.fault, NO_OAUTH) {
        Some("oauth")
    } else {
        None
    };
    let edition = match state.fault.load(Ordering::SeqCst) {
        CLOUD_EDITION => Some("cloud"),
        SELF_HOSTED_EDITION => Some("self-hosted"),
        _ => None,
    };
    if missing.is_none() && edition.is_none() {
        return Ok(response);
    }
    let start = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let mut discovery: Value = serde_json::from_slice(&response[start + 4..])?;
    if let Some(missing) = missing {
        discovery["surfaces"]
            .as_array_mut()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
            .retain(|surface| surface != missing);
    }
    if let Some(edition) = edition {
        discovery["edition"] = json!(edition);
        discovery["extensions"] = json!([{"name": "new_orgs"}, {"name": "billing"}]);
    }
    let body = discovery.to_string();
    Ok(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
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

// `lorebayd` offers no email change, so the proxy answers that call itself.
fn profile_email_response(state: &ProxyState, headers: &str, body: &[u8]) -> Option<Vec<u8>> {
    if !headers.starts_with(&format!("PATCH /api{} ", api("/me/profile")))
        || serde_json::from_slice::<Value>(body)
            .ok()?
            .get("email")
            .is_none()
    {
        return None;
    }
    if state
        .fault
        .compare_exchange(
            LOSE_PROFILE_EMAIL,
            PROFILE_EMAIL_LINKS_SENT,
            Ordering::SeqCst,
            Ordering::SeqCst,
        )
        .is_ok()
    {
        return Some(Vec::new());
    }
    let (status, reply) = match state.fault.load(Ordering::SeqCst) {
        PROFILE_EMAIL_LINKS_SENT => (
            "200 OK",
            json!({"outcome": "done", "name": "Sam", "email": "maya@example.com",
                "email_change": {"new_address": "sam@example.com", "confirmed": [],
                    "links_sent": ["maya@example.com", "sam@example.com"]}}),
        ),
        PROFILE_EMAIL_BROWSER_ONLY => (
            "403 Forbidden",
            json!({"code": "caller.browser_only", "status": 403, "exit_code": 1,
                "detail": "This runs only in a browser signed in to lorebay.example.com."}),
        ),
        PROFILE_EMAIL_INVALID => (
            "422 Unprocessable Entity",
            json!({"code": "validation.failed", "status": 422, "exit_code": 2,
                "detail": "Enter an email address such as maya@example.com.",
                "errors": [{"field": "email",
                    "detail": "Enter an email address such as maya@example.com."}]}),
        ),
        _ => return None,
    };
    let reply = reply.to_string();
    Some(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).into_bytes())
}

async fn record_request(state: &ProxyState, headers: &str, body: &[u8], response: &[u8]) {
    let record_get = state.record_space_gets.load(Ordering::SeqCst)
        && headers.starts_with(&format!("GET /api{}", api("/namespaces/team/spaces")));
    if record_get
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
        "not a link".to_owned(),
        ".".to_owned(),
    ] {
        assert_usage(&proxy.server.run(&["open", &link, "--json"]).await);
    }
    let mut answers = Vec::new();
    for (link, exit, code) in [
        (format!("{base}/goals/G-1"), 4, "not_found.generic"),
        (
            format!("{base}/files/F-1?compare=1..2"),
            7,
            "server.feature_unsupported",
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

#[tokio::test]
async fn retry_key_stays_with_its_kept_space() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let first = create(&proxy.server, "First").await;
    let second = create(&proxy.server, "Second").await;
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--role",
        "viewer",
        "--json",
    ];
    assert_success(&proxy.server.run(&["space", "use", &first]).await);
    proxy.fault.store(WRITE_UNAVAILABLE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&add).await.status.code(), Some(8));

    assert_success(&proxy.server.run(&["space", "use", &second]).await);
    assert_success(&proxy.server.run(&add).await);
    assert_eq!(pending_writes(&proxy).len(), 1);
    assert_success(&proxy.server.run(&["space", "use", &first]).await);
    assert_success(&proxy.server.run(&add).await);
    assert!(pending_writes(&proxy).is_empty());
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

#[tokio::test]
async fn person_list_prints_count_on_non_last_part_only() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.server.seed_cli_sign_in(SECOND_USERNAME).await;
    proxy.fault.store(PERSON_PAGE_ONE, Ordering::SeqCst);
    let human = proxy.server.run(&["person", "list"]).await;
    assert_success(&human);
    assert!(String::from_utf8_lossy(&human.stdout).ends_with("\n1 of 2 shown.\n"));
    let next = String::from_utf8_lossy(&human.stderr).trim().to_owned();
    assert!(next.starts_with("Next page: lorebay person list --namespace 'team' --after '"));
    let json_out = proxy.server.run(&["person", "list", "--json"]).await;
    assert_success(&json_out);
    assert!(json_out.stderr.is_empty() && next_command(&json_out).is_some());
    assert!(!String::from_utf8_lossy(&json_out.stdout).contains("shown."));
    let last = run_list_hint(&proxy.server, &next).await;
    assert_success(&last);
    assert!(last.stderr.is_empty() && !String::from_utf8_lossy(&last.stdout).contains("shown."));
}

#[tokio::test]
async fn agent_list_omits_count_when_fallback_total_request_fails() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    for name in ["Alpha", "Beta", "Gamma"] {
        proxy.server.agent(name).await;
    }
    for fault in [AGENT_MISSING_TOTAL, AGENT_IMPOSSIBLE_TOTAL] {
        proxy.calls.store(0, Ordering::SeqCst);
        proxy.fault.store(fault, Ordering::SeqCst);
        let out = proxy.server.run(&["agent", "list"]).await;
        assert_success(&out);
        assert_eq!(proxy.calls.load(Ordering::SeqCst), 1);
        assert!(String::from_utf8_lossy(&out.stdout).contains("Alpha"));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("shown."));
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("Next page: "));
    }
    proxy.fault.store(AGENT_PAGE_ONE, Ordering::SeqCst);
    let page1 = proxy.server.run(&["agent", "list"]).await;
    assert_success(&page1);
    let next1 = String::from_utf8_lossy(&page1.stderr).trim().to_owned();
    let page2 = run_list_hint(&proxy.server, &next1).await;
    assert_success(&page2);
    assert!(String::from_utf8_lossy(&page2.stdout).ends_with("\n1 of 3 shown.\n"));
    let page2_json = run_list_hint(&proxy.server, &format!("{next1} --json")).await;
    assert_success(&page2_json);
    assert!(page2_json.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&page2_json.stdout).contains("shown."));
    proxy.fault.store(AGENT_FAIL_FALLBACK, Ordering::SeqCst);
    let failed = run_list_hint(&proxy.server, &next1).await;
    assert_success(&failed);
    assert_eq!(proxy.fault.load(Ordering::SeqCst), 0);
    let stdout = String::from_utf8_lossy(&failed.stdout);
    assert!(stdout.contains("Beta") && !stdout.contains("shown."));
    assert!(String::from_utf8_lossy(&failed.stderr).starts_with("Next page: "));
}

use crate::helpers::done_body;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use httpdate::fmt_http_date;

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
    agents_path, api, ask_approval_request, ask_request, assert_success, assert_usage, body,
    create, create_person_request, create_task, knowledge_json, list_items, next_command, oauth,
    output_args, path_commands, person_request_json, promote_admin, run_list_hint,
    show_person_request, update_task,
};

#[tokio::test]
async fn audit_csv_rejects_invalid_counts_and_incomplete_body() {
    let proxy = Proxy::configured(json!({"audit": true})).await;
    proxy.login().await;
    promote_admin(&proxy.server, &proxy.server.username).await;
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
async fn space_create_repeats_json_body_when_sign_in_refreshes_after_unauthorized() {
    let mut proxy =
        Proxy::configured(json!({"identity": {"access_token_lifetime_seconds": 2}})).await;
    proxy.login().await;
    proxy.server.set_access_lifetime(900).await;
    let mut saved = proxy.server.credentials();
    let previous_refresh = saved["refresh_token"].clone();
    saved["expires_at"] = json!(u64::MAX);
    let access = saved["access_token"].as_str().unwrap();
    let (claims, signature) = access.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    saved["access_token"] = json!(format!("{claims}.{first}{}", &signature[1..]));
    proxy.server.save_credentials(&saved);
    let output = proxy
        .server
        .run(&["space", "create", "Retry team", "--json"])
        .await;
    assert_success(&output);
    let expected = done_body(&output);
    assert!(expected["id"].as_str().is_some());
    assert_eq!(expected["slug"], "retry-team");
    assert_eq!(expected["name"], "Retry team");
    assert!(expected["about"].is_null());
    assert_eq!(expected["role"], "owner");
    assert_eq!(expected["caller_person"], proxy.server.username);
    assert_retried_write(&proxy).await;
    assert_eq!(proxy.refreshes.load(Ordering::SeqCst), 1);
    assert!(proxy.server.credentials()["refresh_token"] != previous_refresh);
    let shown = proxy
        .server
        .run(&["space", "show", "retry-team", "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown), expected);
    assert_space_write_keys(&proxy).await;
    assert_retryable_write_key(&proxy).await;
    assert_knowledge_write_keys(&proxy).await;
    assert_content_write_keys(&proxy).await;
    assert_knowledge_change_retries(&proxy).await;
}

#[tokio::test]
async fn space_create_retries_in_progress_write_until_deadline() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    for (fault, seconds, name) in [
        (WRITE_IN_PROGRESS_ZERO, 1, "Zero retry"),
        (WRITE_IN_PROGRESS, 5, "Explicit retry"),
        (WRITE_IN_PROGRESS_DEFAULT, 1, "Default retry"),
        (WRITE_IN_PROGRESS_DEADLINE, 60, "Deadline retry"),
    ] {
        proxy.requests.lock().await.clear();
        proxy.fault.store(fault, Ordering::SeqCst);
        let started = Instant::now();
        let output = timeout(
            Duration::from_secs(70),
            proxy
                .server
                .cli(&["space", "create", name, "--json"])
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(started.elapsed() >= Duration::from_secs(seconds));
        assert!(started.elapsed() < Duration::from_secs(65));
        let requests = proxy.requests.lock().await;
        if fault == WRITE_IN_PROGRESS_DEADLINE {
            assert_eq!(output.status.code(), Some(8));
            assert_eq!(requests.len(), 1);
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "idempotency.in_progress");
            assert_eq!(pending_writes(&proxy)[0]["key"], requests[0]["key"]);
        } else {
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
        assert!(!proxy.server.home().join(CREDENTIALS_FILE).exists());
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
        Proxy::configured(json!({"identity": {"device_request_lifetime_seconds": 3}})).await;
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
    let identity =
        json!({"device_poll_interval_seconds": 1, "device_request_lifetime_seconds": 25});
    let requests = approved_device_polls(identity, DEVICE_SLOW_DOWN, 2).await;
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
    let identity = json!({"device_poll_interval_seconds": 2});
    let requests = approved_device_polls(identity, DEVICE_DISCONNECT, 3).await;
    assert!(requests[0]["status"].is_null());
    assert_poll_order(&requests[1..], &[]);
    assert_minimum_spacing(&requests[..1], 2000);
    assert_minimum_spacing(&requests[1..2], 4000);
    assert_minimum_spacing(&requests[2..], 2000);
}

#[tokio::test]
async fn login_device_retries_when_server_returns_errors() {
    let identity =
        json!({"device_poll_interval_seconds": 1, "device_request_lifetime_seconds": 20});
    let requests = approved_device_polls(identity, DEVICE_UNAVAILABLE, 3).await;
    assert_poll_order(&requests, &[503, 500]);
    assert_minimum_spacing(&requests[1..2], 2000);
    assert_minimum_spacing(&requests[2..3], 4000);
    assert_minimum_spacing(&requests[3..], 1000);
}

#[tokio::test]
async fn login_device_restores_slower_pace_when_server_recovers() {
    let identity =
        json!({"device_poll_interval_seconds": 1, "device_request_lifetime_seconds": 45});
    let requests = approved_device_polls(identity, DEVICE_SLOW_DOWN_OUTAGE, 3).await;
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
    let identity = json!({"device_poll_interval_seconds": 1});
    let requests = approved_device_polls(identity, DEVICE_RATE_LIMIT, 3).await;
    assert_poll_order(&requests, &[429, 429]);
    assert_minimum_spacing(&requests[1..2], 2000);
    assert_minimum_spacing(&requests[2..], 1000);
}

#[tokio::test]
async fn login_device_waits_until_date_when_rate_limited() {
    let identity = json!({"device_poll_interval_seconds": 1});
    let requests = approved_device_polls(identity, DEVICE_RATE_LIMIT_DATE, 3).await;
    assert_poll_order(&requests, &[429, 429]);
    assert_minimum_spacing(&requests[1..2], 2000);
    assert_minimum_spacing(&requests[2..], 1000);
}

#[tokio::test]
async fn login_device_stops_at_expiry_when_token_request_does_not_return() {
    let proxy = Proxy::configured(json!({"identity": {"device_poll_interval_seconds": 1,
        "device_request_lifetime_seconds": 3}}))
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
const WRITE_IN_PROGRESS_DEADLINE: u8 = 36;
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
const LOSE_KNOWLEDGE_WRITE: u8 = 49;
const RULE_PAGE_ONE: u8 = 50;
const WRITE_WAITING: u8 = 51;
const WRITE_PARTLY_DONE: u8 = 52;
const WRITE_REFUSED: u8 = 53;
const STALE_REQUEST_READ: u8 = 54;
const LOSE_REQUEST_WRITE: u8 = 55;
const LOSE_MEMBER_REMOVE: u8 = 56;
const POOL_TIMEOUT_DELAY: Duration = Duration::from_secs(11);
const HTTP_DEADLINE: Duration = Duration::from_secs(8);

const KNOWLEDGE_WRITES: &[(&str, &str, &str)] = &[
    (
        "knowledge write keys.md --space retry-team --summary Keys --content Original",
        "POST",
        "knowledge",
    ),
    (
        "knowledge edit K-1 --space retry-team --version 1 --content Changed",
        "PATCH",
        "knowledge/K-1",
    ),
    (
        "knowledge restore K-1 --space retry-team --version 1",
        "POST",
        "knowledge/$K-1/restore",
    ),
    (
        "request change K-1 --space retry-team --version 1 --content Proposed",
        "POST",
        "knowledge/propose",
    ),
    (
        "request delete K-1 --space retry-team --version 1",
        "POST",
        "knowledge/propose",
    ),
    (
        "request create proposal.md --space retry-team --summary Proposal --content Draft",
        "POST",
        "knowledge/propose",
    ),
    (
        "request revise R-3 --proposal-id $R-3 --space retry-team --content Revised",
        "POST",
        "requests/R-3/revisions",
    ),
    (
        "knowledge approve $R-3 --space retry-team --hash $hash-R-3",
        "POST",
        "knowledge/proposals/$R-3/approve",
    ),
    (
        "knowledge decline $R-1 --space retry-team --hash $hash-R-1 --text Withdrawn",
        "POST",
        "knowledge/proposals/$R-1/decline",
    ),
    (
        "knowledge decline $R-2 --space retry-team --hash $hash-R-2 --text Withdrawn",
        "POST",
        "knowledge/proposals/$R-2/decline",
    ),
    (
        "knowledge remove K-1 --space retry-team --version 3 --yes",
        "DELETE",
        "knowledge/K-1?version=3",
    ),
];

pub(super) struct Proxy {
    pub(super) server: Server,
    url: String,
    pub(super) fault: Arc<AtomicU8>,
    pub(super) calls: Arc<AtomicUsize>,
    refreshes: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Value>>>,
    task: JoinHandle<()>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ProxyState {
    upstream: String,
    fault: Arc<AtomicU8>,
    calls: Arc<AtomicUsize>,
    refreshes: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Value>>>,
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
    async fn configured(mut settings: Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        settings["bases"]["web"] = json!(url);
        let server = Server::configured(settings).await;
        let fault = Arc::new(AtomicU8::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let refreshes = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let state = ProxyState::builder()
            .upstream(server.url.clone())
            .fault(fault.clone())
            .calls(calls.clone())
            .refreshes(refreshes.clone())
            .requests(requests.clone())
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
            task,
        }
    }

    #[expect(
        clippy::unwrap_used,
        reason = "The scenario requires its CLI process to start."
    )]
    async fn device_login(&self) -> DeviceSigningIn {
        let child = self
            .server
            .cli(&["login", "--server", &self.url, "--device", "--json"])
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
        let login = self.device_login().await;
        self.server.decide_device(&login, "confirm").await;
        assert_success(&login.finish().await);
        self.requests.lock().await.clear();
    }
}

async fn approved_device_polls(identity: Value, fault: u8, polls: usize) -> Vec<Value> {
    let proxy = Proxy::configured(json!({ "identity": identity })).await;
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
    {
        record_request(&state.requests, &headers, &body, &response).await;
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
    record_request(&state.requests, &headers, &body, &response).await;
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
    (headers.starts_with("DELETE ")
        && headers.contains("/members/")
        && headers.contains("idempotency-key:")
        && take_fault(&state.fault, LOSE_MEMBER_REMOVE))
        || headers.starts_with("POST ")
            && [
                ("/knowledge/", LOSE_KNOWLEDGE_WRITE),
                ("/requests/", LOSE_REQUEST_WRITE),
            ]
            .into_iter()
            .any(|(path, fault)| headers.contains(path) && take_fault(&state.fault, fault))
}

fn limited_rule_request(request: Vec<u8>, headers: &str, fault: u8) -> Vec<u8> {
    if fault != RULE_PAGE_ONE
        || !headers.starts_with("GET ")
        || !headers.contains("/knowledge/rules")
    {
        return request;
    }
    let separator = if headers
        .lines()
        .next()
        .is_some_and(|line| line.contains('?'))
    {
        "&"
    } else {
        "?"
    };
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

fn request_fault_response(state: &ProxyState, headers: &str, refresh: bool) -> Option<Vec<u8>> {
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
            WRITE_IN_PROGRESS_DEADLINE,
            WRITE_IN_PROGRESS_AGAIN,
            WRITE_IN_PROGRESS_ZERO,
        ]
        .contains(&fault)
    {
        if fault == WRITE_IN_PROGRESS {
            state.fault.store(WRITE_UNAUTHORIZED, Ordering::SeqCst);
        } else if fault == WRITE_IN_PROGRESS_AGAIN {
            state.fault.store(WRITE_DELAY_BODY, Ordering::SeqCst);
        } else if fault != WRITE_IN_PROGRESS_DEADLINE {
            take_fault(&state.fault, fault);
        }
        let retry = match fault {
            WRITE_IN_PROGRESS | WRITE_IN_PROGRESS_AGAIN => "Retry-After: 2\r\n",
            WRITE_IN_PROGRESS_DEADLINE => "Retry-After: 120\r\n",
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
    if headers.starts_with(&format!("GET /api{}", agents_path("team")))
        && take_fault(&state.fault, DELAYED_POOL_TIMEOUT)
    {
        let body = json!({"type": "about:blank", "code": "server.timeout",
            "title": "Server busy", "status": 503, "detail":"The server is busy.", "exit_code":8, "errors": []})
        .to_string();
        return Ok(format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/problem+json\r\nRetry-After: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    if headers.starts_with(&format!("GET /api{}", agents_path("team")))
        && take_fault(&state.fault, CONTROL_CHARACTERS)
    {
        let body = control_character_error().to_string();
        return Ok(format!("HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    if headers.starts_with(&format!("GET /api{}", agents_path("team")))
        && take_fault(&state.fault, REDIRECT_CALL)
    {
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
    let start = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap_or(response.len());
    let mut metadata: Value =
        serde_json::from_slice(&response[start.saturating_add(4).min(response.len())..])?;
    metadata[field] = json!(format!("http://127.0.0.1:1{}", oauth("/device")));
    let body = metadata.to_string();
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

fn discovery_response(state: &ProxyState, response: Vec<u8>) -> io::Result<Vec<u8>> {
    let missing = if take_fault(&state.fault, NO_CLI_SIGN_IN) {
        Some("cli_sign_in")
    } else if take_fault(&state.fault, NO_OAUTH) {
        Some("oauth")
    } else {
        None
    };
    if let Some(missing) = missing {
        let start = response
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        let mut discovery: Value = serde_json::from_slice(&response[start + 4..])?;
        discovery["surfaces"]
            .as_array_mut()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?
            .retain(|surface| surface != missing);
        let body = discovery.to_string();
        return Ok(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes());
    }
    Ok(response)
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

async fn record_request(requests: &Mutex<Vec<Value>>, headers: &str, body: &[u8], response: &[u8]) {
    if headers.starts_with(&format!("POST /api{}/", agents_path("team")))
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
        requests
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
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);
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
    for (link, host) in [
        (
            format!("https://other.example/team/{space}/tasks/T-1"),
            "other.example",
        ),
        (
            "other.example:8443/r/7hq2xk4p".to_owned(),
            "other.example:8443",
        ),
    ] {
        let refused = proxy.server.run(&["open", &link, "--json"]).await;
        assert_eq!(refused.status.code(), Some(3));
        assert!(refused.stdout.is_empty());
        let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(error["code"], "cli.login_required");
        assert_eq!(
            error["detail"],
            format!(
                "This link is for {host}, and this CLI is signed in to {signed_in}. Run lorebay login --server {host} first."
            )
        );
    }
    assert_local_link_answers(proxy, space).await;
}

#[expect(clippy::unwrap_used, reason = "The scenario reads the refusals' JSON.")]
async fn assert_local_link_answers(proxy: &Proxy, space: &str) {
    let base = format!("{}/team/{space}", proxy.url);
    for link in [
        format!("{base}/tasks/T-1#x"),
        "not a link".to_owned(),
        ".".to_owned(),
    ] {
        assert_usage(&proxy.server.run(&["open", &link, "--json"]).await);
    }
    for (link, exit, code) in [
        (format!("{base}/goals/G-1"), 7, "server.feature_unsupported"),
        (
            format!("{base}/files/F-1?v=2"),
            7,
            "server.feature_unsupported",
        ),
        (
            format!("{}/g/3vb8yt6c", proxy.url),
            7,
            "server.feature_unsupported",
        ),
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
        assert_eq!(refused.status.code(), Some(exit), "{link}");
        let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(error["code"], code);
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
    assert_usage(
        &proxy
            .server
            .run(&[
                "task",
                "show",
                &format!("another/{space}#T-1"),
                "--space",
                space,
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
    saved["sign_ins"].as_array_mut().unwrap().push(other);
    fs::write(&path, saved.to_string()).unwrap();
    let calls = proxy.calls.load(Ordering::SeqCst);
    let ambiguous = proxy.server.run(&["space", "list", "--json"]).await;
    assert_usage(&ambiguous);
    let detail = String::from_utf8(ambiguous.stderr).unwrap();
    assert!(detail.contains("team") && detail.contains("another"));
    let full = format!("team/{space}#T-1");
    assert_usage(
        &proxy
            .server
            .run(&["task", "show", &full, "--space", space, "--json"])
            .await,
    );
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);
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
            &qualified,
            "--namespace",
            "another",
            "--json",
        ],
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
    reason = "The scenario validates captured requests and persisted keys."
)]
async fn assert_retried_write(proxy: &Proxy) {
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert_eq!(
            serde_json::from_str::<Value>(request["body"].as_str().unwrap()).unwrap(),
            json!({"name": "Retry team"})
        );
        assert_eq!(request["content_type"], "application/json");
    }
    assert_eq!(requests[0]["key"], requests[1]["key"]);
    assert_eq!(
        uuid::Uuid::parse_str(requests[0]["key"].as_str().unwrap())
            .unwrap()
            .get_version_num(),
        7
    );
    assert!(pending_writes(proxy).is_empty());
    assert_eq!(requests[0]["status"], 401);
    assert_eq!(requests[1]["status"], 201);
    drop(requests);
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
    ] {
        assert_usage(&proxy.server.run(&output_args("json", &args)).await);
    }
    for args in [
        vec!["space", "list"],
        vec!["person", "list"],
        vec!["member", "list", "--space", space],
        vec!["task", "show", full],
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
    ] {
        let output = proxy
            .server
            .run(&[group, verb, key, "--space", space, "--json"])
            .await;
        assert_eq!(output.status.code(), Some(7));
        let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(problem["code"], "server.feature_unsupported");
    }
    let help = proxy.server.run(&["--help"]).await;
    assert_success(&help);
    assert!(help.stderr.is_empty());
    let text = String::from_utf8_lossy(&help.stdout);
    for description in [
        "Read and change a space's Knowledge",
        "Submit, read and decide Knowledge requests",
        "Download task files",
        "Manage your spaces",
        "Manage a space's members",
        "Read and manage a space's tasks",
        "Find people to add to a space",
    ] {
        assert!(!text.contains(description), "{text}");
    }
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
        vec![
            "task",
            "cancel",
            "team/retry-team#T-1",
            "--reason",
            "Stopped",
        ],
    ];
    let agent = proxy.server.agent("Cancel source").await;
    create_task(&proxy.server, "retry-team", &agent, "Cancelable work").await;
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
    reason = "The scenario compares the retained key with real retry and refusal headers."
)]
async fn assert_retryable_write_key(proxy: &Proxy) {
    let arguments = ["space", "create", "Retryable", "--json"];
    proxy.fault.store(WRITE_UNAVAILABLE, Ordering::SeqCst);
    let unavailable = proxy.server.run(&arguments).await;
    assert_eq!(unavailable.status.code(), Some(8));
    let pending = proxy.server.credentials()["pending"][0]["key"].clone();
    assert_eq!(pending_writes(proxy).len(), 1);
    assert_success(&proxy.server.run(&arguments).await);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests[requests.len() - 2]["status"], 503);
    assert_eq!(requests[requests.len() - 2]["key"], pending);
    assert_eq!(requests[requests.len() - 1]["key"], pending);
    assert_eq!(
        requests[requests.len() - 2]["body"],
        requests[requests.len() - 1]["body"]
    );
    drop(requests);
    assert!(pending_writes(proxy).is_empty());
    let refused = proxy.server.run(&["space", "create", "", "--json"]).await;
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&refused.stderr).unwrap()["code"],
        "validation.failed"
    );
    assert!(pending_writes(proxy).is_empty());
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario reads real CLI responses and retry captures."
)]
async fn assert_knowledge_change_retries(proxy: &Proxy) {
    let command =
        "knowledge write resume.md --space retry-team --summary Before --content Original --json";
    let created = proxy
        .server
        .run(&command.split_whitespace().collect::<Vec<_>>())
        .await;
    assert_success(&created);
    let entry = body(&created)["key"].as_str().unwrap().to_owned();
    let edit =
        format!("knowledge edit {entry} --space retry-team --version 1 --summary After --json");
    let edit: Vec<_> = edit.split_whitespace().collect();
    proxy.requests.lock().await.clear();
    proxy.fault.store(WRITE_UNAVAILABLE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&edit).await.status.code(), Some(8));
    let changed = proxy.server.run(&edit).await;
    assert_success(&changed);
    assert_eq!(body(&changed)["version"], 2);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["body"], requests[1]["body"]);
    assert_eq!(requests[0]["key"], requests[1]["key"]);
    drop(requests);
    for (command, version) in [
        (
            "knowledge move resume.md --space retry-team --to resumed.md --json".to_owned(),
            3,
        ),
        (
            format!("knowledge restore {entry} --space retry-team --version 1 --json"),
            4,
        ),
    ] {
        assert_versioned_knowledge_retry(
            proxy,
            &command.split_whitespace().collect::<Vec<_>>(),
            &entry,
            version,
        )
        .await;
    }
    assert_request_change_retries(proxy).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario compares observed requests and retained versions."
)]
async fn assert_versioned_knowledge_retry(
    proxy: &Proxy,
    arguments: &[&str],
    entry: &str,
    version: u64,
) {
    let command = format!("knowledge show {entry} --space retry-team --json");
    let read: Vec<_> = command.split_whitespace().collect();
    let before = proxy.server.run(&read).await;
    assert_success(&before);
    proxy.fault.store(STALE_KNOWLEDGE_READ, Ordering::SeqCst);
    let stale = proxy.server.run(arguments).await;
    assert_eq!(stale.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&stale.stderr).unwrap()["code"],
        "knowledge.version_changed"
    );
    assert!(pending_writes(proxy).is_empty());
    let unchanged = proxy.server.run(&read).await;
    assert_success(&unchanged);
    assert_eq!(body(&before), body(&unchanged));
    proxy.requests.lock().await.clear();
    let calls = proxy.calls.load(Ordering::SeqCst);
    proxy.fault.store(LOSE_KNOWLEDGE_WRITE, Ordering::SeqCst);
    assert_eq!(proxy.server.run(arguments).await.status.code(), Some(8));
    let first = pending_writes(proxy)[0].clone();
    let retried = proxy.server.run(arguments).await;
    assert_success(&retried);
    assert!(retried.stderr.is_empty());
    assert_eq!(body(&retried)["id"], first["write_target"]["id"]);
    assert_eq!(body(&retried)["key"], entry);
    assert_eq!(body(&retried)["version"], version);
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls + 3);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["status"], 200);
    assert_eq!(requests[1]["status"], 200);
    assert_eq!(requests[0]["key"], first["key"]);
    assert_eq!(requests[1]["key"], first["key"]);
    assert_eq!(requests[0]["body"], requests[1]["body"]);
    assert_eq!(requests[0]["path"], requests[1]["path"]);
    assert!(
        requests[0]["path"]
            .as_str()
            .unwrap()
            .contains(first["write_target"]["id"].as_str().unwrap())
    );
    drop(requests);
    assert!(pending_writes(proxy).is_empty());
    let current = proxy.server.run(&read).await;
    assert_success(&current);
    assert_eq!(done_body(&retried), body(&current));
    let command = format!("knowledge history {entry} --space retry-team --json");
    let history = proxy
        .server
        .run(&command.split_whitespace().collect::<Vec<_>>())
        .await;
    assert_success(&history);
    assert_eq!(list_items(&history).len() as u64, version);
    assert_eq!(list_items(&history)[0]["version"], version);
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

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates running Internal OpenAPI and wire routes."
)]
async fn assert_knowledge_write_keys(proxy: &Proxy) {
    let response = proxy
        .server
        .client
        .get(format!("{}/openapi.json", proxy.server.internal_url))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    let schema: Value = response.json().await.unwrap();
    for (method, path) in [
        ("post", "knowledge"),
        ("post", "knowledge/propose"),
        ("get", "requests"),
        ("post", "requests/{request}/revisions"),
        ("post", "knowledge/proposals/{proposal}/approve"),
        ("post", "knowledge/proposals/{proposal}/decline"),
        ("post", "knowledge/{entry}/restore"),
        ("get", "files/{file}/content"),
    ] {
        assert!(
            schema["paths"][format!("/v1/namespaces/{{namespace}}/spaces/{{space}}/{path}")]
                [method]
                .is_object()
        );
    }
    assert_proposal_write_keys(proxy).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario follows the actual proposal IDs returned by each writer"
)]
async fn assert_proposal_write_keys(proxy: &Proxy) {
    let mut proposals: BTreeMap<String, String> = BTreeMap::new();
    for (arguments, method, path) in KNOWLEDGE_WRITES {
        let mut arguments = arguments.to_string();
        let mut path = path.to_string();
        for (parent, child) in &proposals {
            arguments = arguments.replace(&format!("${parent}"), child);
            path = path.replace(&format!("${parent}"), child);
        }
        let arguments: Vec<_> = arguments.split_whitespace().collect();
        let result = assert_writer_key(proxy, &arguments, method, &path).await;
        let result = result.pointer("/requests/0").unwrap_or(&result);
        if let (Some(key), Some(id)) = (
            result["key"].as_str().filter(|key| key.starts_with("K-")),
            result["id"].as_str(),
        ) {
            proposals.insert(key.to_owned(), id.to_owned());
        }
        if let Some(hash) = result["proposals"][0]["hash"].as_str() {
            proposals.insert(
                format!("hash-{}", result["key"].as_str().unwrap()),
                hash.to_owned(),
            );
        }
        if let Some(ids) = result["proposal_ids"].as_array() {
            assert_eq!(ids.len(), 1);
            proposals.insert(
                result["key"].as_str().unwrap().to_owned(),
                ids[0].as_str().unwrap().to_owned(),
            );
        }
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates captured headers from each writer."
)]
async fn assert_writer_key(proxy: &Proxy, arguments: &[&str], method: &str, path: &str) -> Value {
    let before = proxy.requests.lock().await.len();
    let output = proxy.server.run(&output_args("json", arguments)).await;
    assert_success(&output);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), before + 1);
    assert_eq!(
        requests[before]["path"],
        format!(
            "{method} /api{}/retry-team/{path} HTTP/1.1",
            api("/namespaces/team/spaces")
        )
    );
    assert_eq!(
        uuid::Uuid::parse_str(requests[before]["key"].as_str().unwrap())
            .unwrap()
            .get_version_num(),
        7
    );
    assert!(pending_writes(proxy).is_empty());
    body(&output)
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario compares retained content digests and retry captures."
)]
async fn assert_content_write_keys(proxy: &Proxy) {
    let file = proxy.server.directory.path().join("write-input.md");
    for (group, name) in [("knowledge", "file-key.md"), ("request", "proposal-key.md")] {
        let arguments = [
            group,
            if group == "knowledge" {
                "write"
            } else {
                "create"
            },
            name,
            "--space",
            "retry-team",
            "--summary",
            "File identity",
            "--content-file",
            file.to_str().unwrap(),
            "--json",
        ];
        fs::write(&file, b"First bytes").unwrap();
        let before = proxy.requests.lock().await.len();
        for _ in 0..2 {
            proxy.fault.store(WRITE_UNAVAILABLE, Ordering::SeqCst);
            assert_eq!(proxy.server.run(&arguments).await.status.code(), Some(8));
        }
        let first = pending_writes(proxy)[0].clone();
        fs::write(&file, b"Changed bytes").unwrap();
        proxy.fault.store(WRITE_UNAVAILABLE, Ordering::SeqCst);
        assert_eq!(proxy.server.run(&arguments).await.status.code(), Some(8));
        assert_eq!(pending_writes(proxy).len(), 2);
        let second = pending_writes(proxy)[1].clone();
        assert_ne!(first["input_digest"], second["input_digest"]);
        assert_ne!(first["key"], second["key"]);
        assert_success(&proxy.server.run(&arguments).await);
        let requests = proxy.requests.lock().await;
        assert_eq!(requests[before]["key"], requests[before + 1]["key"]);
        assert_eq!(requests[before]["body"], requests[before + 1]["body"]);
        assert_eq!(requests[before + 2]["key"], requests[before + 3]["key"]);
        assert_eq!(requests[before + 2]["body"], requests[before + 3]["body"]);
        drop(requests);
        fs::write(&file, b"First bytes").unwrap();
        let retry = proxy.server.run(&arguments).await;
        assert_eq!(retry.status.code(), Some(1));
        assert_eq!(
            serde_json::from_slice::<Value>(&retry.stderr).unwrap()["code"],
            "knowledge.path_taken"
        );
        assert!(pending_writes(proxy).is_empty());
        assert_content_refresh(proxy, group, &file).await;
    }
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

#[expect(
    clippy::unwrap_used,
    reason = "The scenario compares refreshed content writes."
)]
async fn assert_content_refresh(proxy: &Proxy, group: &str, file: &Path) {
    let mut sign_in = proxy.server.credentials();
    sign_in["access_token"] = json!("invalid");
    proxy.server.save_credentials(&sign_in);
    let name = format!("{group}-refreshed.md");
    let arguments = [
        group,
        if group == "knowledge" {
            "write"
        } else {
            "create"
        },
        &name,
        "--space",
        "retry-team",
        "--summary",
        "Refreshed",
        "--content-file",
        file.to_str().unwrap(),
        "--json",
    ];
    let before = proxy.requests.lock().await.len();
    assert_success(&proxy.server.run(&arguments).await);
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), before + 2);
    assert_eq!(requests[before]["status"], 401);
    assert_eq!(requests[before]["key"], requests[before + 1]["key"]);
    assert_eq!(requests[before]["body"], requests[before + 1]["body"]);
    assert!(pending_writes(proxy).is_empty());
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
    if !headers.starts_with(&format!("POST /api{} ", api("/namespaces/team/spaces"))) {
        return None;
    }
    let fault = state.fault.load(Ordering::SeqCst);
    if ![WRITE_WAITING, WRITE_PARTLY_DONE, WRITE_REFUSED].contains(&fault)
        || !take_fault(&state.fault, fault)
    {
        return None;
    }
    let (status, content_type) = match fault {
        WRITE_WAITING => ("202 Accepted", "application/json"),
        WRITE_PARTLY_DONE => ("200 OK", "application/json"),
        _ => ("409 Conflict", "application/problem+json"),
    };
    let body = write_outcome_body(fault).to_string();
    Some(format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes())
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario reads the proposal it just created."
)]
async fn assert_request_change_retries(proxy: &Proxy) {
    let server = &proxy.server;
    let space = "retry-team";
    let agent = server.agent("Release agent").await;
    let task = create_task(server, space, &agent, "Release").await;
    for (version, result) in [(None, "First"), (Some(1), "Second")] {
        update_task(
            server,
            &task,
            &agent,
            json!({"result":result,"result_version":version}),
        )
        .await;
    }
    for action in ["approve", "decline"] {
        let approval = ask_approval_request(server, space, &agent, Some(&task)).await;
        assert_request_decision_retry(proxy, &approval, action).await;
    }
    let question = ask_request(
        server,
        space,
        &agent,
        (
            "ask",
            json!({"question":"Which release?", "task_id":task["task_id"]}),
        ),
    )
    .await;
    assert_request_decision_retry(proxy, &question, "answer").await;
    let proposal =
        create_person_request(server, space, "retry-proposal.md", "Retry", "First").await;
    let key = proposal["key"].as_str().unwrap();
    let revised = person_request_json(
        server,
        &["revise", key, "--space", space, "--content", "Second"],
    )
    .await;
    assert_eq!(revised["proposals"][0]["revision"], 2);
    assert_request_decision_retry(proxy, &revised, "approve").await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario controls the response and retry captures."
)]
async fn assert_request_decision_retry(proxy: &Proxy, request: &Value, action: &str) {
    let space = "retry-team";
    let key = request["key"].as_str().unwrap();
    let mut arguments = vec!["request", action, key, "--space", space, "--json"];
    if action == "answer" {
        arguments.push("Stable release");
    }
    let proposal = request["kind"] == "proposal";
    let target_id = if proposal {
        &request["proposals"][0]["id"]
    } else {
        &request["id"]
    };
    let (expected_code, lost_fault) = if proposal {
        ("knowledge.proposal_changed", LOSE_KNOWLEDGE_WRITE)
    } else {
        ("request.version_changed", LOSE_REQUEST_WRITE)
    };
    proxy.fault.store(STALE_REQUEST_READ, Ordering::SeqCst);
    let stale = proxy.server.run(&arguments).await;
    assert_eq!(stale.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&stale.stderr).unwrap()["code"],
        expected_code
    );
    assert!(pending_writes(proxy).is_empty());
    assert_eq!(
        show_person_request(&proxy.server, space, key).await["status"],
        "pending"
    );
    proxy.requests.lock().await.clear();
    let calls = proxy.calls.load(Ordering::SeqCst);
    proxy.fault.store(lost_fault, Ordering::SeqCst);
    assert_eq!(proxy.server.run(&arguments).await.status.code(), Some(8));
    let pending = pending_writes(proxy)[0].clone();
    assert_eq!(pending["write_target"]["id"], *target_id);
    if proposal {
        assert_eq!(
            pending["write_target"]["hash"],
            request["proposals"][0]["hash"]
        );
        assert_eq!(pending["write_target"]["kind"], "proposal");
    } else {
        assert_eq!(pending["write_target"]["version"], 2);
    }
    let retried = proxy.server.run(&arguments).await;
    assert_success(&retried);
    assert_eq!(done_body(&retried)["status"], "resolved");
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls + 3);
    assert_request_retry_capture(proxy, (target_id, proposal), action, &pending).await;
    assert!(pending_writes(proxy).is_empty());
    assert_eq!(
        show_person_request(&proxy.server, space, key).await["status"],
        "resolved"
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario reads its captured HTTP requests."
)]
async fn assert_request_retry_capture(
    proxy: &Proxy,
    (target_id, proposal): (&Value, bool),
    action: &str,
    pending: &Value,
) {
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 2);
    for captured in requests.iter() {
        assert_eq!(captured["key"], pending["key"]);
        assert_eq!(captured["status"], 200);
        let suffix = if proposal {
            "knowledge/proposals"
        } else {
            "requests"
        };
        assert!(captured["path"].as_str().unwrap().ends_with(&format!(
            "/{suffix}/{}/{action} HTTP/1.1",
            target_id.as_str().unwrap()
        )));
        assert_eq!(
            serde_json::from_str::<Value>(captured["body"].as_str().unwrap()).unwrap(),
            if proposal {
                json!({"hash":pending["write_target"]["hash"]})
            } else if action == "answer" {
                json!({"text":"Stable release","version":2})
            } else {
                json!({"version":2})
            }
        );
    }
}

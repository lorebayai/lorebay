use std::fs;
use std::process::Output;
use std::str;
use std::sync::atomic::Ordering;

use chrono::{DateTime, SubsecRound, Utc};
use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    CREDENTIALS_FILE, Server, api, assert_json_error, assert_success, body, expected_device_name,
};
use crate::network::Proxy;

#[tokio::test]
async fn status_prints_server_and_sign_in() {
    let server = Server::start().await;
    server.login().await;
    let mut saved = server.credentials();
    assert_eq!(saved["device"], expected_device_name());
    let recent = saved["limits_fetched_at"]
        .as_u64()
        .unwrap()
        .saturating_sub(10);
    saved["limits_fetched_at"] = json!(recent);
    server.save_credentials(&saved);
    let file = fs::read(server.home().join(CREDENTIALS_FILE)).unwrap();
    let started = Utc::now().trunc_subsecs(3);
    let text = server.run(&["status"]).await;
    let json = server.run(&["status", "--json"]).await;
    let finished = Utc::now();
    assert_success(&text);
    assert_success(&json);
    assert_eq!(
        stdout(&text),
        signed_in_lines(&server, &expected_device_name())
    );
    let mut answer = body(&json);
    let used = answer["sign_in"]
        .as_object_mut()
        .unwrap()
        .remove("last_used_at")
        .unwrap();
    let used = used.as_str().unwrap();
    assert!(used.ends_with('Z'), "{used}");
    let used = DateTime::parse_from_rfc3339(used).unwrap();
    assert!(used >= started && used <= finished);
    assert_eq!(answer, signed_in_record(&server).await);
    assert!(text.stderr.is_empty() && json.stderr.is_empty());
    assert!(fs::read(server.home().join(CREDENTIALS_FILE)).unwrap() == file);
    assert_saved_device_name(&server, saved).await;
}

#[tokio::test]
async fn status_persists_stale_or_changed_limits_once() {
    let proxy = Proxy::start().await;
    proxy.login().await;

    let mut saved = proxy.server.credentials();
    saved["limits_fetched_at"] = json!(0);
    proxy.server.save_credentials(&saved);
    let calls = proxy.discovery_calls.load(Ordering::SeqCst);
    assert_success(&proxy.server.run(&["status", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 1);
    let refreshed = proxy.server.credentials();
    assert!(refreshed["limits_fetched_at"].as_u64().unwrap() > 0);

    let mut changed = refreshed;
    let recent = changed["limits_fetched_at"]
        .as_u64()
        .unwrap()
        .saturating_sub(10);
    let server_timeout = changed["limits"]["request_timeout"].clone();
    changed["limits"]["request_timeout"] = json!("45s");
    changed["limits_fetched_at"] = json!(recent);
    proxy.server.save_credentials(&changed);
    assert_success(&proxy.server.run(&["status", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 2);
    let updated = proxy.server.credentials();
    assert_eq!(updated["limits"]["request_timeout"], server_timeout);
    assert!(updated["limits_fetched_at"].as_u64().unwrap() > recent);

    assert_success(&proxy.server.run(&["status", "--json"]).await);
    assert_eq!(proxy.discovery_calls.load(Ordering::SeqCst), calls + 3);
}

#[tokio::test]
async fn status_exits_three_when_sign_in_ended() {
    let server = Server::signed_in().await;
    let saved = server.credentials();
    server
        .json(
            Method::DELETE,
            &api("/sign-in"),
            Value::Null,
            saved["access_token"].as_str(),
        )
        .await;
    let ended = server.run(&["status", "--json"]).await;
    assert_json_error(&ended, 3, "cli_sign_in.ended");
    let next = server.run(&["status"]).await;
    assert_success(&next);
    assert_eq!(stdout(&next), signed_out_lines(&server));
}

#[tokio::test]
async fn profile_show_is_hidden_and_exits_seven_when_profile_is_off() {
    let proxy = Proxy::configured(json!({"release": {"profile": false}})).await;
    proxy.login().await;
    let calls = proxy.calls.load(Ordering::SeqCst);
    let root = proxy.server.run(&["--help"]).await;
    assert_success(&root);
    assert!(!lists(&root, "profile"));
    assert!(lists(&root, "pin"));
    assert!(lists(&root, "person"));
    let group = proxy.server.run(&["profile", "--help"]).await;
    assert_success(&group);
    assert!(!lists(&group, "show"));
    assert!(!lists(&group, "change"));
    for args in [
        vec!["profile", "show", "--json"],
        vec!["profile", "change", "--name", "Test", "--json"],
    ] {
        let refused = proxy.server.run(&args).await;
        let error = assert_json_error(&refused, 7, "server.feature_unsupported");
        assert_eq!(
            error["detail"],
            "This Lorebay server doesn't support `profile`."
        );
    }
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);

    let tokens = proxy.server.agent("Harbor").await;
    let agent_id = find_agent_id(&proxy.server, "Harbor").await;
    let env = agent_shell(
        &proxy.server,
        Some(&tokens),
        (Some(&agent_id), None),
        "prof-off",
    )
    .await;
    let refused = run_shell(&proxy.server, &env, &["profile", "show", "--json"]).await;
    let error = assert_json_error(&refused, 7, "server.feature_unsupported");
    assert_eq!(
        error["detail"],
        "This Lorebay server doesn't support `profile`."
    );
}

#[tokio::test]
async fn profile_change_keeps_omitted_values() {
    let server = Server::start().await;
    server.login().await;
    let zone = server
        .run(&["profile", "change", "--time-zone", "America/New_York"])
        .await;
    assert_success(&zone);
    assert_eq!(
        stdout(&zone),
        format!(
            "Name: {}\nUsername: {}\nTime zone: America/New_York\n",
            server.username, server.username
        )
    );
    let named = server
        .run(&["profile", "change", "--name", "Sam Ortiz", "--json"])
        .await;
    assert_success(&named);
    let changed = body(&named);
    assert_eq!(changed["outcome"], "done");
    assert_eq!(changed["name"], "Sam Ortiz");
    assert_eq!(changed["username"], server.username);
    assert_eq!(changed["time_zone"], "America/New_York");
    let shown = server.run(&["profile", "show", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["name"], "Sam Ortiz");
    assert_eq!(body(&shown)["time_zone"], "America/New_York");
    let bad_human = server
        .run(&["profile", "change", "--time-zone", "Mars/Olympus"])
        .await;
    assert_eq!(bad_human.status.code(), Some(2));
    assert!(bad_human.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&bad_human.stderr),
        "Give an IANA time zone.\n"
    );
    let bad_json = server
        .run(&["profile", "change", "--time-zone", "Mars/Olympus", "--json"])
        .await;
    let error = assert_json_error(&bad_json, 2, "validation.failed");
    assert_eq!(error["detail"], "Give an IANA time zone.");
    let still = server.run(&["profile", "show", "--json"]).await;
    assert_success(&still);
    assert_eq!(body(&still)["time_zone"], "America/New_York");
}

#[tokio::test]
async fn profile_change_keeps_personal_sign_in_when_username_changes() {
    let mut server = Server::start().await;
    let personal = server.username.clone();
    server.login_in(&personal).await;
    server.enable_username_changes().await;
    let same = server
        .run(&["profile", "change", "--username", &personal])
        .await;
    assert_success(&same);
    let status = server.run(&["status", "--json"]).await;
    assert_success(&status);
    assert_eq!(body(&status)["sign_in"]["namespace"]["slug"], personal);

    let updated = format!("{personal}-new");
    let renamed = server
        .run(&["profile", "change", "--username", &updated])
        .await;
    assert_success(&renamed);
    assert!(stdout(&renamed).contains(&format!("Username: {updated}\n")));
    let status = server.run(&["status", "--json"]).await;
    assert_success(&status);
    assert_eq!(body(&status)["sign_in"]["namespace"]["slug"], updated);
    let shown = server.run(&["profile", "show", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["username"], updated);
}

async fn assert_saved_device_name(server: &Server, mut saved: Value) {
    saved["device"] = json!("other-laptop");
    server.save_credentials(&saved);
    assert_eq!(
        stdout(&server.run(&["status"]).await),
        signed_in_lines(server, "other-laptop")
    );
    saved.as_object_mut().unwrap().remove("device");
    server.save_credentials(&saved);
    assert_eq!(
        stdout(&server.run(&["status"]).await),
        signed_in_lines(server, &expected_device_name())
    );
}

fn host(server: &Server) -> &str {
    server.url.trim_start_matches("http://")
}

fn stdout(output: &Output) -> &str {
    str::from_utf8(&output.stdout).unwrap()
}

fn lists(help: &Output, command: &str) -> bool {
    stdout(help)
        .lines()
        .any(|line| line.split_whitespace().next() == Some(command))
}

fn signed_in_lines(server: &Server, device: &str) -> String {
    format!(
        "{} · self-hosted · extensions: none\nSigned in as {} in Team · CLI sign-in {device} · used now\n",
        host(server),
        server.username
    )
}

fn signed_out_lines(server: &Server) -> String {
    let host = host(server);
    let url = &server.url;
    format!(
        "{host} · self-hosted · extensions: none\nNot signed in to {host}. Run lorebay login --server {url}.\n"
    )
}

async fn signed_in_record(server: &Server) -> Value {
    let namespace = server
        .json(
            Method::GET,
            &api("/namespaces/team"),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    json!({
        "server": {"host": host(server), "edition": "self-hosted", "extensions": []},
        "sign_in": {"kind": "cli_sign_in",
            "person": {"id": namespace["person_id"], "name": server.username},
            "namespace": {"id": namespace["id"], "slug": "team", "name": "Team", "kind": "org"},
            "device": expected_device_name()},
    })
}

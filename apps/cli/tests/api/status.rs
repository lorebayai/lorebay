use std::fs;
use std::process::Output;
use std::str;
use std::sync::atomic::Ordering;

use chrono::{DateTime, SubsecRound, Utc};
use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, Server, api, assert_signed_out, assert_success, body,
    expected_device_name,
};
use crate::network::{CLOUD_EDITION, Proxy, SELF_HOSTED_EDITION};

#[tokio::test]
async fn status_prints_server_and_sign_in() {
    let server = Server::start().await;
    server.login().await;
    let saved = server.credentials();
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
    assert_no_tokens(&saved, &[&text, &json]);
    assert!(fs::read(server.home().join(CREDENTIALS_FILE)).unwrap() == file);
    assert_saved_device_name(&server, saved).await;
}

#[tokio::test]
async fn status_gives_login_step_when_signed_out() {
    let server = Server::start().await;
    let never = "Not signed in. Run lorebay login --server <server>.";
    let text = server.run(&["status"]).await;
    assert_success(&text);
    assert_eq!(stdout(&text), format!("{never}\n"));
    let json = server.run(&["status", "--json"]).await;
    assert_success(&json);
    assert_eq!(
        body(&json),
        json!({"server": null, "sign_in": null, "detail": never})
    );
    server.login().await;
    assert_success(&server.run(&["logout"]).await);
    let host = host(&server);
    let step = format!("Not signed in to {host}. Run lorebay login --server {host}.");
    let text = server.run(&["status"]).await;
    assert_success(&text);
    assert_eq!(stdout(&text), signed_out_lines(&server));
    let json = server.run(&["status", "--json"]).await;
    assert_success(&json);
    assert_eq!(
        body(&json),
        json!({"server": {"host": host, "edition": "self-hosted", "extensions": []},
            "sign_in": null, "detail": step})
    );
    assert_signed_out(&server);
}

#[tokio::test]
async fn status_exits_three_when_sign_in_ended() {
    let server = Server::start().await;
    server.login().await;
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
    assert_eq!(ended.status.code(), Some(3));
    assert!(ended.stdout.is_empty());
    let error: Value = serde_json::from_slice(&ended.stderr).unwrap();
    assert_eq!(error["code"], "cli_sign_in.ended");
    assert_no_tokens(&saved, &[&ended]);
    let next = server.run(&["status"]).await;
    assert_success(&next);
    assert_eq!(stdout(&next), signed_out_lines(&server));
}

#[tokio::test]
async fn edition_changes_only_status_line() {
    let proxy = Proxy::start().await;
    let mut seen = Vec::new();
    for (setting, edition) in [
        (SELF_HOSTED_EDITION, "self-hosted"),
        (CLOUD_EDITION, "cloud"),
    ] {
        proxy.fault.store(setting, Ordering::SeqCst);
        proxy.login().await;
        let help = proxy.server.run(&["--help"]).await;
        let agents = proxy.server.run(&["agent", "list"]).await;
        let text = proxy.server.run(&["status"]).await;
        let json = proxy.server.run(&["status", "--json"]).await;
        for output in [&help, &agents, &text, &json] {
            assert_success(output);
        }
        let web = proxy.server.credentials()["bases"]["web"].clone();
        let host = web.as_str().unwrap().trim_start_matches("http://");
        assert_eq!(
            stdout(&text).lines().next().unwrap(),
            format!("{host} · {edition} · extensions: new-orgs, billing")
        );
        assert_eq!(
            body(&json)["server"],
            json!({"host": host, "edition": edition, "extensions": ["new_orgs", "billing"]})
        );
        seen.push((help.stdout, agents.stdout));
    }
    assert_eq!(seen[0], seen[1]);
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
    let refused = proxy.server.run(&["profile", "show", "--json"]).await;
    assert_eq!(refused.status.code(), Some(7));
    let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(error["code"], "server.feature_unsupported");
    assert_eq!(
        error["detail"],
        "This Lorebay server doesn't support `profile`."
    );
    assert_eq!(proxy.calls.load(Ordering::SeqCst), calls);
}

#[tokio::test]
async fn profile_show_prints_profile() {
    let server = Server::start().await;
    server.login().await;
    let saved = server.credentials();
    let record = server
        .json(
            Method::GET,
            &api("/me/profile"),
            Value::Null,
            saved["access_token"].as_str(),
        )
        .await;
    let text = server.run(&["profile", "show"]).await;
    assert_success(&text);
    assert_eq!(
        stdout(&text),
        format!(
            "Name: {}\nUsername: {}\nTime zone: {}\n",
            record["name"].as_str().unwrap(),
            record["username"].as_str().unwrap(),
            record["time_zone"].as_str().unwrap()
        )
    );
    let json = server.run(&["profile", "show", "--json"]).await;
    assert_success(&json);
    assert!(record["email"].is_null());
    assert_eq!(body(&json), record);
    assert_no_tokens(&saved, &[&text, &json]);
}

#[tokio::test]
async fn logout_keeps_server_when_another_has_sign_in() {
    let first = Server::start().await;
    let second = Server::start().await;
    first.login().await;
    let login = DeviceSigningIn::start(
        first
            .cli(&["login", "--server", &second.url, "--no-browser", "--json"])
            .spawn()
            .unwrap(),
    )
    .await;
    second.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    assert_success(&first.run(&["logout"]).await);
    let agents = first.run(&["agent", "list", "--json"]).await;
    assert_eq!(agents.status.code(), Some(3));
    let error: Value = serde_json::from_slice(&agents.stderr).unwrap();
    assert_eq!(error["code"], "cli.login_required");
    let status = first.run(&["status"]).await;
    assert_success(&status);
    assert_eq!(stdout(&status), signed_out_lines(&second));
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
    format!(
        "{host} · self-hosted · extensions: none\nNot signed in to {host}. Run lorebay login --server {host}.\n"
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
            "namespace": {"id": namespace["id"], "slug": "team", "name": "Team"},
            "device": expected_device_name()},
    })
}

fn assert_no_tokens(saved: &Value, outputs: &[&Output]) {
    for output in outputs {
        for key in ["access_token", "refresh_token"] {
            let secret = saved[key].as_str().unwrap();
            assert!(!String::from_utf8_lossy(&output.stdout).contains(secret));
            assert!(!String::from_utf8_lossy(&output.stderr).contains(secret));
        }
    }
}

use std::fs;
use std::process::Output;
use std::str;
use std::sync::atomic::Ordering;

use chrono::{DateTime, SubsecRound, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::agent_shell::{pointer_for_token, run_shell};
use crate::helpers::{
    CREDENTIALS_FILE, FakeServer, api, assert_json_error, assert_success, body,
    expected_device_name,
};
use crate::network::Proxy;

#[tokio::test]
async fn status_prints_server_and_sign_in() {
    let fake = FakeServer::start().await;
    fake.mount_namespace_reads().await;
    let mut saved = fake.credentials();
    saved["device"] = json!(expected_device_name());
    let recent = saved["limits_fetched_at"]
        .as_u64()
        .unwrap()
        .saturating_sub(10);
    saved["limits_fetched_at"] = json!(recent);
    fake.save_credentials(&saved);
    let file = fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap();
    let started = Utc::now().trunc_subsecs(3);
    let text = fake.run(&["status"]).await;
    let json_out = fake.run(&["status", "--json"]).await;
    let finished = Utc::now();
    assert_success(&text);
    assert_success(&json_out);
    assert_eq!(
        stdout(&text),
        signed_in_lines(&fake, &expected_device_name())
    );
    let mut answer = body(&json_out);
    let used = answer["sign_in"]
        .as_object_mut()
        .unwrap()
        .remove("last_used_at")
        .unwrap();
    let used = used.as_str().unwrap();
    assert!(used.ends_with('Z'), "{used}");
    let used = DateTime::parse_from_rfc3339(used).unwrap();
    assert!(used >= started && used <= finished);
    assert_eq!(answer, signed_in_record(&fake));
    assert!(text.stderr.is_empty() && json_out.stderr.is_empty());
    assert_eq!(
        fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap(),
        file
    );
    assert_saved_device_name(&fake, saved).await;
}

#[tokio::test]
async fn status_persists_stale_or_changed_limits_once() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.server.mount_namespace_reads().await;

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
    let fake = FakeServer::start().await;
    fake.mount_json(
        "GET",
        &format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id))),
        401,
        json!({
            "code": "cli_sign_in.ended",
            "status": 401,
            "exit_code": 3,
            "detail": "This sign-in has ended.",
        }),
    )
    .await;
    let ended = fake.run(&["status", "--json"]).await;
    assert_json_error(&ended, 3, "cli_sign_in.ended");
    let next = fake.run(&["status"]).await;
    assert_success(&next);
    assert_eq!(stdout(&next), signed_out_lines(&fake));
}

#[tokio::test]
async fn profile_show_is_hidden_and_exits_seven_when_profile_is_off() {
    let proxy = Proxy::start().await;
    let mut discovery =
        proxy.discovery_for_proxy(&["web_api", "cli_sign_in", "oauth", "pins"], None);
    discovery["bases"]["api"] = json!(format!("{}/api", proxy.url));
    proxy.server.server.reset().await;
    proxy.server.mount_discovery(discovery).await;
    proxy.server.mount_metadata().await;
    proxy.login().await;
    let mut saved = proxy.server.credentials();
    saved["surfaces"] = json!(["web_api", "cli_sign_in", "oauth", "pins"]);
    proxy.server.save_credentials(&saved);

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

    let agent_id = Uuid::now_v7().to_string();
    let env = pointer_for_token(
        &proxy.server.home,
        &format!("{}/mcp/team/{}", proxy.url, proxy.server.namespace_id),
        "prof-off",
        &agent_id,
        "agent-tok",
    );
    let refused = run_shell(&proxy.server.home, &env, &["profile", "show", "--json"]).await;
    let error = assert_json_error(&refused, 7, "server.feature_unsupported");
    assert_eq!(
        error["detail"],
        "This Lorebay server doesn't support `profile`."
    );
}

#[tokio::test]
async fn status_prints_notice_for_agent_namespace_in_human_and_json_modes() {
    let fake = FakeServer::start().await;
    let agent_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let notice = "R-1's words were removed by the server's operator. Withdraw R-1 and ask again.";
    fake.mount_json(
        "GET",
        &format!("{ns_path}/session-start"),
        200,
        json!({
            "agent": {"id": agent_id, "name": "Harbor"},
            "sponsor": {"id": fake.person_id, "name": fake.username},
            "namespace": {"id": fake.namespace_id, "slug": "team", "name": "Team"},
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &ns_path,
        200,
        json!({
            "id": fake.namespace_id,
            "slug": "team",
            "name": "Team",
            "kind": "org",
            "person_id": fake.person_id,
            "notice": notice,
        }),
    )
    .await;
    let env = pointer_for_token(
        &fake.home,
        &format!("{}/mcp/team/{}", fake.url, fake.namespace_id),
        "status-notice",
        &agent_id,
        "agent-tok",
    );

    let human = run_shell(&fake.home, &env, &["status"]).await;
    assert_success(&human);
    let human_out = stdout(&human);
    assert_eq!(human_out.matches(notice).count(), 1, "{human_out}");

    let json_out = run_shell(&fake.home, &env, &["status", "--json"]).await;
    assert_success(&json_out);
    assert_eq!(body(&json_out)["notice"], notice);
}

#[tokio::test]
async fn profile_change_keeps_personal_sign_in_when_username_changes() {
    let fake = FakeServer::start().await;
    let personal = fake.username.clone();
    let personal_id = Uuid::now_v7().to_string();
    let mut saved = serde_json::from_slice::<Value>(
        &fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap(),
    )
    .unwrap();
    saved["sign_ins"][0]["namespace"] = json!(personal);
    saved["sign_ins"][0]["namespace_id"] = json!(personal_id);
    saved["current"]["namespace"] = json!(personal_id);
    fs::write(fake.home.home().join(CREDENTIALS_FILE), saved.to_string()).unwrap();

    let updated = format!("{personal}-new");
    fake.mount_json(
        "PATCH",
        &format!("/api{}", api("/me/profile")),
        200,
        json!({"outcome": "done", "name": personal, "username": updated, "time_zone": "UTC"}),
    )
    .await;
    for ns_ref in [updated.as_str(), personal_id.as_str()] {
        fake.mount_json(
            "GET",
            &format!("/api{}", api(&format!("/namespaces/{ns_ref}"))),
            200,
            json!({"id": personal_id, "slug": updated, "name": personal, "kind": "personal", "person_id": fake.person_id}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("/api{}", api(&format!("/namespaces/{ns_ref}/people"))),
            200,
            json!({"items": [{"id": fake.person_id, "username": updated, "name": personal}], "next_cursor": null}),
        )
        .await;
    }
    fake.mount_json(
        "GET",
        &format!("/api{}", api("/me/profile")),
        200,
        json!({"id": fake.person_id, "name": personal, "username": updated, "time_zone": "UTC"}),
    )
    .await;

    let renamed = fake
        .run(&["profile", "change", "--username", &updated])
        .await;
    assert_success(&renamed);
    assert!(stdout(&renamed).contains(&format!("Username: {updated}\n")));
    let status = fake.run(&["status", "--json"]).await;
    assert_success(&status);
    assert_eq!(body(&status)["sign_in"]["namespace"]["slug"], updated);
    let shown = fake.run(&["profile", "show", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["username"], updated);
}

async fn assert_saved_device_name(fake: &FakeServer, mut saved: Value) {
    saved["device"] = json!("other-laptop");
    fake.save_credentials(&saved);
    assert_eq!(
        stdout(&fake.run(&["status"]).await),
        signed_in_lines(fake, "other-laptop")
    );
    saved.as_object_mut().unwrap().remove("device");
    fake.save_credentials(&saved);
    assert_eq!(
        stdout(&fake.run(&["status"]).await),
        signed_in_lines(fake, &expected_device_name())
    );
}

fn host(fake: &FakeServer) -> &str {
    fake.url.trim_start_matches("http://")
}

fn stdout(output: &Output) -> &str {
    str::from_utf8(&output.stdout).unwrap()
}

fn lists(help: &Output, command: &str) -> bool {
    stdout(help)
        .lines()
        .any(|line| line.split_whitespace().next() == Some(command))
}

fn signed_in_lines(fake: &FakeServer, device: &str) -> String {
    format!(
        "{} · self-hosted · extensions: none\nSigned in as {} in Team · CLI sign-in {device} · used now\n",
        host(fake),
        fake.username
    )
}

fn signed_out_lines(fake: &FakeServer) -> String {
    let h = host(fake);
    let url = &fake.url;
    format!(
        "{h} · self-hosted · extensions: none\nNot signed in to {h}. Run lorebay login --server {url}.\n"
    )
}

fn signed_in_record(fake: &FakeServer) -> Value {
    json!({
        "server": {"host": host(fake), "edition": "self-hosted", "extensions": []},
        "sign_in": {
            "kind": "cli_sign_in",
            "person": {"id": fake.person_id, "name": fake.username},
            "namespace": {"id": fake.namespace_id, "slug": "team", "name": "Team", "kind": "org"},
            "device": expected_device_name(),
        },
    })
}

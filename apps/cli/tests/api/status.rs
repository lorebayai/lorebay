use std::fs;
use std::mem;
use std::process::Output;
use std::str;
use std::sync::atomic::Ordering;

use chrono::{DateTime, SubsecRound, Utc};
use reqwest::Method;
use serde_json::{Value, json};

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, Server, api, assert_json_error, assert_signed_out,
    assert_success, body, expected_device_name,
};
use crate::network::{
    CLOUD_EDITION, LOSE_PROFILE_EMAIL, LOSE_PROFILE_WRITE, PROFILE_EMAIL_BROWSER_ONLY,
    PROFILE_EMAIL_INVALID, Proxy, SELF_HOSTED_EDITION,
};

#[tokio::test]
async fn status_prints_server_and_sign_in() {
    let server = Server::start().await;
    server.login().await;
    let saved = server.credentials();
    assert_eq!(saved["device"], expected_device_name());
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
    server.seed_cli_sign_in(&server.username).await;
    assert_success(&server.run(&["logout"]).await);
    let host = host(&server);
    let step = format!(
        "Not signed in to {host}. Run lorebay login --server {}.",
        server.url
    );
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
async fn status_login_step_signs_in_to_http_server() {
    let server =
        Server::signed_in_with(json!({"sign_in": {"advanced": {"device": {"poll": "1s"}}}})).await;
    assert_success(&server.run(&["logout"]).await);
    let status = server.run(&["status"]).await;
    assert_success(&status);
    let (_, step) = stdout(&status).split_once("Run lorebay ").unwrap();
    let mut arguments: Vec<_> = step.trim_end().trim_end_matches('.').split(' ').collect();
    arguments.extend(["--no-browser", "--json"]);
    let login = DeviceSigningIn::start(server.cli(&arguments).spawn().unwrap()).await;
    server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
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
async fn profile_show_prints_profile() {
    let server = Server::signed_in().await;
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
async fn profile_change_sends_email_in_its_own_call() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.fault.store(LOSE_PROFILE_EMAIL, Ordering::SeqCst);
    let change = "profile change --name Sam --email sam@example.com";
    let args: Vec<_> = change.split(' ').collect();
    let lost = proxy.server.run(&args).await;
    assert_eq!(lost.status.code(), Some(8));
    assert!(lost.stdout.is_empty());
    assert!(lost.stderr.ends_with(b"Your other changes are saved.\n"));
    let lost_calls = mem::take(&mut *proxy.requests.lock().await);
    let text = proxy.server.run(&args).await;
    assert_success(&text);
    assert_eq!(
        stdout(&text),
        "Name: Sam\nEmail: maya@example.com\nLinks sent to: maya@example.com, sam@example.com\n"
    );
    let calls = mem::take(&mut *proxy.requests.lock().await);
    let sent: Vec<Value> = calls
        .iter()
        .map(|call| serde_json::from_str(call["body"].as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(
        sent,
        [json!({"name": "Sam"}), json!({"email": "sam@example.com"})]
    );
    assert_ne!(calls[0]["key"], lost_calls[1]["key"]);
    assert_eq!(calls[1]["key"], lost_calls[1]["key"]);
    let json = proxy.server.run(&[&args[..], &["--json"]].concat()).await;
    assert_success(&json);
    assert_eq!(body(&json)["name"], "Sam");
    assert_eq!(
        body(&json)["email_change"]["links_sent"],
        json!(["maya@example.com", "sam@example.com"])
    );
    assert_eq!(profile_show(&proxy.server, "team").await["name"], "Sam");
}

#[tokio::test]
async fn profile_change_prints_profile_address_when_email_change_is_hosted() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy
        .fault
        .store(PROFILE_EMAIL_BROWSER_ONLY, Ordering::SeqCst);
    let before = profile_show(&proxy.server, "team").await;
    let change = "profile change --name Sam --email sam@example.com";
    let refused = proxy
        .server
        .run(&change.split(' ').collect::<Vec<_>>())
        .await;
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    let web = proxy.server.credentials()["bases"]["web"].clone();
    assert_eq!(
        String::from_utf8_lossy(&refused.stderr),
        format!(
            "This runs only in a browser signed in to lorebay.example.com. Your other changes are saved. Open: {}/settings/profile\n",
            web.as_str().unwrap()
        )
    );
    let shown = profile_show(&proxy.server, "team").await;
    assert_eq!(shown["name"], "Sam");
    assert_eq!(shown["email"], before["email"]);

    proxy.fault.store(PROFILE_EMAIL_INVALID, Ordering::SeqCst);
    let invalid = proxy
        .server
        .run(&change.split(' ').collect::<Vec<_>>())
        .await;
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&invalid.stderr),
        "Enter an email address such as maya@example.com. Your other changes are saved.\n"
    );
}

#[tokio::test]
async fn profile_change_refuses_username_on_users_file() {
    let server = Server::start().await;
    server.login().await;
    let human = server
        .run(&["profile", "change", "--username", "renamed-user"])
        .await;
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&human.stderr),
        "Usernames can't be changed on this server.\n"
    );
    let json = server
        .run(&["profile", "change", "--username", "renamed-user", "--json"])
        .await;
    let error = assert_json_error(&json, 1, "profile.username_fixed");
    assert_eq!(
        error["detail"],
        "Usernames can't be changed on this server."
    );
    let shown = server.run(&["profile", "show", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["username"], server.username);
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

#[tokio::test]
async fn profile_change_finishes_rename_when_run_again() {
    let mut proxy = Proxy::start().await;
    let personal = proxy.server.username.clone();
    proxy.login_in(&personal).await;
    proxy.server.enable_username_changes().await;
    let updated = format!("{personal}-again");
    proxy.fault.store(LOSE_PROFILE_WRITE, Ordering::SeqCst);
    let lost = proxy
        .server
        .run(&["profile", "change", "--username", &updated, "--json"])
        .await;
    let error = assert_json_error(&lost, 8, "cli.connection");
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .ends_with("Your username may have changed. Run the same command again."),
        "{error}"
    );
    let retried = proxy
        .server
        .run(&["profile", "change", "--username", &updated, "--json"])
        .await;
    assert_success(&retried);
    assert_eq!(body(&retried)["outcome"], "done");
    assert_eq!(body(&retried)["username"], updated);
    let status = proxy.server.run(&["status", "--json"]).await;
    assert_success(&status);
    assert_eq!(body(&status)["sign_in"]["namespace"]["slug"], updated);
}

#[tokio::test]
async fn logout_keeps_server_when_another_has_sign_in() {
    let first = Server::signed_in().await;
    let second = Server::start().await;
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
    assert_json_error(&agents, 3, "cli.login_required");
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

async fn profile_show(server: &Server, namespace: &str) -> Value {
    let output = server
        .run(&["--namespace", namespace, "profile", "show", "--json"])
        .await;
    assert_success(&output);
    body(&output)
}

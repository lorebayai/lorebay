use std::fs::{self, File, OpenOptions};
use std::process::Output;

use anyhow::{Context as _, Result};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::helpers::CREDENTIALS_FILE;
use crate::helpers::{
    Server, WAIT, add_namespace, agents_path, api, assert_ended_sign_in, assert_json_error,
    assert_logout_unauthorized, assert_refresh_resource, assert_server_sign_in_ended,
    assert_signed_out, assert_success, body, expected_device_name, list_items, output_args,
};

const SEEDED_DEVICE: &str = "Command line on an unnamed computer";

#[tokio::test]
async fn cli_keeps_its_sign_in_while_the_account_is_stopped() -> Result<()> {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna"]).await;
    cli_login_in(&server, "anna", "anna").await;
    cli_login_in(&server, "anna", "team").await;
    server.enable_username_changes().await;
    assert_success(&server.run(&["person", "remove", "anna", "--yes"]).await);

    let stopped = "This account was stopped on this server.";
    let live = server
        .run_as("anna", &["agent", "list", "--namespace", "anna", "--json"])
        .await;
    assert_stopped_cli_error(&live, "caller.account_stopped", stopped);
    assert_saved_namespaces(&server, "anna", &["anna", "team"])?;

    expire_saved_sign_in(&server, "anna", "anna")?;
    let expired = server
        .run_as("anna", &["agent", "list", "--namespace", "anna", "--json"])
        .await;
    assert_stopped_cli_error(&expired, "access_denied", stopped);
    assert_saved_namespaces(&server, "anna", &["anna", "team"])?;

    expire_saved_sign_in(&server, "anna", "team")?;
    let org = server
        .run_as("anna", &["agent", "list", "--namespace", "team", "--json"])
        .await;
    assert_stopped_cli_error(&org, "cli.login_required", "Not signed in");
    assert_saved_namespaces(&server, "anna", &["anna"])?;

    assert_success(&server.run(&["person", "add", "anna"]).await);
    assert_success(
        &server
            .run_as("anna", &["agent", "list", "--namespace", "anna", "--json"])
            .await,
    );
    Ok(())
}

#[tokio::test]
async fn logout_says_the_sign_in_was_not_ended_while_the_account_is_stopped() {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna"]).await;
    cli_login_in(&server, "anna", "anna").await;
    server.enable_username_changes().await;
    assert_success(&server.run(&["person", "remove", "anna", "--yes"]).await);

    let output = server.run_as("anna", &["logout", "--json"]).await;

    assert_stopped_cli_error(&output, "caller.account_stopped", "not ended on the server");
}

async fn cli_login_in(server: &Server, username: &str, namespace: &str) {
    let login = server.device_signing_in_as(username).await;
    server
        .decide_device_in(&login.code, "confirm", username, namespace)
        .await;
    assert_success(&login.finish().await);
}

fn expire_saved_sign_in(server: &Server, username: &str, namespace: &str) -> Result<()> {
    let path = server
        .directory
        .path()
        .join(username)
        .join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path)?)?;
    for entry in saved["sign_ins"].as_array_mut().context("sign_ins array")? {
        if entry["namespace"] == namespace {
            entry["expires_at"] = json!(0);
        }
    }
    fs::write(path, saved.to_string())?;
    Ok(())
}

fn assert_stopped_cli_error(output: &Output, code: &str, detail_part: &str) {
    let error = assert_json_error(output, 3, code);
    let detail = error["detail"].as_str().unwrap_or_default();
    assert!(detail.contains(detail_part), "{detail}");
}

fn assert_saved_namespaces(server: &Server, username: &str, expected: &[&str]) -> Result<()> {
    let path = server
        .directory
        .path()
        .join(username)
        .join(CREDENTIALS_FILE);
    let saved: Value = serde_json::from_slice(&fs::read(path)?)?;
    let actual: Vec<_> = saved["sign_ins"]
        .as_array()
        .context("sign_ins array")?
        .iter()
        .map(|entry| entry["namespace"].as_str().context("namespace string"))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn commands_name_server_after_sign_in_ends() {
    let server = Server::signed_in().await;
    server
        .json(
            Method::DELETE,
            &api("/sign-in"),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let args = ["agent", "list", "--json"];
    assert_json_error(&server.run(&args).await, 3, "cli_sign_in.ended");

    let output = server.run(&args).await;
    let error = assert_json_error(&output, 3, "cli.login_required");
    let detail = error["detail"].as_str().unwrap();
    assert!(detail.contains(&format!("lorebay login --server {}", server.url)));

    let link = format!("{}/team/drafts/tasks/T-1", server.url);
    let output = server.run(&["open", &link, "--json"]).await;
    let error = assert_json_error(&output, 3, "cli.login_required");
    assert_eq!(error["detail"], detail);
}

#[tokio::test]
async fn agent_list_fails_with_login_hint_when_not_logged_in() {
    let server = Server::start().await;
    for mode in ["human", "json"] {
        assert_login_required(
            server.run(&output_args(mode, &["agent", "list"])).await,
            mode,
            "cli.login_required",
        );
    }
    for mode in ["human", "json"] {
        server.login().await;
        let credentials = server.credentials();
        let other = (mode == "json").then(|| add_namespace(&server));
        server
            .json(
                Method::DELETE,
                &api("/sign-in"),
                Value::Null,
                credentials["access_token"].as_str(),
            )
            .await;
        let args = if mode == "json" {
            vec!["agent", "list", "--namespace", "team", "--json"]
        } else {
            vec!["agent", "list"]
        };
        assert_login_required(server.run(&args).await, mode, "cli_sign_in.ended");
        if let Some(other) = other {
            let remaining: Value =
                serde_json::from_slice(&fs::read(server.home().join(CREDENTIALS_FILE)).unwrap())
                    .unwrap();
            assert_eq!(remaining["sign_ins"], json!([other]));
            fs::remove_file(server.home().join(CREDENTIALS_FILE)).unwrap();
        } else {
            assert_signed_out(&server);
        }
        assert_server_sign_in_ended(&server, &credentials).await;
        if mode == "json" {
            assert_ended_sign_in(&server, credentials).await;
        }
    }
    for mode in ["human", "json"] {
        server.login().await;
        let mut saved = server.credentials();
        saved["expires_at"] = json!(0);
        saved["refresh_token"] = json!("invalid-refresh");
        server.save_credentials(&saved);
        let output = server.run(&output_args(mode, &["agent", "list"])).await;
        assert_eq!(output.status.code(), Some(3));
        let step = "Not signed in to 127.0.0.1. Run lorebay login --server";
        let detail = format!("{step} {}.", server.url);
        if mode == "json" {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "cli.login_required");
            assert_eq!(error["detail"], detail);
        } else {
            assert!(String::from_utf8_lossy(&output.stderr).contains(&detail));
        }
        assert_signed_out(&server);
    }
}

#[tokio::test]
async fn agent_list_refreshes_cli_sign_in_when_access_token_is_expired() {
    let server = Server::signed_in().await;
    let before = server.credentials();
    let mut expired = server.credentials();
    expired["expires_at"] = json!(0);
    server.save_credentials(&expired);
    let output = server.run(&["agent", "list", "--json"]).await;
    assert_success(&output);
    assert!(list_items(&output).is_empty());
    let after = server.credentials();
    assert!(before["refresh_token"] != after["refresh_token"]);
    assert!(before["access_token"] != after["access_token"]);
    assert_refresh_resource(&server).await;
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn agent_list_refreshes_cli_sign_in_when_server_returns_unauthorized() {
    let server = Server::configured(json!({"sign_in": {"advanced": {"access_token": "2s"}}})).await;
    server.login().await;
    let mut saved = server.credentials();
    let original = saved["refresh_token"].clone();
    saved["expires_at"] = json!(u64::MAX);
    let access = saved["access_token"].as_str().unwrap();
    let (claims, signature) = access.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    saved["access_token"] = json!(format!("{claims}.{first}{}", &signature[1..]));
    server.save_credentials(&saved);
    assert_success(&server.run(&["agent", "list"]).await);
    assert!(server.credentials()["refresh_token"] != original);
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn agent_list_keeps_cli_sign_in_when_two_commands_refresh_at_once() {
    let server = Server::signed_in().await;
    let other = add_namespace(&server);
    let before = server.credentials();
    let mut expired = before.clone();
    expired["expires_at"] = json!(0);
    expired["access_token"] = json!(corrupt_signature(before["access_token"].as_str().unwrap()));
    server.save_credentials(&expired);
    let first = server
        .cli(&["agent", "list", "--namespace", "team", "--json"])
        .spawn()
        .unwrap();
    let second = server
        .cli(&["agent", "list", "--namespace", "team", "--json"])
        .spawn()
        .unwrap();
    let (first, second) = timeout(WAIT, async {
        tokio::join!(first.wait_with_output(), second.wait_with_output())
    })
    .await
    .unwrap();
    assert_success(&first.unwrap());
    assert_success(&second.unwrap());
    assert_success(&server.run(&["agent", "list", "--namespace", "team"]).await);
    assert!(server.credentials()["refresh_token"] != before["refresh_token"]);
    let saved: Value =
        serde_json::from_slice(&fs::read(server.home().join(CREDENTIALS_FILE)).unwrap()).unwrap();
    assert!(saved["sign_ins"].as_array().unwrap().contains(&other));
}

#[tokio::test]
async fn agent_list_preserves_credentials_when_server_cannot_be_reached() {
    let mut server = Server::start().await;
    server.login().await;
    let mut saved = server.credentials();
    saved["expires_at"] = json!(0);
    server.save_credentials(&saved);
    let before = fs::read(server.home().join(CREDENTIALS_FILE)).unwrap();
    server.stop();
    for arguments in [
        vec!["agent", "list"],
        vec!["agent", "list", "--json"],
        vec!["status"],
        vec!["status", "--json"],
    ] {
        let output = server.run(&arguments).await;
        assert_eq!(output.status.code(), Some(8));
        assert!(output.stdout.is_empty());
        let expected = "Could not connect to 127.0.0.1 or verify its certificate.";
        if arguments.contains(&"--json") {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "cli.connection");
            assert_eq!(error["exit_code"], 8);
            assert_eq!(error["detail"], expected);
        } else {
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                format!("{expected}\n")
            );
        }
        assert_eq!(
            fs::read(server.home().join(CREDENTIALS_FILE)).unwrap(),
            before
        );
    }
}

#[tokio::test]
async fn agent_list_times_out_when_credentials_lock_is_held() {
    let server = Server::start().await;
    server.login().await;
    let mut saved = server.credentials();
    saved["expires_at"] = json!(0);
    server.save_credentials(&saved);
    let before = fs::read(server.home().join(CREDENTIALS_FILE)).unwrap();
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(server.home().join("credentials.lock"))
        .unwrap();
    lock.lock().unwrap();
    let output = server.run(&["agent", "list", "--json"]).await;
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "cli.timeout");
    assert!(fs::read(server.home().join(CREDENTIALS_FILE)).unwrap() == before);
    drop(lock);
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn logout_ends_cli_sign_in_and_removes_credentials() {
    let mut server = Server::start().await;
    server.login().await;
    let saved = server.credentials();
    let output = server.run(&["logout", "--json"]).await;
    assert_success(&output);
    assert_eq!(body(&output), json!({"detail": logout_detail(&server)}));
    assert_signed_out(&server);
    assert_server_sign_in_ended(&server, &saved).await;
    let absent = server.run(&["logout", "--json"]).await;
    assert_success(&absent);
    assert_eq!(body(&absent), json!({"detail": "Signed out."}));
    server.login().await;
    let output = server
        .cli(&["logout", "--json"])
        .env(
            "SSL_CERT_FILE",
            server.directory.path().join("missing-authority.pem"),
        )
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(8));
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stderr).unwrap()["exit_code"],
        8
    );
    assert_signed_out(&server);
    server.login().await;
    server.stop();
    let output = server.run(&["logout"]).await;
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("sign-in was not ended on the server")
    );
    assert_signed_out(&server);
}

pub(super) fn logout_detail(server: &Server) -> String {
    let host = server.url.trim_start_matches("http://");
    format!(
        "Signed out of {host}. CLI sign-in {} ended.",
        expected_device_name()
    )
}

#[tokio::test]
async fn logout_device_ends_another_cli_sign_in() {
    assert_ne!(expected_device_name(), SEEDED_DEVICE);
    let server = Server::signed_in().await;
    let first = take_sign_in(&server);
    server.seed_cli_sign_in(&server.username).await;
    let second = take_sign_in(&server);
    server.login().await;
    server.agent("Kept agent").await;
    let agents = list_items(&server.run(&["agent", "list", "--json"]).await);
    let output = server
        .run(&["logout", "--device", SEEDED_DEVICE, "--json"])
        .await;
    assert_success(&output);
    let ended = body(&output);
    assert_eq!(ended["outcome"], "done");
    let sign_ins = ended["cli_sign_ins"].as_array().unwrap();
    assert_eq!(sign_ins.len(), 2);
    for sign_in in sign_ins {
        assert_eq!(sign_in.as_object().unwrap().len(), 4);
        assert_eq!(sign_in["device"], SEEDED_DEVICE);
        for member in ["id", "created_at", "last_used_at"] {
            assert!(sign_in[member].is_string(), "{member}: {sign_in}");
        }
    }
    let after = server.run(&["agent", "list", "--json"]).await;
    assert_success(&after);
    assert_eq!(list_items(&after), agents);
    for (saved, _) in [&first, &second] {
        assert_server_sign_in_ended(&server, saved).await;
    }
    fs::write(server.home().join(CREDENTIALS_FILE), first.1).unwrap();
    let output = server.run(&["agent", "list"]).await;
    assert_eq!(output.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let ended = format!("{SEEDED_DEVICE} was signed out.");
    assert!(stderr.contains(&ended), "{stderr}");
}

#[tokio::test]
async fn logout_device_fails_when_no_other_device_has_the_name() {
    let device = expected_device_name();
    assert_ne!(device, SEEDED_DEVICE);
    let server = Server::signed_in().await;
    let other = take_sign_in(&server);
    server.login().await;
    for (name, exit, expected) in [
        (
            "old-laptop",
            4,
            format!("No other CLI sign-in named old-laptop in team. Yours there: {SEEDED_DEVICE}."),
        ),
        (
            device.as_str(),
            2,
            format!("This device is {device}. Run lorebay logout to sign it out."),
        ),
    ] {
        let output = server.run(&["logout", "--device", name]).await;
        assert_eq!(output.status.code(), Some(exit));
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("{expected}\n")
        );
    }
    assert_success(&server.run(&["agent", "list"]).await);
    fs::write(server.home().join(CREDENTIALS_FILE), other.1).unwrap();
    assert_success(&server.run(&["agent", "list"]).await);
}

/// Moves the saved sign-in out of the way, so the next sign-in leaves it live on the server.
#[expect(clippy::unwrap_used, reason = "The scenario owns its saved sign-in.")]
fn take_sign_in(server: &Server) -> (Value, Vec<u8>) {
    let saved = server.credentials();
    let path = server.home().join(CREDENTIALS_FILE);
    let file = fs::read(&path).unwrap();
    fs::remove_file(path).unwrap();
    (saved, file)
}

#[tokio::test]
async fn logout_succeeds_when_server_sign_in_has_already_ended() {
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
    let output = server.run(&["logout"]).await;
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", logout_detail(&server))
    );
    assert_signed_out(&server);
    server.login().await;
    assert_logout_unauthorized(&server).await;
}

#[tokio::test]
async fn logout_reports_failure_when_credentials_cannot_be_removed() {
    let server = Server::start().await;
    server.login().await;
    let path = server.home().join(CREDENTIALS_FILE);
    let saved = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let output = server.run(&["logout", "--json"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "cli.credentials");
    let login = server.device_signing_in().await;
    server.decide_device(&login, "confirm").await;
    let output = login.finish().await;
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let error: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(error["code"], "cli.credentials");
    assert_eq!(error["exit_code"], 1);
    assert!(path.is_dir());
    fs::remove_dir(path).unwrap();
    fs::write(server.home().join(CREDENTIALS_FILE), saved).unwrap();
    assert_success(&server.run(&["logout"]).await);
}

#[tokio::test]
async fn agent_list_reports_invalid_credentials_without_printing_secrets() {
    let server = Server::start().await;
    fs::create_dir_all(server.home()).unwrap();
    let path = server.home().join(CREDENTIALS_FILE);
    fs::write(&path, "invalid credentials secret-value").unwrap();
    let output = server.run(&["agent", "list", "--json"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("secret-value"));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "cli.credentials");
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("lorebay login --server <server>")
    );
    assert!(File::open(server.home().join(CREDENTIALS_FILE)).is_ok());
    server.login().await;
    assert_success(&server.run(&["agent", "list"]).await);
    fs::write(path, "invalid credentials secret-value").unwrap();
    let output = server.run(&["logout", "--json"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(!server.home().join(CREDENTIALS_FILE).exists());
}

#[tokio::test]
async fn logout_refreshes_cli_sign_in_when_access_token_is_expired() {
    let server = Server::signed_in().await;
    let before = server.credentials();
    let mut expired = before.clone();
    expired["expires_at"] = json!(0);
    expired["access_token"] = json!(corrupt_signature(before["access_token"].as_str().unwrap()));
    server.save_credentials(&expired);
    assert_success(&server.run(&["logout", "--json"]).await);
    assert_signed_out(&server);
    assert_server_sign_in_ended(&server, &before).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "CLI credentials always carry a dot-separated JWT signature"
)]
fn corrupt_signature(token: &str) -> String {
    let (claims, signature) = token.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    format!("{claims}.{first}{}", &signature[1..])
}

#[tokio::test]
async fn logout_preserves_server_error_when_caller_is_agent() {
    let server = Server::start().await;
    server.login().await;
    let original = server.credentials();
    let agent = server.agent("Caller agent").await;
    let mut saved = original.clone();
    saved["access_token"] = agent["access_token"].clone();
    server.save_credentials(&saved);
    let output = server.run(&["logout", "--json"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "caller.person_only");
    assert_eq!(error["status"], 403);
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("sign-in was not ended on the server")
    );
    assert_signed_out(&server);
    let response = server
        .client
        .get(format!("{}/api{}", server.url, agents_path("team")))
        .bearer_auth(original["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn agent_list_keeps_cli_sign_in_when_two_commands_retry_unauthorized() {
    let mut server =
        Server::configured(json!({"sign_in": {"advanced": {"access_token": "2s"}}})).await;
    server.login().await;
    server.set_access_lifetime(900).await;
    let mut saved = server.credentials();
    saved["expires_at"] = json!(u64::MAX);
    let access = saved["access_token"].as_str().unwrap();
    let (claims, signature) = access.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    saved["access_token"] = json!(format!("{claims}.{first}{}", &signature[1..]));
    server.save_credentials(&saved);
    let (first, second) = tokio::join!(
        server.run(&["agent", "list"]),
        server.run(&["agent", "list"])
    );
    assert_success(&first);
    assert_success(&second);
    assert_success(&server.run(&["agent", "list"]).await);
}

fn assert_login_required(output: Output, mode: &str, expected_code: &str) {
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    if matches!(expected_code, "cli.login_required" | "cli_sign_in.ended") {
        assert!(String::from_utf8_lossy(&output.stderr).contains("lorebay login --server "));
    }
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if expected_code == "cli_sign_in.ended" {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("was signed out"));
        assert_eq!(stderr.matches("Run lorebay login --server ").count(), 1);
        assert!(!stderr.contains("again"));
    }
    if mode == "json" {
        assert!(
            serde_json::from_slice::<Value>(&output.stderr)
                .is_ok_and(|error| error["code"] == expected_code && error["exit_code"] == 3),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

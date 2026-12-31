use std::fs::{self, File};
use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::helpers::CREDENTIALS_FILE;
use crate::helpers::{
    Server, WAIT, add_namespace, api, assert_ended_sign_in, assert_json_error,
    assert_refresh_resource, assert_server_sign_in_ended, assert_signed_out, assert_success, body,
    expected_device_name, list_items, output_args,
};

const SEEDED_DEVICE: &str = "Command line on an unnamed computer";

#[tokio::test]
async fn cli_keeps_its_sign_in_while_account_is_stopped() {
    let mut server = Server::signed_in().await;
    server.add_users(&["anna"]).await;
    let login = server.device_signing_in_as("anna").await;
    server
        .decide_device_in(&login.code, "confirm", "anna", "anna")
        .await;
    assert_success(&login.finish().await);
    server.enable_username_changes().await;
    assert_success(&server.run(&["person", "remove", "anna", "--yes"]).await);
    let path = server.directory.path().join("anna").join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    saved["sign_ins"][0]["expires_at"] = json!(0);
    fs::write(&path, saved.to_string()).unwrap();

    let refused = server.run_as("anna", &["agent", "list", "--json"]).await;

    assert_json_error(&refused, 3, "access_denied");
    let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let token = "refresh_token";
    assert_eq!(kept["sign_ins"][0][token], saved["sign_ins"][0][token]);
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

#[expect(
    clippy::unwrap_used,
    reason = "CLI credentials always carry a dot-separated JWT signature"
)]
fn corrupt_signature(token: &str) -> String {
    let (claims, signature) = token.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    format!("{claims}.{first}{}", &signature[1..])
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

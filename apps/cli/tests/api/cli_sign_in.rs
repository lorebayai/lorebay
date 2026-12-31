use std::fs::{self, File};
use std::net::TcpListener;
use std::process::Output;

use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{
    CREDENTIALS_FILE, FakeServer, Server, WAIT, add_namespace, api, assert_ended_sign_in,
    assert_json_error, assert_refresh_resource, assert_signed_out, assert_success, body,
    expected_device_name, list_items, output_args,
};

const SEEDED_DEVICE: &str = "Command line on an unnamed computer";

#[tokio::test]
async fn cli_keeps_its_sign_in_while_account_is_stopped() {
    let fake = FakeServer::start().await;
    let mut saved = fake.credentials();
    saved["expires_at"] = json!(0);
    fake.save_credentials(&saved);
    fake.mount_json(
        "POST",
        "/api/oauth/token",
        403,
        json!({
            "error": "access_denied",
            "code": "access_denied",
            "exit_code": 3,
            "detail": "Account stopped.",
        }),
    )
    .await;

    let refused = fake.run(&["agent", "list", "--json"]).await;

    assert_json_error(&refused, 3, "access_denied");
    let kept = fake.credentials();
    assert_eq!(kept["refresh_token"], saved["refresh_token"]);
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
    let fake = FakeServer::unauthenticated().await;
    for mode in ["human", "json"] {
        assert_login_required(
            fake.run(&output_args(mode, &["agent", "list"])).await,
            mode,
            "cli.login_required",
        );
    }
    assert_ended_sign_in_modes(&fake).await;
    fake.reset_default().await;
    fake.mount_json(
        "POST",
        "/api/oauth/token",
        400,
        json!({"error": "invalid_grant", "error_description": "Invalid refresh token."}),
    )
    .await;
    assert_invalid_refresh_modes(&fake).await;
}

async fn assert_ended_sign_in_modes(fake: &FakeServer) {
    let agents_route = format!(
        "/api{}",
        api(&format!("/namespaces/{}/agents", fake.namespace_id))
    );
    fake.mount_json(
        "GET",
        &agents_route,
        401,
        json!({
            "code": "cli_sign_in.ended",
            "status": 401,
            "exit_code": 3,
            "detail": format!("This CLI's sign-in ended: CLI was signed out. Run lorebay login --server {}.", fake.url),
        }),
    )
    .await;
    for mode in ["human", "json"] {
        fake.seed_credentials(&fake.home.home());
        let credentials = fake.credentials();
        let other = (mode == "json").then(|| add_namespace(&fake.home));
        let args = if mode == "json" {
            vec!["agent", "list", "--namespace", "team", "--json"]
        } else {
            vec!["agent", "list"]
        };
        assert_login_required(fake.run(&args).await, mode, "cli_sign_in.ended");
        if let Some(other) = other {
            let remaining: Value =
                serde_json::from_slice(&fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap())
                    .unwrap();
            assert_eq!(remaining["sign_ins"], json!([other]));
            fs::remove_file(fake.home.home().join(CREDENTIALS_FILE)).unwrap();
        } else {
            assert_signed_out(&fake.home);
        }
        if mode == "json" {
            assert_ended_sign_in(&fake.home, credentials).await;
        }
    }
}

async fn assert_invalid_refresh_modes(fake: &FakeServer) {
    for mode in ["human", "json"] {
        fake.seed_credentials(&fake.home.home());
        let mut saved = fake.credentials();
        saved["expires_at"] = json!(0);
        saved["refresh_token"] = json!("invalid-refresh");
        fake.save_credentials(&saved);
        let output = fake.run(&output_args(mode, &["agent", "list"])).await;
        assert_eq!(output.status.code(), Some(3));
        let detail = format!(
            "Not signed in to 127.0.0.1. Run lorebay login --server {}.",
            fake.url
        );
        if mode == "json" {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "cli.login_required");
            assert_eq!(error["detail"], detail);
        } else {
            assert!(String::from_utf8_lossy(&output.stderr).contains(&detail));
        }
        assert_signed_out(&fake.home);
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
    assert_refresh_resource(&server.cli_home).await;
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn agent_list_keeps_cli_sign_in_when_two_commands_refresh_at_once() {
    let fake = FakeServer::start().await;
    let other = add_namespace(&fake.home);
    let before = fake.credentials();
    let mut expired = before.clone();
    expired["expires_at"] = json!(0);
    expired["access_token"] = json!("expired.access.token");
    fake.save_credentials(&expired);
    fake.mount_json(
        "POST",
        "/api/oauth/token",
        200,
        json!({
            "access_token": "new-access-token",
            "refresh_token": "new-refresh-token",
            "expires_in": 900,
            "token_type": "Bearer",
        }),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!(
            "/api{}",
            api(&format!("/namespaces/{}/agents", fake.namespace_id))
        ),
        200,
        json!({"items": [], "next_cursor": null}),
    )
    .await;

    let first = fake
        .cli(&["agent", "list", "--namespace", "team", "--json"])
        .spawn()
        .unwrap();
    let second = fake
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
    assert_success(&fake.run(&["agent", "list", "--namespace", "team"]).await);
    assert_ne!(fake.credentials()["refresh_token"], before["refresh_token"]);
    let saved: Value =
        serde_json::from_slice(&fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap())
            .unwrap();
    assert!(
        saved["sign_ins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == other["id"]
                && entry["pending"] == other["pending"]
                && entry["refresh_token"] == other["refresh_token"])
    );
}

#[tokio::test]
async fn logout_ends_cli_sign_in_and_removes_credentials() {
    let fake = FakeServer::start().await;
    let mut saved = fake.credentials();
    saved["device"] = json!(expected_device_name());
    fake.save_credentials(&saved);
    fake.mount_json(
        "DELETE",
        &format!("/api{}", api("/sign-in")),
        200,
        json!({}),
    )
    .await;
    let output = fake.run(&["logout", "--json"]).await;
    assert_success(&output);
    assert_eq!(body(&output), json!({"detail": logout_detail(&fake)}));
    assert_signed_out(&fake.home);
    let absent = fake.run(&["logout", "--json"]).await;
    assert_success(&absent);
    assert_eq!(body(&absent), json!({"detail": "Signed out."}));

    fake.seed_credentials(&fake.home.home());
    let cert_err = fake
        .cli(&["logout", "--json"])
        .env(
            "SSL_CERT_FILE",
            fake.home.directory.path().join("missing.pem"),
        )
        .output()
        .await
        .unwrap();
    assert_eq!(cert_err.status.code(), Some(8));
    assert_eq!(
        serde_json::from_slice::<Value>(&cert_err.stderr).unwrap()["exit_code"],
        8
    );
    assert_signed_out(&fake.home);

    fake.seed_credentials(&fake.home.home());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_api = format!("http://{}/api", listener.local_addr().unwrap());
    drop(listener);
    let mut dead = fake.credentials();
    dead["bases"]["api"] = json!(dead_api);
    let path = fake.home.home().join(CREDENTIALS_FILE);
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["current"]["server"] = json!(dead_api);
    doc["sign_ins"][0] = dead;
    fs::write(&path, doc.to_string()).unwrap();
    let output = fake.home.run(&["logout"]).await;
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("sign-in was not ended on the server")
    );
    assert_signed_out(&fake.home);
}

pub(super) fn logout_detail(fake: &FakeServer) -> String {
    let host = fake.url.trim_start_matches("http://");
    format!(
        "Signed out of {host}. CLI sign-in {} ended.",
        expected_device_name()
    )
}

#[tokio::test]
async fn logout_device_ends_another_cli_sign_in() {
    assert_ne!(expected_device_name(), SEEDED_DEVICE);
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let id1 = Uuid::now_v7().to_string();
    let id2 = Uuid::now_v7().to_string();
    let sign_in_1 = json!({"id": id1, "kind": "cli_sign_in", "device": SEEDED_DEVICE, "current": false, "created_at": "2026-12-01T00:00:00Z", "last_used_at": "2026-12-01T00:00:00Z"});
    let sign_in_2 = json!({"id": id2, "kind": "cli_sign_in", "device": SEEDED_DEVICE, "current": false, "created_at": "2026-12-01T00:00:00Z", "last_used_at": "2026-12-01T00:00:00Z"});
    fake.mount_json(
        "GET",
        &format!("{ns_path}/tokens"),
        200,
        json!({"items": [sign_in_1, sign_in_2], "next_cursor": null}),
    )
    .await;
    for (id, body) in [(&id1, &sign_in_1), (&id2, &sign_in_2)] {
        let mut resp = body.clone();
        let obj = resp.as_object_mut().unwrap();
        obj.remove("kind");
        obj.remove("current");
        obj.insert("outcome".into(), json!("done"));
        fake.mount_json("DELETE", &format!("{ns_path}/cli-sign-ins/{id}"), 200, resp)
            .await;
    }
    fake.mount_json(
        "GET",
        &format!("{ns_path}/agents"),
        200,
        json!({"items": [{"id": Uuid::now_v7(), "name": "Kept agent"}], "next_cursor": null}),
    )
    .await;

    let output = fake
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
    let after = fake.run(&["agent", "list", "--json"]).await;
    assert_success(&after);
    assert_eq!(list_items(&after)[0]["name"], "Kept agent");
}

#[tokio::test]
async fn agent_list_reports_invalid_credentials_without_printing_secrets() {
    let fake = FakeServer::unauthenticated().await;
    fs::create_dir_all(fake.home.home()).unwrap();
    let path = fake.home.home().join(CREDENTIALS_FILE);
    fs::write(&path, "invalid credentials secret-value").unwrap();
    let output = fake.run(&["agent", "list", "--json"]).await;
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
    assert!(File::open(&path).is_ok());

    fs::write(&path, "invalid credentials secret-value").unwrap();
    let output = fake.run(&["logout", "--json"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(!path.exists());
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

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use serde_json::{Value, json};

use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, FakeServer, Server, add_namespace, assert_json_error,
    assert_long_step_accepted, assert_namespace_refusals, assert_private_credentials,
    assert_success, assert_usage, assert_usage_lines, assert_write_retries, body, list_items,
    output_args,
};

#[tokio::test]
async fn login_device_saves_cli_sign_in_when_person_approves() {
    let server =
        Server::configured(json!({"sign_in": {"advanced": {"device": {"poll": "1s"}}}})).await;
    server.login().await;
    let previous = server.credentials();
    let other = add_namespace(&server.cli_home);
    let path = server.home().join(CREDENTIALS_FILE);
    let marker = server.cli_home.directory.path().join("browser-opened");
    let opener = server.cli_home.directory.path().join("opener");
    fs::write(
        &opener,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).unwrap();
    let child = server
        .cli(&["login", "--server", &server.url, "--device", "--json"])
        .env("BROWSER", opener)
        .spawn()
        .unwrap();
    let login = DeviceSigningIn::start(child).await;
    server.decide_device(&login, "confirm").await;
    let output = login.finish().await;
    assert_success(&output);
    assert_eq!(body(&output)["namespace"], "Team");
    assert!(marker.exists());
    let saved = server.credentials();
    assert_eq!(saved["bases"]["api"], format!("{}/api", server.url));
    assert!(saved["access_token"] != previous["access_token"]);
    assert_private_credentials(&server.cli_home);
    assert_namespace_refusals(&server.cli_home).await;
    let later = server
        .run(&["agent", "list", "--namespace", "team", "--json"])
        .await;
    assert_success(&later);
    assert!(list_items(&later).is_empty());
    for result in [&output, &later] {
        for key in ["access_token", "refresh_token"] {
            assert!(
                !String::from_utf8_lossy(&result.stdout).contains(saved[key].as_str().unwrap())
            );
            assert!(
                !String::from_utf8_lossy(&result.stderr).contains(saved[key].as_str().unwrap())
            );
        }
    }
    let mut expired = saved.clone();
    expired["expires_at"] = json!(0);
    server.save_credentials(&expired);
    assert_success(&server.run(&["agent", "list", "--namespace", "team"]).await);
    assert!(server.credentials()["refresh_token"] != saved["refresh_token"]);
    assert_success(&server.run(&["logout", "--namespace", "team"]).await);
    let remaining: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(
        remaining["sign_ins"] == json!([other]),
        "Other saved sign-in changed."
    );
}

#[tokio::test]
async fn login_device_fails_when_person_declines() {
    let fake = FakeServer::unauthenticated().await;
    fake.mount_json(
        "POST",
        "/api/oauth/device",
        200,
        json!({
            "device_code": "dev-decline",
            "user_code": "ABCD-1234",
            "verification_uri": format!("{}/sign-in/code", fake.url),
            "verification_uri_complete": format!("{}/sign-in/code?code=ABCD-1234", fake.url),
            "expires_in": 600,
            "interval": 1,
        }),
    )
    .await;
    fake.mount_json(
        "POST",
        "/api/oauth/token",
        400,
        json!({"error": "access_denied", "error_description": "Sign-in declined."}),
    )
    .await;
    let output = fake
        .run(&[
            "login",
            "--server",
            &fake.url,
            "--device",
            "--no-browser",
            "--json",
        ])
        .await;
    assert_failure(&output, "access_denied", "declined");
    assert!(!fake.home.home().join(CREDENTIALS_FILE).exists());
}

#[tokio::test]
async fn login_preserves_permissions_when_credentials_directory_exists() {
    let fake = FakeServer::unauthenticated().await;
    fake.mount_device_login("team", &fake.namespace_id, "perm-tok")
        .await;
    fake.mount_json(
        "GET",
        &format!("/api/v1/namespaces/{}/agents", fake.namespace_id),
        200,
        json!({"items": [], "next_cursor": null}),
    )
    .await;
    fs::create_dir(fake.home.home()).unwrap();
    fs::set_permissions(fake.home.home(), fs::Permissions::from_mode(0o750)).unwrap();
    assert_success(
        &fake
            .run(&["login", "--server", &fake.url, "--device", "--no-browser"])
            .await,
    );
    assert_eq!(
        fs::metadata(fake.home.home()).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(
        fs::metadata(fake.home.home().join(CREDENTIALS_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_success(&fake.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn login_fails_when_server_is_plain_http_outside_loopback() {
    let fake = FakeServer::unauthenticated().await;
    for address in [
        "http://example.com",
        "http://192.168.1.1",
        "http://[::2]",
        "ftp://localhost",
    ] {
        let output = fake
            .run(&["login", "--server", address, "--device", "--json"])
            .await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "cli.usage");
        assert!(!fake.home.home().join(CREDENTIALS_FILE).exists());
    }
}

#[tokio::test]
async fn help_and_usage_use_documented_exit_codes() {
    let fake = FakeServer::unauthenticated().await;
    assert_command_help_documented(&fake).await;
    for arguments in [
        vec!["login", "http://127.0.0.1:8080"],
        vec!["task"],
        vec!["request"],
        vec!["space", "create", "--unknown"],
        vec!["agent", "missing"],
        vec!["agent", "list", "--page-size", "1", "--json"],
        vec!["agent", "list", "--output", "json", "--json"],
        vec!["agent", "list", "--cursor", "old", "--json"],
        vec!["agent", "disconnect"],
        vec![
            "file", "download", "F-1", "--space", "team", "--to", "--json",
        ],
        vec![
            "file",
            "download",
            "F-1",
            "--space",
            "team",
            "--version",
            "invalid",
            "--json",
        ],
        vec!["task", "show"],
        vec!["task", "cancel", "team"],
        vec!["task", "delete", "team"],
        vec!["task", "outline"],
        vec!["task", "history"],
        vec!["person", "change"],
        vec!["person", "change", "person-id"],
        vec!["person", "change", "person-id", "--role", "owner", "--json"],
        vec!["profile", "change"],
        vec!["open"],
    ] {
        let output = fake.run(&arguments).await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        if arguments.contains(&"--json") {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "cli.usage");
        } else {
            assert_usage_lines(&fake.home, &arguments, &output).await;
        }
    }
    assert_records_need_sign_in(&fake).await;
    let unsupported = fake.run(&["extension", "--json"]).await;
    assert_eq!(unsupported.status.code(), Some(7));
    let error: Value = serde_json::from_slice(&unsupported.stderr).unwrap();
    assert_eq!(error["exit_code"], 7);
    assert_eq!(error["code"], "server.feature_unsupported");
    assert!(!fake.home.home().exists());
    assert_version_preserves_credentials(&fake).await;
}

async fn assert_records_need_sign_in(fake: &FakeServer) {
    for arguments in [
        &["knowledge", "show", "K-1"][..],
        &["request", "show", "R-1"],
        &["file", "download", "F-1"],
        &["open", "T-1"],
        &["task", "outline", "T-1", "--revision", "-m-revision"],
        &["task", "list", "--after", "-cursor"],
        &["task", "show", "T-1", "--results", "--after", "--c"],
    ] {
        let output = fake.run(&output_args("json", arguments)).await;
        assert_json_error(&output, 3, "cli.login_required");
    }
}

const HELP_COMMANDS: &[&[&str]] = &[
    &[],
    &["--help"],
    &["inbox", "--help"],
    &["inbox", "list", "--help"],
    &["inbox", "show", "--help"],
    &["feed", "--help"],
    &["feed", "list", "--help"],
    &["feed", "mutes", "--help"],
    &["feed", "add-mute", "--help"],
    &["feed", "remove-mute", "--help"],
    &["account", "--help"],
    &["account", "delete", "--help"],
    &["audit", "--help"],
    &["audit", "list", "--help"],
    &["agent", "--help"],
    &["agent", "list", "--help"],
    &["agent", "disconnect", "--help"],
    &["file", "--help"],
    &["file", "download", "--help"],
    &["file", "list", "--help"],
    &["file", "show", "--help"],
    &["knowledge", "--help"],
    &["knowledge", "edit", "--help"],
    &["knowledge", "write", "--help"],
    &["knowledge", "remove", "--help"],
    &["knowledge", "history", "--help"],
    &["knowledge", "list", "--help"],
    &["knowledge", "move", "--help"],
    &["knowledge", "restore", "--help"],
    &["knowledge", "show", "--help"],
    &["login", "--help"],
    &["logout", "--help"],
    &["member", "--help"],
    &["member", "add", "--help"],
    &["member", "list", "--help"],
    &["member", "remove", "--help"],
    &["member", "change", "--help"],
    &["namespace", "--help"],
    &["namespace", "list", "--help"],
    &["namespace", "show", "--help"],
    &["open", "--help"],
    &["request", "--help"],
    &["request", "approve", "--help"],
    &["request", "change", "--help"],
    &["request", "create", "--help"],
    &["request", "delete", "--help"],
    &["request", "list", "--help"],
    &["request", "decline", "--help"],
    &["knowledge", "approve", "--help"],
    &["knowledge", "decline", "--help"],
    &["request", "revise", "--help"],
    &["request", "show", "--help"],
    &["space", "--help"],
    &["space", "archive", "--help"],
    &["space", "delete", "--help"],
    &["space", "change", "--help"],
    &["space", "create", "--help"],
    &["space", "join", "--help"],
    &["space", "list", "--help"],
    &["space", "restore", "--help"],
    &["space", "show", "--help"],
    &["task", "--help"],
    &["task", "cancel", "--help"],
    &["task", "history", "--help"],
    &["task", "list", "--help"],
    &["task", "outline", "--help"],
    &["task", "show", "--help"],
    &["person", "--help"],
    &["person", "change", "--help"],
    &["person", "list", "--help"],
    &["profile", "--help"],
    &["profile", "change", "--help"],
    &["profile", "show", "--help"],
    &["status", "--help"],
];

async fn assert_version_preserves_credentials(fake: &FakeServer) {
    let home = fake.home.home();
    let credentials = home.join(CREDENTIALS_FILE);
    let invalid = b"invalid credentials";
    fs::create_dir(&home).unwrap();
    fs::write(&credentials, invalid).unwrap();
    fs::set_permissions(&credentials, fs::Permissions::from_mode(0o644)).unwrap();

    let version = fake.run(&["--version"]).await;
    assert_success(&version);
    assert_eq!(
        version.stdout,
        format!("lorebay {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert!(version.stderr.is_empty());
    assert_eq!(fs::read(&credentials).unwrap(), invalid);
    assert_eq!(
        fs::metadata(credentials).unwrap().permissions().mode() & 0o777,
        0o644
    );
}

async fn assert_command_help_documented(fake: &FakeServer) {
    for group in ["request", "knowledge"] {
        let output = fake.run(&[group, "--help"]).await;
        assert_success(&output);
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("decline"));
        assert!(!help.contains("reject"));
    }
    let removed = fake
        .run(&["request", "reject", "R-1", "--space", "team", "--json"])
        .await;
    assert_usage(&removed);
    let error: Value = serde_json::from_slice(&removed.stderr).unwrap();
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("unrecognized subcommand 'reject'")
    );
    for arguments in HELP_COMMANDS {
        let output = fake.run(arguments).await;
        assert_success(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("Usage:"));
        assert!(output.stderr.is_empty());
        assert_help_lines_described(&stdout, arguments);
    }
}

fn assert_help_lines_described(help: &str, arguments: &[&str]) {
    let mut section = "";
    let mut current: Option<(&str, String)> = None;
    for line in help.lines() {
        if matches!(line, "Arguments:" | "Options:" | "Commands:" | "Usage:") {
            flush_help_row(&mut current, arguments);
            section = line;
            continue;
        }
        if line.is_empty() {
            flush_help_row(&mut current, arguments);
            section = "";
            continue;
        }
        if !matches!(section, "Arguments:" | "Options:") {
            continue;
        }
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if indent <= 6 {
            flush_help_row(&mut current, arguments);
            let help_part = trimmed.split_once("  ").map_or("", |(_, rest)| rest.trim());
            current = Some((line, help_part.to_owned()));
        } else if let Some((_, text)) = &mut current {
            text.push(' ');
            text.push_str(trimmed);
        }
    }
    flush_help_row(&mut current, arguments);
}

fn flush_help_row(current: &mut Option<(&str, String)>, arguments: &[&str]) {
    let Some((row, text)) = current.take() else {
        return;
    };
    let description = strip_clap_annotations(&text);
    assert!(
        !description.trim().is_empty(),
        "missing description in {arguments:?} line: {row}"
    );
}

fn strip_clap_annotations(mut text: &str) -> String {
    let mut description = String::new();
    while let Some(start) = text.find('[') {
        description.push_str(&text[..start]);
        let rest = &text[start..];
        let is_annotation = ["[default:", "[possible values:", "[aliases:", "[env:"]
            .iter()
            .any(|prefix| rest.starts_with(prefix));
        if is_annotation && let Some(end) = rest.find(']') {
            text = &rest[end + 1..];
            continue;
        }
        description.push('[');
        text = &rest[1..];
    }
    description.push_str(text);
    description
}

fn assert_failure(output: &Output, code: &str, message: &str) {
    assert_eq!(
        output.status.code(),
        Some(if code == "cli.connection" { 8 } else { 1 })
    );
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_str(
        String::from_utf8_lossy(&output.stderr)
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(error["code"], code);
    assert!(error["detail"].as_str().unwrap().contains(message));
}

#[tokio::test]
async fn fresh_step_accepts_configured_twenty_minute_lifetime() {
    let fake = FakeServer::unauthenticated().await;
    let mut discovery = fake.default_discovery();
    discovery["limits"]["step"] = json!("20m");
    fake.mount_discovery(discovery).await;
    fake.seed_credentials(&fake.home.home());
    let mut saved = fake.credentials();
    saved["limits"]["step"] = json!("20m");
    fake.save_credentials(&saved);
    assert_long_step_accepted(&fake.home, &fake.url).await;
}

#[tokio::test]
async fn write_retries_keep_pending_keys_and_step_up_confirmed_writes() {
    let fake = FakeServer::start().await;
    assert_write_retries(&fake.home, &fake.url).await;
}

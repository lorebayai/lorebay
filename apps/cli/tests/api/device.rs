use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use serde_json::{Value, json};
use tokio::time::timeout;

use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, Server, WAIT, add_namespace, assert_json_error,
    assert_namespace_refusals, assert_private_credentials, assert_success, assert_usage,
    assert_usage_lines, body, list_items, output_args, reject_device_login,
};

#[tokio::test]
async fn login_device_saves_cli_sign_in_when_person_approves() {
    let server =
        Server::configured(json!({"sign_in": {"advanced": {"device": {"poll": "1s"}}}})).await;
    server.login().await;
    let previous = server.credentials();
    let other = add_namespace(&server);
    let path = server.home().join(CREDENTIALS_FILE);
    let marker = server.directory.path().join("browser-opened");
    let opener = server.directory.path().join("opener");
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
    assert_private_credentials(&server);
    assert_namespace_refusals(&server).await;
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
    let server =
        Server::configured(json!({"sign_in": {"advanced": {"device": {"poll": "1s"}}}})).await;
    let login = server.device_signing_in().await;
    server.decide_device(&login, "decline").await;
    assert_failure(&login.finish().await, "access_denied", "declined");
    assert!(!server.home().join(CREDENTIALS_FILE).exists());
}

#[tokio::test]
async fn login_device_fails_when_request_expires() {
    let server = Server::configured(json!({"sign_in": {"advanced": {"device":
        {"poll": "1s", "code": "2s"}}}}))
    .await;
    let login = server.device_signing_in().await;
    let output = login.finish().await;
    assert_failure(&output, "expired_token", "expired");
    let step = format!("`lorebay login --server {}` again", server.url);
    assert!(String::from_utf8_lossy(&output.stderr).contains(&step));
    assert!(!server.home().join(CREDENTIALS_FILE).exists());
}

#[tokio::test]
async fn login_device_preserves_cli_sign_in_when_new_sign_in_fails() {
    let server = Server::start().await;
    server.login().await;
    let before = fs::read(server.home().join(CREDENTIALS_FILE)).unwrap();
    for (answer, code, message) in [
        ("access_denied", "access_denied", "declined"),
        ("expired_token", "expired_token", "expired"),
        ("namespace_missing", "cli.connection", "invalid response"),
        ("namespace_empty", "cli.connection", "invalid response"),
        ("namespace_id_missing", "cli.connection", "invalid response"),
        ("namespace_id_empty", "cli.connection", "invalid response"),
    ] {
        assert_failure(&reject_device_login(&server, answer).await, code, message);
        assert!(fs::read(server.home().join(CREDENTIALS_FILE)).unwrap() == before);
        assert_success(&server.run(&["agent", "list"]).await);
    }
}

#[tokio::test]
async fn login_device_succeeds_when_no_browser_is_also_given() {
    let server = Server::start().await;
    let login = DeviceSigningIn::start(
        server
            .cli(&[
                "login",
                "--server",
                &server.url,
                "--device",
                "--no-browser",
                "--json",
            ])
            .spawn()
            .unwrap(),
    )
    .await;
    server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn login_uses_home_directory_when_override_is_absent() {
    let server =
        Server::configured(json!({"sign_in": {"advanced": {"device": {"poll": "1s"}}}})).await;
    let child = server
        .cli(&["login", "--server", &server.url, "--device"])
        .env_remove("LOREBAY_HOME")
        .spawn()
        .unwrap();
    let login = DeviceSigningIn::start(child).await;
    server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    let path = server
        .directory
        .path()
        .join("home/.lorebay")
        .join(CREDENTIALS_FILE);
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(server.directory.path().join("home/.lorebay"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert!(!server.home().exists());
    let output = timeout(
        WAIT,
        server
            .cli(&["agent", "list"])
            .env_remove("LOREBAY_HOME")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_success(&output);
}

#[tokio::test]
async fn login_preserves_permissions_when_credentials_directory_exists() {
    let server = Server::start().await;
    fs::create_dir(server.home()).unwrap();
    fs::set_permissions(server.home(), fs::Permissions::from_mode(0o750)).unwrap();
    server.login().await;
    assert_eq!(
        fs::metadata(server.home()).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(
        fs::metadata(server.home().join(CREDENTIALS_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn login_fails_when_server_is_plain_http_outside_loopback() {
    let server = Server::start().await;
    for address in [
        "http://example.com",
        "http://192.168.1.1",
        "http://[::2]",
        "ftp://localhost",
    ] {
        let output = server
            .run(&["login", "--server", address, "--device", "--json"])
            .await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "cli.usage");
        assert!(!server.home().join(CREDENTIALS_FILE).exists());
    }
}

#[tokio::test]
async fn help_and_usage_use_documented_exit_codes() {
    let server = Server::start().await;
    assert_command_help_documented(&server).await;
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
        let output = server.run(&arguments).await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        if arguments.contains(&"--json") {
            let error: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(error["code"], "cli.usage");
        } else {
            assert_usage_lines(&server, &arguments, &output).await;
        }
    }
    assert_records_need_sign_in(&server).await;
    let unsupported = server.run(&["extension", "--json"]).await;
    assert_eq!(unsupported.status.code(), Some(7));
    let error: Value = serde_json::from_slice(&unsupported.stderr).unwrap();
    assert_eq!(error["exit_code"], 7);
    assert_eq!(error["code"], "server.feature_unsupported");
    assert!(!server.home().exists());
    assert_version_preserves_credentials(&server).await;
}

async fn assert_records_need_sign_in(server: &Server) {
    for arguments in [
        &["knowledge", "show", "K-1"][..],
        &["request", "show", "R-1"],
        &["file", "download", "F-1"],
        &["open", "T-1"],
        &["task", "outline", "T-1", "--revision", "-m-revision"],
        &["task", "list", "--after", "-cursor"],
        &["task", "show", "T-1", "--results", "--after", "--c"],
    ] {
        let output = server.run(&output_args("json", arguments)).await;
        assert_json_error(&output, 3, "cli.login_required");
    }
}

const HELP_COMMANDS: &[&[&str]] = &[
    &[],
    &["--help"],
    &["feed", "--help"],
    &["feed", "list", "--help"],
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

#[expect(
    clippy::unwrap_used,
    reason = "The scenario owns its temporary credentials file."
)]
async fn assert_version_preserves_credentials(server: &Server) {
    let home = server.home();
    let credentials = home.join(CREDENTIALS_FILE);
    let invalid = b"invalid credentials";
    fs::create_dir(home).unwrap();
    fs::write(&credentials, invalid).unwrap();
    fs::set_permissions(&credentials, fs::Permissions::from_mode(0o644)).unwrap();

    let version = server.run(&["--version"]).await;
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

#[expect(
    clippy::unwrap_used,
    reason = "The scenario reads the command help and usage problem."
)]
async fn assert_command_help_documented(server: &Server) {
    for group in ["request", "knowledge"] {
        let output = server.run(&[group, "--help"]).await;
        assert_success(&output);
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("decline"));
        assert!(!help.contains("reject"));
    }
    let removed = server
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
        let output = server.run(arguments).await;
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

#[expect(
    clippy::unwrap_used,
    reason = "The executable scenario must return a complete error object."
)]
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

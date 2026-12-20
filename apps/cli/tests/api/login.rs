use std::fs;
use std::os::unix::fs::PermissionsExt;

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, Server, assert_private_credentials, assert_success, body,
    list_items,
};

#[tokio::test]
async fn login_saves_cli_sign_in_when_person_approves() {
    for api_host in ["127.0.0.1", "localhost"] {
        let server = Server::configured(
            json!({"bases": {"api": format!("http://{api_host}:0/v2"), "mcp": "http://127.0.0.2:7432/mcp"}}),
        )
        .await;
        let input = if api_host == "localhost" {
            server.url.clone()
        } else {
            format!("{}/v2", server.url)
        };
        let login = DeviceSigningIn::start(
            server
                .cli(&["login", "--server", &input, "--no-browser", "--json"])
                .spawn()
                .unwrap(),
        )
        .await;
        assert_eq!(login.link.path(), "/sign-in/code");
        server.decide_device(&login, "confirm").await;
        let output = login.finish().await;
        assert_success(&output);
        assert_eq!(body(&output), json!({"detail": "Signed in."}));
        assert_private_credentials(&server);
        let credentials = server.credentials();
        let api = format!("{}/v2", server.url.replace("127.0.0.1", api_host));
        assert_eq!(credentials["bases"]["web"], server.url);
        assert_eq!(credentials["bases"]["api"], api);
        assert!(!api.contains(":0"));
        assert_eq!(credentials["namespace"], "team");
        assert_eq!(credentials["bases"]["mcp"], "http://127.0.0.2:7432/mcp");
        let later = server.run(&["agent", "list", "--json"]).await;
        assert_success(&later);
        assert!(list_items(&later).is_empty());
        for output in [&output, &later] {
            for key in ["access_token", "refresh_token"] {
                let secret = credentials[key].as_str().unwrap();
                assert!(!String::from_utf8_lossy(&output.stdout).contains(secret));
                assert!(!String::from_utf8_lossy(&output.stderr).contains(secret));
            }
        }
        assert_sign_in_names_host(&server, credentials["access_token"].as_str()).await;
    }
}

async fn assert_sign_in_names_host(server: &Server, access: Option<&str>) {
    server
        .internal_json(Method::DELETE, "/v1/sign-in", Value::Null, access)
        .await;
    let ended = server.run(&["agent", "list", "--json"]).await;
    let problem: Value = serde_json::from_slice(&ended.stderr).unwrap_or_default();
    let detail = problem["detail"].as_str().unwrap_or_default();
    let host = whoami::hostname().unwrap_or_default();
    let host = host.trim();
    let bounded: String = host.chars().take(100).collect();
    let expected = if host.is_empty()
        || host
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        "Lorebay CLI"
    } else {
        bounded.trim_end()
    };
    let expected = format!("This CLI's sign-in ended: {expected} was signed out.");
    assert!(detail.starts_with(&expected));
}

#[tokio::test]
async fn login_preserves_cli_sign_in_when_new_sign_in_fails() {
    let server = Server::start().await;
    server.login().await;
    let before = fs::read(server.home().join(CREDENTIALS_FILE)).unwrap();
    let login = DeviceSigningIn::start(
        server
            .cli(&["login", "--server", &server.url, "--no-browser"])
            .spawn()
            .unwrap(),
    )
    .await;
    server.decide_device(&login, "decline").await;
    assert_eq!(login.finish().await.status.code(), Some(1));
    assert!(before == fs::read(server.home().join(CREDENTIALS_FILE)).unwrap());
    assert_success(&server.run(&["agent", "list"]).await);
    let second = Server::start().await;
    let login = DeviceSigningIn::start(
        server
            .cli(&["login", "--server", &second.url, "--no-browser", "--json"])
            .spawn()
            .unwrap(),
    )
    .await;
    second.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    let saved: Value =
        serde_json::from_slice(&fs::read(server.home().join(CREDENTIALS_FILE)).unwrap()).unwrap();
    assert_eq!(saved["current_server"], format!("{}/api", second.url));
    assert_eq!(saved["sign_ins"].as_array().unwrap().len(), 2);
    second.agent("Second server").await;
    let selected = server.run(&["agent", "list", "--json"]).await;
    assert_success(&selected);
    assert_eq!(list_items(&selected)[0]["name"], "Second server");
}

#[tokio::test]
async fn login_continues_when_browser_cannot_open() {
    let server = Server::start().await;
    let login = DeviceSigningIn::start(
        server
            .cli(&["login", "--server", &server.url])
            .spawn()
            .unwrap(),
    )
    .await;
    server.decide_device(&login, "confirm").await;
    let output = login.finish().await;
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stderr).contains("Open the printed link"));
}

#[tokio::test]
async fn login_opens_browser_unless_no_browser_is_given() {
    let server = Server::start().await;
    let opener = server.directory.path().join("browser");
    fs::write(&opener, "#!/bin/sh\nprintf '%s' \"$1\" > opened-url\n").unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).unwrap();
    for no_browser in [false, true] {
        let mut arguments = vec!["login", "--server", &server.url];
        if no_browser {
            arguments.extend(["--no-browser", "--device"]);
        }
        let child = server
            .cli(&arguments)
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        let login = DeviceSigningIn::start(child).await;
        server.decide_device(&login, "confirm").await;
        let expected_link = login.complete.to_string();
        assert_success(&login.finish().await);
        let opened = server.directory.path().join("opened-url");
        if no_browser {
            assert!(!opened.exists());
        } else {
            assert_eq!(fs::read_to_string(&opened).unwrap(), expected_link);
            fs::remove_file(opened).unwrap();
        }
    }
}

#[tokio::test]
async fn login_completes_while_browser_launcher_waits() {
    let server = Server::start().await;
    let opener = server.directory.path().join("lynx");
    fs::write(&opener, "#!/bin/sh\nexec /bin/sleep 5\n").unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).unwrap();
    let child = server
        .cli(&["login", "--server", &server.url])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    let login = DeviceSigningIn::start(child).await;
    server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
    assert_success(&server.run(&["agent", "list"]).await);
}

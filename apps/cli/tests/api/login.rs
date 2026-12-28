use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Output, Stdio};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use crate::network::{HOLD_SIGN_IN_END, Proxy, REFUSE_SIGN_IN_END};
use std::sync::atomic::Ordering;

use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, Server, WAIT, api, assert_private_credentials,
    assert_success, body, expected_device_name, list_items,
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
        assert_signed_in_as(&server, &output).await;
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

async fn assert_signed_in_as(server: &Server, output: &Output) {
    let host = server.url.trim_start_matches("http://");
    let person = body(&server.run(&["profile", "show", "--json"]).await)["name"].clone();
    let namespace = server.run(&["namespace", "show", "team", "--json"]).await;
    let namespace = body(&namespace)["name"].clone();
    let device = expected_device_name();
    let person = person.as_str().unwrap_or_default();
    let namespace = namespace.as_str().unwrap_or_default();
    let detail = format!("Signed in to {host} as {person} in {namespace} · CLI sign-in {device}");
    assert_eq!(
        body(output),
        json!({"server": host, "person": person, "namespace": namespace, "device": device, "detail": detail})
    );
}

#[tokio::test]
async fn login_signs_in_to_last_server_or_asked_one_when_server_is_omitted() {
    let server = Server::start().await;
    for answer in ["", "  \n", "http://example.com\n"] {
        let mut child = server
            .cli(&["login", "--no-browser", "--json"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(answer.as_bytes()).await.unwrap();
        drop(stdin);
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{answer:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        let error = stderr.strip_prefix("Server address:\n").unwrap();
        if answer.trim().is_empty() {
            let error: Value = serde_json::from_str(error).unwrap();
            assert_eq!(error["code"], "cli.usage");
        }
    }

    let mut child = server
        .cli(&["login", "--no-browser"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let answer = format!(" {} \n", server.url);
    stdin.write_all(answer.as_bytes()).await.unwrap();
    drop(stdin);
    // `DeviceSigningIn` reads from the device code on, so take the prompt off first.
    let stderr = child.stderr.as_mut().unwrap();
    let mut prompt = [0; "Server address:\n".len()];
    timeout(WAIT, stderr.read_exact(&mut prompt))
        .await
        .unwrap()
        .unwrap();
    let login = DeviceSigningIn::start(child).await;
    server.decide_device(&login, "confirm").await;
    let output = login.finish().await;
    assert_success(&output);
    let line = String::from_utf8_lossy(&output.stdout);
    let host = server.url.trim_start_matches("http://");
    assert!(
        line.starts_with(&format!("Signed in to {host} as ")),
        "{line}"
    );

    assert_success(&server.run(&["logout"]).await);
    let login =
        DeviceSigningIn::start(server.cli(&["login", "--no-browser"]).spawn().unwrap()).await;
    assert_eq!(login.link.origin().ascii_serialization(), server.url);
    server.decide_device(&login, "confirm").await;
    assert_success(&login.finish().await);
}

async fn assert_sign_in_names_host(server: &Server, access: Option<&str>) {
    server
        .internal_json(Method::DELETE, "/v1/sign-in", Value::Null, access)
        .await;
    let ended = server.run(&["agent", "list", "--json"]).await;
    let problem: Value = serde_json::from_slice(&ended.stderr).unwrap_or_default();
    let detail = problem["detail"].as_str().unwrap_or_default();
    let expected = format!(
        "This CLI's sign-in ended: {} was signed out.",
        expected_device_name()
    );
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
    assert_eq!(saved["current"]["server"], format!("{}/api", second.url));
    assert_eq!(saved["sign_ins"].as_array().unwrap().len(), 2);
    second.agent("Second server").await;
    let selected = server.run(&["agent", "list", "--json"]).await;
    assert_success(&selected);
    assert_eq!(list_items(&selected)[0]["name"], "Second server");
}

#[tokio::test]
async fn login_includes_namespace_in_verification_link() {
    let server = Server::start().await;
    let args = [
        "login",
        "--server",
        &server.url,
        "--namespace",
        "team",
        "--no-browser",
    ];
    let login = DeviceSigningIn::start(server.cli(&args).spawn().unwrap()).await;
    assert_eq!(login.link.path(), "/sign-in/code");
    let picked = login
        .complete
        .query_pairs()
        .find(|(key, _)| key == "namespace");
    assert_eq!(
        picked.map(|(_, value)| value.into_owned()).as_deref(),
        Some("team")
    );
    server.decide_device(&login, "decline").await;
    assert_eq!(login.finish().await.status.code(), Some(1));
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

#[tokio::test]
async fn login_ends_only_replaced_sign_in() {
    let server = Server::start().await;
    server.login().await;
    let other_device = server.credentials();
    forget_sign_ins(&server);
    server.login().await;
    let first = server.credentials();

    server.login().await;

    assert_eq!(whoami(&first).await, StatusCode::UNAUTHORIZED);
    assert_eq!(whoami(&other_device).await, StatusCode::OK);
}

#[tokio::test]
async fn login_ends_replaced_sign_in_when_org_address_changed() {
    let server = Server::start().await;
    server.login().await;
    let mut renamed = server.credentials();
    renamed["namespace"] = json!("old-address");
    server.save_credentials(&renamed);

    server.login().await;

    assert_eq!(whoami(&renamed).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_keeps_sign_in_of_another_org_under_same_address() {
    let server = Server::start().await;
    server.login().await;
    let mut other_org = server.credentials();
    other_org["namespace_id"] = json!("0190a1b2-0000-7000-8000-000000000000");
    server.save_credentials(&other_org);

    server.login().await;

    assert_eq!(whoami(&other_org).await, StatusCode::OK);
    assert_success(&server.run(&["agent", "list"]).await);
}

#[tokio::test]
async fn login_succeeds_when_replaced_sign_in_cannot_be_ended() {
    let server = Server::start().await;
    server.login().await;
    let mut unreachable = server.credentials();
    unreachable["expires_at"] = json!(0);
    unreachable["token_endpoint"] = json!("https://elsewhere.invalid/token");
    server.save_credentials(&unreachable);

    let output = server.login().await;

    assert!(String::from_utf8_lossy(&output.stderr).contains(
        "The earlier sign-in on this device couldn't be ended. Sign it out in Settings, under Tokens."
    ));
    assert_ne!(server.credentials()["id"], unreachable["id"]);
}

#[tokio::test]
async fn login_warns_when_server_refuses_to_end_refreshed_sign_in() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.fault.store(REFUSE_SIGN_IN_END, Ordering::SeqCst);

    let login = proxy.device_login().await;
    proxy.server.decide_device(&login, "confirm").await;
    let output = login.finish().await;

    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stderr).contains("couldn't be ended"));
}

#[tokio::test]
async fn login_prints_result_before_replaced_sign_in_is_ended() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    proxy.fault.store(HOLD_SIGN_IN_END, Ordering::SeqCst);
    let child = proxy
        .server
        .cli(&["login", "--device", "--no-browser", "--json"])
        .env("LOREBAY_END_SIGN_IN_TIMEOUT_SECONDS", "60")
        .spawn()
        .unwrap();
    let mut login = DeviceSigningIn::start(child).await;
    proxy.server.decide_device(&login, "confirm").await;

    let result = login.result_line().await;

    assert!(result.contains("Signed in to "), "{result}");
    proxy.release_pin_lookup.notify_one();
    assert_success(&login.finish().await);
}

#[tokio::test]
async fn login_ends_new_sign_in_when_it_cannot_be_saved() {
    let server = Server::start().await;
    server.login().await;
    let previous = server.credentials();
    let folder = server.home().join(CREDENTIALS_FILE);
    let folder = folder.parent().unwrap_or(&folder);
    let child = server
        .cli(&["login", "--server", &server.url, "--device", "--no-browser"])
        .spawn()
        .unwrap();
    let login = DeviceSigningIn::start(child).await;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
    server.decide_device(&login, "confirm").await;

    let output = login.finish().await;

    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!output.status.success());
    let failure = String::from_utf8_lossy(&output.stderr);
    assert!(failure.contains("was ended again"), "{failure}");
    assert_eq!(server.credentials()["id"], previous["id"]);
}

fn forget_sign_ins(server: &Server) {
    let _ = fs::remove_file(server.home().join(CREDENTIALS_FILE));
}

async fn whoami(sign_in: &Value) -> StatusCode {
    let base = sign_in["bases"]["api"].as_str().unwrap_or_default();
    let url = format!("{base}{}", api("/namespaces/team"));
    let token = sign_in["access_token"].as_str().unwrap_or_default();
    let request = reqwest::Client::new().get(url).bearer_auth(token);
    let response = request.send().await;
    response.map_or(StatusCode::SERVICE_UNAVAILABLE, |response| {
        response.status()
    })
}

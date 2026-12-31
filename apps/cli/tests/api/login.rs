use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    CREDENTIALS_FILE, DeviceSigningIn, FakeServer, Server, assert_private_credentials,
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
        assert_private_credentials(&server.cli_home);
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
    let first = FakeServer::start().await;
    let before = fs::read(first.home.home().join(CREDENTIALS_FILE)).unwrap();
    first
        .mount_json(
            "POST",
            "/api/oauth/device",
            200,
            json!({
                "device_code": "dev-decline",
                "user_code": "DECL-1234",
                "verification_uri": format!("{}/sign-in/code", first.url),
                "verification_uri_complete": format!("{}/sign-in/code?code=DECL-1234", first.url),
                "expires_in": 600,
                "interval": 1,
            }),
        )
        .await;
    first
        .mount_json(
            "POST",
            "/api/oauth/token",
            400,
            json!({"error": "access_denied", "error_description": "Declined."}),
        )
        .await;
    let failed = first
        .run(&["login", "--server", &first.url, "--no-browser"])
        .await;
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(
        before,
        fs::read(first.home.home().join(CREDENTIALS_FILE)).unwrap()
    );

    let second = FakeServer::unauthenticated().await;
    second
        .mount_device_login("team", &second.namespace_id, "second-tok")
        .await;
    second
        .mount_json(
            "GET",
            &format!("/api/v1/namespaces/{}/agents", second.namespace_id),
            200,
            json!({"items": [{"id": uuid::Uuid::now_v7(), "name": "Second server"}], "next_cursor": null}),
        )
        .await;
    assert_success(
        &first
            .run(&["login", "--server", &second.url, "--no-browser", "--json"])
            .await,
    );
    let saved: Value =
        serde_json::from_slice(&fs::read(first.home.home().join(CREDENTIALS_FILE)).unwrap())
            .unwrap();
    assert_eq!(saved["current"]["server"], format!("{}/api", second.url));
    assert_eq!(saved["sign_ins"].as_array().unwrap().len(), 2);
    let selected = first.run(&["agent", "list", "--json"]).await;
    assert_success(&selected);
    assert_eq!(list_items(&selected)[0]["name"], "Second server");
}

#[tokio::test]
async fn login_includes_namespace_in_verification_link() {
    let fake = FakeServer::unauthenticated().await;
    fake.mount_json(
        "POST",
        "/api/oauth/device",
        200,
        json!({
            "device_code": "dev-ns",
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
        json!({"error": "access_denied", "error_description": "Declined."}),
    )
    .await;
    let args = [
        "login",
        "--server",
        &fake.url,
        "--namespace",
        "team",
        "--no-browser",
    ];
    let login = DeviceSigningIn::start(fake.cli(&args).spawn().unwrap()).await;
    assert_eq!(login.link.path(), "/sign-in/code");
    let picked = login
        .complete
        .query_pairs()
        .find(|(key, _)| key == "namespace");
    assert_eq!(
        picked.map(|(_, value)| value.into_owned()).as_deref(),
        Some("team")
    );
    assert_eq!(login.finish().await.status.code(), Some(1));
}

#[tokio::test]
async fn login_ends_only_replaced_sign_in() {
    let fake = FakeServer::start().await;
    let mut kept = fake.credentials();
    kept["id"] = json!(Uuid::now_v7());
    kept["namespace"] = json!("personal");
    kept["namespace_id"] = json!(Uuid::now_v7());
    kept["access_token"] = json!("personal-access-token");
    kept["refresh_token"] = json!("personal-refresh-token");
    let team = fake.credentials();
    fs::write(
        fake.home.home().join(CREDENTIALS_FILE),
        json!({
            "current": {"server": team["bases"]["api"], "namespace": fake.namespace_id},
            "sign_ins": [team, kept],
        })
        .to_string(),
    )
    .unwrap();
    fake.mount_device_login("team", &fake.namespace_id, "new-tok")
        .await;
    assert_success(
        &fake
            .run(&["login", "--server", &fake.url, "--device", "--no-browser"])
            .await,
    );
    let requests = fake.server.received_requests().await.unwrap();
    let deletes: Vec<_> = requests
        .iter()
        .filter(|req| req.method.as_str() == "DELETE" && req.url.path() == "/api/v1/sign-in")
        .collect();
    assert_eq!(deletes.len(), 1);
    assert_eq!(
        deletes[0].headers.get("authorization").unwrap().to_str().unwrap(),
        "Bearer fake-access-token"
    );
    let saved: Value =
        serde_json::from_slice(&fs::read(fake.home.home().join(CREDENTIALS_FILE)).unwrap())
            .unwrap();
    let sign_ins = saved["sign_ins"].as_array().unwrap();
    assert_eq!(sign_ins.len(), 2);
    assert!(sign_ins.iter().any(|entry| entry["access_token"] == "personal-access-token"));
}

#[tokio::test]
async fn login_ends_replaced_sign_in_when_org_address_changed() {
    let fake = FakeServer::start().await;
    let mut renamed = fake.credentials();
    renamed["namespace"] = json!("old-address");
    fake.save_credentials(&renamed);
    Mock::given(method("DELETE"))
        .and(path("/api/v1/sign-in"))
        .and(header("authorization", "Bearer fake-access-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&fake.server)
        .await;
    fake.mount_device_login("team", &fake.namespace_id, "new-tok")
        .await;

    assert_success(
        &fake
            .run(&["login", "--server", &fake.url, "--device", "--no-browser"])
            .await,
    );
}

#[tokio::test]
async fn login_ends_new_sign_in_when_it_cannot_be_saved() {
    let fake = FakeServer::start().await;
    let previous = fake.credentials();
    Mock::given(method("POST"))
        .and(path("/api/oauth/token"))
        .and(body_string_contains("refresh-unsaved-new-tok"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/sign-in"))
        .and(header("authorization", "Bearer unsaved-new-tok"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&fake.server)
        .await;
    fake.mount_device_login("team", &fake.namespace_id, "unsaved-new-tok")
        .await;
    let folder = fake.home.home();
    let child = fake
        .cli(&["login", "--server", &fake.url, "--device", "--no-browser"])
        .spawn()
        .unwrap();
    let login = DeviceSigningIn::start(child).await;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();

    let output = login.finish().await;

    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!output.status.success());
    let failure = String::from_utf8_lossy(&output.stderr);
    assert!(failure.contains("was ended again"), "{failure}");
    assert_eq!(fake.credentials()["id"], previous["id"]);
}

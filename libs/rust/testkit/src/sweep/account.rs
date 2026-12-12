use anyhow::{Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::fixture::TwoTenants;
use crate::start::{AuthKind, RunningServer, TokenHandle};

use super::routes::{Target, problem, read};
use super::{Ledger, record, text};

pub async fn accounts(
    server: &RunningServer,
    fixture: &TwoTenants,
    ledger: &mut Ledger,
) -> Result<()> {
    let alice_before = read(server, "/v1/me/profile", &fixture.alice.browser).await?;
    profiles(server, fixture).await?;
    record(ledger, "GET", "/v1/me/profile");
    record(ledger, "GET", "/v1/namespaces");
    let response = server
        .request(
            Method::POST,
            "/v1/me/username/accept",
            Some(&fixture.bob.browser),
        )
        .json(&json!({"username":fixture.alice.username}))
        .send()
        .await?;
    problem(response, StatusCode::CONFLICT, "tenant.slug_taken").await?;
    ensure!(
        read(server, "/v1/me/profile", &fixture.alice.browser).await? == alice_before,
        "username collision changed Alice"
    );
    record(ledger, "POST", "/v1/me/username/accept");
    let response = server
        .request(Method::POST, "/v1/me/sessions", Some(&fixture.bob.browser))
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"hosted"}))
        .send()
        .await?;
    ensure!(response.status() == StatusCode::OK, "hosted session replay");
    let response = server
        .request(Method::POST, "/v1/me/sessions", None)
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"password", "login":"alice", "password":"foreign-invalid-password"}))
        .send()
        .await?;
    problem(response, StatusCode::UNAUTHORIZED, "sign_in.failed").await?;
    record(ledger, "POST", "/v1/me/sessions");
    let response = server
        .request(Method::GET, "/v1/me/setup-links/by-code?code=unknown", None)
        .send()
        .await?;
    problem(response, StatusCode::CONFLICT, "setup_link.not_offered").await?;
    record(ledger, "GET", "/v1/me/setup-links/by-code");
    device(server, fixture, ledger).await?;
    password_sessions(server, ledger).await
}

async fn profiles(server: &RunningServer, fixture: &TwoTenants) -> Result<()> {
    for person in [&fixture.alice, &fixture.bob, &fixture.carol] {
        let cli = server
            .host
            .mint_token(person, &person.personal, AuthKind::CliDevice)
            .await?;
        for token in [&person.browser, &cli] {
            let profile = read(server, "/v1/me/profile", token).await?;
            ensure!(
                profile["id"] == person.account_id && profile["username"] == person.username,
                "foreign profile returned"
            );
            let page = read(server, "/v1/namespaces", token).await?;
            let expected = if person.account_id != fixture.carol.account_id {
                fixture.org_a.as_ref()
            } else {
                None
            };
            let mut ids: Vec<_> = page["items"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("namespace items"))?
                .iter()
                .map(|item| text(item, "id").map(str::to_owned))
                .collect::<Result<_>>()?;
            ids.sort();
            let mut expected = expected
                .map(|org| vec![org.id.clone(), person.personal.id.clone()])
                .unwrap_or_else(|| vec![person.personal.id.clone()]);
            expected.sort();
            ensure!(ids == expected, "namespace list leaked or lost memberships");
        }
    }
    Ok(())
}

const DEVICE: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const PASSWORD: &str = "correct horse battery staple";

async fn device(server: &RunningServer, fixture: &TwoTenants, ledger: &mut Ledger) -> Result<()> {
    let pending = device_request(server).await?;
    let path = format!("/v1/me/device-requests/{}", text(&pending, "user_code")?);
    let details = read(server, &path, &fixture.alice.browser).await?;
    ensure!(
        details["namespaces"].as_array().is_some(),
        "device namespaces"
    );
    let response = server
        .request(Method::POST, &path, Some(&fixture.alice.browser))
        .json(&json!({"decision":"confirm", "namespace":fixture.personal_a.slug}))
        .send()
        .await?;
    ensure!(
        response.status() == StatusCode::OK,
        "device approval failed"
    );
    for method in [Method::GET, Method::POST] {
        let response = server
            .request(method.clone(), &path, Some(&fixture.bob.browser))
            .json(&json!({"decision":"confirm", "namespace":fixture.personal_b.slug}))
            .send()
            .await?;
        problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
        record(
            ledger,
            method.as_str(),
            "/v1/me/device-requests/{user_code}",
        );
    }
    let tokens: Value = server
        .client
        .post(format!("{}/token", server.oauth))
        .form(&[
            ("client_id", "lorebay-cli"),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", text(&pending, "device_code")?),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let token = TokenHandle::builder()
        .kind(AuthKind::CliDevice)
        .bearer(text(&tokens, "access_token")?)
        .build();
    ensure!(
        read(server, "/v1/me/profile", &token).await?["id"] == fixture.alice.account_id,
        "device ownership changed"
    );
    record(ledger, "POST", "/oauth/device");
    record(ledger, "POST", "/oauth/token");
    Ok(())
}

async fn password_sessions(server: &RunningServer, ledger: &mut Ledger) -> Result<()> {
    let alice = password_session(server, "alice").await?;
    let bob = password_session(server, "bob").await?;
    let token = TokenHandle::builder()
        .kind(AuthKind::BrowserSession)
        .bearer(text(&alice, "access_token")?)
        .build();
    let alice_before = read(server, "/v1/me/profile", &token).await?;
    let refreshed: Value = server
        .request(Method::POST, "/v1/sign-in/refresh", None)
        .json(&json!({"refresh_token":bob["refresh_token"]}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let bob_token = TokenHandle::builder()
        .kind(AuthKind::BrowserSession)
        .bearer(text(&refreshed, "access_token")?)
        .build();
    ensure!(
        read(server, "/v1/me/profile", &bob_token).await?["id"] != alice_before["id"],
        "refresh switched accounts"
    );
    ensure!(
        server
            .request(Method::DELETE, "/v1/sign-in", Some(&bob_token))
            .send()
            .await?
            .status()
            == StatusCode::OK,
        "logout failed"
    );
    ensure!(
        read(server, "/v1/me/profile", &token).await? == alice_before,
        "Bob session changes ended Alice"
    );
    record(ledger, "POST", "/v1/sign-in/refresh");
    record(ledger, "DELETE", "/v1/sign-in");
    Ok(())
}

async fn password_session(server: &RunningServer, login: &str) -> Result<Value> {
    let response = server
        .request(Method::POST, "/v1/me/sessions", None)
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"password", "login":login, "password":PASSWORD}))
        .send()
        .await?;
    let status = response.status();
    let body = response.json().await?;
    ensure!(
        status == StatusCode::CREATED,
        "password session {login}: {status} {body}"
    );
    Ok(body)
}

pub async fn shared_org(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
) -> Result<()> {
    let base = format!(
        "/v1/namespaces/{}/spaces/{}",
        target.namespace.slug,
        text(&target.space, "slug")?
    );
    let response = server
        .request(
            Method::POST,
            &format!("{base}/members"),
            Some(&fixture.alice.browser),
        )
        .json(&json!({"person":fixture.bob.username, "role":"contributor"}))
        .send()
        .await?;
    ensure!(
        response.status() == StatusCode::CREATED,
        "add Bob shared-org member"
    );
    ensure!(
        read(server, &base, &fixture.bob.browser).await?["id"] == target.space["id"],
        "Bob must access shared org"
    );
    let path = format!("/v1/namespaces/{}/agents", target.namespace.slug);
    let before = read(server, &path, &fixture.alice.browser).await?;
    let bob = read(server, &path, &fixture.bob.browser).await?;
    ensure!(
        bob["items"].as_array().is_some_and(Vec::is_empty),
        "Bob listed Alice's agents"
    );
    let path = target.path("/v1/namespaces/{namespace}/agents/{agent}/disconnect")?;
    let response = server
        .request(Method::POST, &path, Some(&fixture.bob.browser))
        .json(&json!({}))
        .send()
        .await?;
    problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
    let path = format!("/v1/namespaces/{}/agents", target.namespace.slug);
    ensure!(
        read(server, &path, &fixture.alice.browser).await? == before,
        "Bob disconnected Alice's agent"
    );
    let cli = server
        .host
        .mint_token(&fixture.bob, &target.namespace, AuthKind::CliDevice)
        .await?;
    ensure!(
        read(server, &base, &cli).await?["id"] == target.space["id"],
        "selected org CLI cannot access shared space"
    );
    Ok(())
}

async fn device_request(server: &RunningServer) -> Result<Value> {
    Ok(server
        .client
        .post(format!("{}/device", server.oauth))
        .form(&[("client_id", "lorebay-cli")])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

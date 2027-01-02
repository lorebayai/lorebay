use std::iter::once;

use anyhow::{Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::TwoTenants;
use crate::{AuthKind, OrgHandle, PersonHandle, RunningServer, TokenHandle};

use super::routes::{Target, discovery, problem, read};
use super::{Ledger, record, text};

pub async fn accounts(
    server: &RunningServer,
    fixture: &TwoTenants,
    carol_org: Option<&OrgHandle>,
    ledger: &mut Ledger,
) -> Result<()> {
    let alice_before = read(server, "/v1/me/profile", &fixture.alice.browser).await?;
    profile_sessions(server, fixture, ledger).await?;
    let (alice_cli, bob_cli, carol_cli) = profiles(server, fixture, carol_org).await?;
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
    let advertised = discovery(server).await?;
    if advertised["capabilities"]["sign_in_methods"]["password"] == true {
        let response = server
            .request(Method::POST, "/v1/me/sessions", None)
            .header("Lorebay-Device", DEVICE)
            .json(&json!({"method":"password",
                "login":fixture.alice.username, "password":"foreign-invalid-password"}))
            .send()
            .await?;
        let (status, code) = if advertised["capabilities"]["bot_check"].is_null() {
            (StatusCode::UNAUTHORIZED, "sign_in.failed")
        } else {
            (StatusCode::UNPROCESSABLE_ENTITY, "bot_check.failed")
        };
        problem(response, status, code).await?;
    }
    ensure!(
        read(server, "/v1/me/profile", &fixture.alice.browser).await? == alice_before,
        "session probes changed Alice"
    );
    record(ledger, "POST", "/v1/me/sessions");
    signed_out_routes(server, ledger, &advertised).await?;
    confirm_link_boundary(server, &alice_cli, ledger).await?;
    device(server, fixture, ledger).await?;
    cli_step_boundaries(server, &fixture.alice.browser, &alice_cli, ledger).await?;
    server_account_boundary(server, ledger, &advertised, &carol_cli, &fixture.alice).await?;
    notification_settings(server, fixture, &alice_cli, ledger).await?;
    account_delete_boundary(server, &fixture.bob.browser, &bob_cli, ledger).await?;
    cli_sessions(server, fixture, alice_cli, bob_cli, ledger).await
}

async fn signed_out_routes(
    server: &RunningServer,
    ledger: &mut Ledger,
    advertised: &Value,
) -> Result<()> {
    let response = server
        .request(Method::POST, "/v1/me/account", None)
        .header("Content-Type", "application/json")
        .body("{")
        .send()
        .await?;
    problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await?;
    record(ledger, "POST", "/v1/me/account");
    if advertised["surfaces"].as_array().is_some_and(|surfaces| {
        ["sign_in", "sign_up", "recovery"]
            .iter()
            .any(|surface| surfaces.contains(&json!(surface)))
    }) {
        let response = server
            .request(Method::POST, "/v1/me/bot-checks", None)
            .json(&json!({}))
            .send()
            .await?;
        if advertised["capabilities"]["bot_check"].is_null() {
            ensure!(response.status() == StatusCode::OK, "bot checks are off");
            ensure!(
                response.json::<Value>().await? == json!({"outcome":"done"}),
                "bot check completed"
            );
        } else {
            problem(
                response,
                StatusCode::UNPROCESSABLE_ENTITY,
                "bot_check.failed",
            )
            .await?;
        }
        record(ledger, "POST", "/v1/me/bot-checks");
    }
    recovery_link(server, advertised).await?;
    record(ledger, "POST", "/v1/me/recovery-links");
    recovery_link_state(server, advertised).await?;
    record(ledger, "POST", "/v1/me/recovery-links/state");
    confirmation_link(server).await?;
    record(ledger, "POST", "/v1/me/account/confirmation-links");
    email_change_link(server, "/v1/me/email-changes/state").await?;
    record(ledger, "POST", "/v1/me/email-changes/state");
    email_change_link(server, "/v1/me/email-changes/confirm").await?;
    record(ledger, "POST", "/v1/me/email-changes/confirm");
    sign_in_attempts(server, ledger, advertised).await?;
    let response = server
        .request(Method::GET, "/v1/me/setup-links/by-code?code=unknown", None)
        .send()
        .await?;
    let (status, code) = server.host.setup_links().refusal();
    problem(response, status, code).await?;
    record(ledger, "GET", "/v1/me/setup-links/by-code");
    Ok(())
}

async fn email_change_link(server: &RunningServer, path: &str) -> Result<()> {
    let response = server
        .request(Method::POST, path, None)
        .json(&json!({"code":"unknown"}))
        .send()
        .await?;
    let (status, code) = if response.status() == StatusCode::NOT_IMPLEMENTED {
        (StatusCode::NOT_IMPLEMENTED, "server.feature_unsupported")
    } else {
        (StatusCode::NOT_FOUND, "not_found.generic")
    };
    problem(response, status, code).await?;
    Ok(())
}

async fn confirmation_link(server: &RunningServer) -> Result<()> {
    let response = server
        .request(Method::POST, "/v1/me/account/confirmation-links", None)
        .json(&json!({}))
        .send()
        .await?;
    let (status, code) = if response.status() == StatusCode::NOT_IMPLEMENTED {
        (StatusCode::NOT_IMPLEMENTED, "server.feature_unsupported")
    } else {
        (StatusCode::BAD_REQUEST, "validation.malformed")
    };
    problem(response, status, code).await?;
    Ok(())
}

async fn recovery_link(server: &RunningServer, advertised: &Value) -> Result<()> {
    let response = server
        .request(Method::POST, "/v1/me/recovery-links", None)
        .json(&json!({"email":"unknown@example.com"}))
        .send()
        .await?;
    let offered = advertised["surfaces"]
        .as_array()
        .is_some_and(|surfaces| surfaces.contains(&json!("recovery")))
        && advertised["capabilities"]["flow_modes"]["recovery"] == "run";
    if !offered {
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
    } else if !advertised["capabilities"]["bot_check"].is_null() {
        problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "bot_check.failed",
        )
        .await?;
    } else {
        ensure!(response.status() == StatusCode::OK, "recovery is offered");
        ensure!(
            response.json::<Value>().await? == json!({"outcome":"done"}),
            "recovery request completed"
        );
    }
    Ok(())
}

async fn recovery_link_state(server: &RunningServer, advertised: &Value) -> Result<()> {
    let response = server
        .request(Method::POST, "/v1/me/recovery-links/state", None)
        .json(&json!({"code":"unknown"}))
        .send()
        .await?;
    let offered = advertised["surfaces"]
        .as_array()
        .is_some_and(|surfaces| surfaces.contains(&json!("recovery")))
        && advertised["capabilities"]["flow_modes"]["recovery"] == "run";
    if !offered {
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
    } else {
        ensure!(response.status() == StatusCode::OK, "recovery link state");
        ensure!(
            response.json::<Value>().await? == json!({"state":"ended"}),
            "unknown recovery link is ended"
        );
    }
    Ok(())
}

async fn server_account_boundary(
    server: &RunningServer,
    ledger: &mut Ledger,
    advertised: &Value,
    outsider: &TokenHandle,
    target: &PersonHandle,
) -> Result<()> {
    let released = advertised["surfaces"].as_array().is_some_and(|surfaces| {
        ["web_api", "server_settings"]
            .iter()
            .all(|surface| surfaces.contains(&json!(surface)))
    });
    let (status, code) = if released {
        server.host.server_account_setup_links().refusal()
    } else {
        (StatusCode::NOT_IMPLEMENTED, "server.feature_unsupported")
    };
    let path = format!("/v1/server/accounts/{}/setup-links", target.account_id);
    let response = server
        .request(Method::POST, &path, released.then_some(outsider))
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .send()
        .await?;
    problem(response, status, code).await?;
    record(ledger, "POST", "/v1/server/accounts/{account}/setup-links");
    Ok(())
}

// A check counts nothing, so it leaves the sweep's address unlimited.
async fn sign_in_attempts(
    server: &RunningServer,
    ledger: &mut Ledger,
    advertised: &Value,
) -> Result<()> {
    if advertised["surfaces"]
        .as_array()
        .is_some_and(|surfaces| surfaces.contains(&json!("sign_in")))
    {
        let response = server
            .request(Method::POST, "/v1/me/sign-in-attempts", None)
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({"login":"nobody"}))
            .send()
            .await?;
        ensure!(response.status() == StatusCode::OK, "sign-in attempt check");
        record(ledger, "POST", "/v1/me/sign-in-attempts");
    }
    Ok(())
}

async fn confirm_link_boundary(
    server: &RunningServer,
    cli: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let response = server
        .request(
            Method::POST,
            "/v1/me/setup-links/00000000-0000-7000-8000-000000000001/confirm-links",
            Some(cli),
        )
        .send()
        .await?;
    problem(response, StatusCode::FORBIDDEN, "caller.browser_only").await?;
    record(ledger, "POST", "/v1/me/setup-links/{link}/confirm-links");
    Ok(())
}

async fn cli_step_boundaries(
    server: &RunningServer,
    browser: &TokenHandle,
    cli: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    for (token, status, code) in [
        (browser, StatusCode::FORBIDDEN, "caller.person_only"),
        (cli, StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        let response = server
            .client
            .post(format!("{}/v1/me/cli-steps", server.public_api))
            .bearer_auth(&token.bearer)
            .json(&json!({"challenge":"invalid"}))
            .send()
            .await?;
        problem(response, status, code).await?;
        let response = server
            .client
            .get(format!(
                "{}/v1/me/cli-steps/00000000-0000-7000-8000-000000000001",
                server.public_api
            ))
            .bearer_auth(&token.bearer)
            .send()
            .await?;
        problem(response, status, code).await?;
    }
    record(ledger, "POST", "/v1/me/cli-steps");
    record(ledger, "GET", "/v1/me/cli-steps/{id}");
    Ok(())
}

async fn notification_settings(
    server: &RunningServer,
    fixture: &TwoTenants,
    alice_cli: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let has_email = discovery(server).await?["capabilities"]["notifier_channels"]
        .as_array()
        .is_some_and(|channels| channels.iter().any(|channel| channel == "email"));
    let path = "/v1/me/notification-settings";
    if !has_email {
        settings_without_email(server, fixture, path).await?;
    } else {
        settings_with_email(server, fixture, alice_cli, path).await?;
    }
    record(ledger, "GET", path);
    record(ledger, "PATCH", path);
    Ok(())
}

async fn settings_without_email(
    server: &RunningServer,
    fixture: &TwoTenants,
    path: &str,
) -> Result<()> {
    for response in [
        server
            .request(Method::GET, path, Some(&fixture.alice.browser))
            .send()
            .await?,
        server
            .request(Method::PATCH, path, Some(&fixture.bob.browser))
            .json(&json!({"waiting_on_you":"off"}))
            .send()
            .await?,
        server
            .request(Method::PATCH, path, None)
            .json(&json!({"unsubscribe_token":"invalid"}))
            .send()
            .await?,
    ] {
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
    }
    Ok(())
}

async fn settings_with_email(
    server: &RunningServer,
    fixture: &TwoTenants,
    alice_cli: &TokenHandle,
    path: &str,
) -> Result<()> {
    let alice_before = read(server, path, &fixture.alice.browser).await?;
    ensure!(
        read(server, path, alice_cli).await? == alice_before,
        "CLI read diverged for Alice settings"
    );
    let response = server
        .request(Method::PATCH, path, Some(&fixture.bob.browser))
        .json(&json!({"waiting_on_you":"off"}))
        .send()
        .await?;
    ensure!(response.status() == StatusCode::OK, "Bob settings write");
    ensure!(
        read(server, path, &fixture.alice.browser).await? == alice_before,
        "foreign notification settings changed Alice"
    );
    let invalid = server
        .request(Method::PATCH, path, None)
        .json(&json!({"unsubscribe_token":"invalid"}))
        .send()
        .await?;
    problem(
        invalid,
        StatusCode::UNPROCESSABLE_ENTITY,
        "notifications.unsubscribe_token_invalid",
    )
    .await?;
    ensure!(
        read(server, path, &fixture.alice.browser).await? == alice_before,
        "unsubscribe refusal changed Alice"
    );
    Ok(())
}

async fn profiles(
    server: &RunningServer,
    fixture: &TwoTenants,
    carol_org: Option<&OrgHandle>,
) -> Result<(TokenHandle, TokenHandle, TokenHandle)> {
    let alice = profile_for(server, fixture, &fixture.alice, fixture.org_a.as_ref()).await?;
    let bob = profile_for(server, fixture, &fixture.bob, fixture.org_a.as_ref()).await?;
    let carol = profile_for(server, fixture, &fixture.carol, carol_org).await?;
    Ok((alice, bob, carol))
}

async fn profile_for(
    server: &RunningServer,
    _fixture: &TwoTenants,
    person: &PersonHandle,
    expected: Option<&OrgHandle>,
) -> Result<TokenHandle> {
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
    Ok(cli)
}

const DEVICE: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

async fn device(server: &RunningServer, fixture: &TwoTenants, ledger: &mut Ledger) -> Result<()> {
    let pending = device_request(server).await?;
    let path = format!("/v1/me/device-requests/{}", text(&pending, "user_code")?);
    reject_foreign_device(server, fixture, &path).await?;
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
        let mut request = server.request(method.clone(), &path, Some(&fixture.bob.browser));
        if method == Method::POST {
            request =
                request.json(&json!({"decision":"confirm", "namespace":fixture.personal_b.slug}));
        }
        let response = request.send().await?;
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

async fn cli_sessions(
    server: &RunningServer,
    fixture: &TwoTenants,
    alice: TokenHandle,
    bob: TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let alice_before = read(server, "/v1/me/profile", &alice).await?;
    let refresh = bob
        .refresh
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("CLI fixture must retain its refresh credential"))?;
    let refused = server
        .request(Method::POST, "/v1/me/sessions/refresh", None)
        .json(&json!({"refresh_token":refresh}))
        .send()
        .await?;
    problem(refused, StatusCode::UNAUTHORIZED, "auth.unauthorized").await?;
    ensure!(
        read(server, "/v1/me/profile", &alice).await? == alice_before,
        "refresh refusal changed Alice"
    );
    let refreshed: Value = server
        .client
        .post(format!("{}/token", server.oauth))
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", "lorebay-cli"),
            ("refresh_token", refresh),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let bob_token = TokenHandle::builder()
        .kind(AuthKind::CliDevice)
        .bearer(text(&refreshed, "access_token")?)
        .build();
    ensure!(
        read(server, "/v1/me/profile", &bob_token).await?["id"] == fixture.bob.account_id,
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
        read(server, "/v1/me/profile", &alice).await? == alice_before,
        "Bob session changes ended Alice"
    );
    record(ledger, "POST", "/v1/me/sessions/refresh");
    record(ledger, "DELETE", "/v1/sign-in");
    Ok(())
}

async fn reject_foreign_device(
    server: &RunningServer,
    fixture: &TwoTenants,
    path: &str,
) -> Result<()> {
    let attempts = once((&fixture.bob, &fixture.personal_a))
        .chain(fixture.org_a.as_ref().map(|org| (&fixture.carol, org)));
    for (person, namespace) in attempts {
        let response = server
            .request(Method::POST, path, Some(&person.browser))
            .json(&json!({"decision":"confirm", "namespace":namespace.slug}))
            .send()
            .await?;
        problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
    }
    Ok(())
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

async fn profile_sessions(
    server: &RunningServer,
    fixture: &TwoTenants,
    ledger: &mut Ledger,
) -> Result<()> {
    let alice = read(server, "/v1/me/profile", &fixture.alice.browser).await?;
    let response = server
        .request(Method::PATCH, "/v1/me/profile", Some(&fixture.bob.browser))
        .json(&json!({"time_zone":"Europe/Berlin"}))
        .send()
        .await?;
    ensure!(response.status() == StatusCode::OK, "profile write failed");
    ensure!(
        read(server, "/v1/me/profile", &fixture.alice.browser).await? == alice,
        "foreign profile changed"
    );
    record(ledger, "PATCH", "/v1/me/profile");
    let appearance = read(server, "/v1/me/appearance", &fixture.alice.browser).await?;
    let response = server
        .request(
            Method::PATCH,
            "/v1/me/appearance",
            Some(&fixture.bob.browser),
        )
        .json(&json!({"theme":"dark"}))
        .send()
        .await?;
    ensure!(
        response.status() == StatusCode::OK,
        "appearance write failed"
    );
    ensure!(
        read(server, "/v1/me/appearance", &fixture.alice.browser).await? == appearance,
        "foreign appearance changed"
    );
    record(ledger, "GET", "/v1/me/appearance");
    record(ledger, "PATCH", "/v1/me/appearance");
    let page = read(server, "/v1/me/sessions", &fixture.alice.browser).await?;
    let id = page["items"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["session"].as_str())
        .ok_or_else(|| anyhow::anyhow!("current session missing"))?;
    let response = server
        .request(
            Method::DELETE,
            &format!("/v1/me/sessions/{id}"),
            Some(&fixture.bob.browser),
        )
        .send()
        .await?;
    problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
    ensure!(
        read(server, "/v1/me/profile", &fixture.alice.browser).await? == alice,
        "foreign session ended"
    );
    record(ledger, "GET", "/v1/me/sessions");
    record(ledger, "DELETE", "/v1/me/sessions/{session}");
    identities(server, fixture, ledger).await
}

async fn identities(
    server: &RunningServer,
    fixture: &TwoTenants,
    ledger: &mut Ledger,
) -> Result<()> {
    let identities = read(server, "/v1/me/identities", &fixture.bob.browser).await?;
    ensure!(identities["identities"].is_array(), "missing identities");
    record(ledger, "GET", "/v1/me/identities");
    for (method, path) in [
        (Method::POST, "/v1/me/identities"),
        (
            Method::DELETE,
            "/v1/me/identities/00000000-0000-7000-8000-000000000001",
        ),
    ] {
        let response = server
            .request(method.clone(), path, Some(&fixture.bob.browser))
            .json(&json!({}))
            .send()
            .await?;
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
        let recorded = if method == Method::DELETE {
            "/v1/me/identities/{identity}"
        } else {
            path
        };
        record(ledger, method.as_str(), recorded);
    }
    // A missing key confirms the Settings branch rejects the call without changing Bob's password.
    let response = server
        .request(Method::PATCH, "/v1/me/password", Some(&fixture.bob.browser))
        .json(&json!({"password": "sweep-new-password"}))
        .send()
        .await?;
    let body = problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    ensure!(
        body["errors"][0]["field"] == "Idempotency-Key",
        "expected Idempotency-Key error, got {body}"
    );
    record(ledger, "PATCH", "/v1/me/password");
    Ok(())
}

async fn account_delete_boundary(
    server: &RunningServer,
    browser: &TokenHandle,
    cli: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let advertised = discovery(server).await?;
    let has = |surface: &str| {
        advertised["surfaces"]
            .as_array()
            .is_some_and(|surfaces| surfaces.contains(&json!(surface)))
    };
    let released = has("account_deletion");
    let response = server
        .request(Method::DELETE, "/v1/me/account", Some(browser))
        .json(&json!({}))
        .send()
        .await?;
    if released {
        let body = problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await?;
        ensure!(
            body["preview"].is_array(),
            "expected deletion preview array, got {body}"
        );
    } else {
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
    }
    account_delete_cli_boundary(server, cli, has("web_api") && released).await?;
    record(ledger, "DELETE", "/v1/me/account");
    Ok(())
}

async fn account_delete_cli_boundary(
    server: &RunningServer,
    cli: &TokenHandle,
    released: bool,
) -> Result<()> {
    let response = server
        .client
        .delete(format!("{}/v1/me/account", server.public_api))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(&cli.bearer)
        .send()
        .await?;
    if !released {
        problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await?;
        return Ok(());
    }
    if response.status() == StatusCode::ACCEPTED {
        let body: Value = response.json().await?;
        ensure!(
            body["outcome"] == "waiting" && body["short_link"].is_string(),
            "expected waiting step-up hand-off, got {body}"
        );
        return Ok(());
    }
    let body = problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await?;
    ensure!(
        body["detail"]
            == "This Lorebay server doesn't serve the step-up page that deleting an account takes.",
        "unexpected 501 detail for CLI delete: {body}"
    );
    Ok(())
}

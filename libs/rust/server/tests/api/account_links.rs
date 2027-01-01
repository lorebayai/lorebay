use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::Result;
use axum::extract::FromRef;
use chrono::{TimeDelta, Utc};
use lorebay_auth::{
    AccountInbound, AuthState, NewSetupLink, OrgRole, create_setup_link, give_server_admin_link,
};
use lorebay_server::{Server, ServerConfig};
use lorebay_testkit::MailStub;
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use url::Url;
use uuid::Uuid;

use crate::auth_boundary::SESSION_DEVICE;
use crate::database_accounts::{sign_in, stop};
use crate::helpers::{Fixture, ListenerAddresses};
use crate::listeners::{configure, serve};
use crate::notifications::configure_security_email;

const EMAIL: &str = "alice@example.com";
const PASSWORD: &str = "test-password";
const NEW_PASSWORD: &str = "the replacement password";
const MAIL_BUDGET: Duration = Duration::from_secs(15);

struct RecoveryServer {
    fixture: Fixture,
    serving: JoinHandle<Result<()>>,
    addresses: ListenerAddresses,
    auth: AuthState,
    client: Client,
    mail: MailStub,
}

impl RecoveryServer {
    async fn start(change: impl FnOnce(&mut ServerConfig)) -> Self {
        let mail = MailStub::start().await.unwrap();
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        fixture.config.bases.web = Some("http://localhost:8080/web".into());
        configure_security_email(&mut fixture.config, &mail).unwrap();
        change(&mut fixture.config);
        let captured = Arc::new(OnceLock::new());
        let saved = captured.clone();
        let builder = Server::builder(fixture.config.clone()).initialize(move |state| {
            saved.set(AuthState::from_ref(state)).unwrap();
            Ok(())
        });
        let (serving, addresses) = serve(builder).await;
        Self {
            fixture,
            serving,
            addresses,
            auth: captured.get().unwrap().clone(),
            client: Client::builder().no_proxy().build().unwrap(),
            mail,
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("http://{}{path}", self.addresses.1))
            .header("Lorebay-Client-Address", "192.0.2.1")
    }

    fn recovery(&self, email: &str) -> RequestBuilder {
        self.request(Method::POST, "/v1/me/recovery-links")
            .json(&json!({"email":email}))
    }

    fn confirm(&self, code: &str) -> RequestBuilder {
        self.request(Method::POST, "/v1/me/sessions")
            .header("Lorebay-Device", SESSION_DEVICE)
            .json(&json!({"method":"recovery", "code":code}))
    }

    fn link_state(&self, code: &str) -> RequestBuilder {
        self.request(Method::POST, "/v1/me/recovery-links/state")
            .json(&json!({"code":code}))
    }

    async fn sign_up(&self) -> Value {
        let link = create_setup_link(
            &self.auth,
            NewSetupLink::builder()
                .tenant_id(self.auth.org_tenant.get().unwrap().parse::<Uuid>().unwrap())
                .role(OrgRole::Admin)
                .email(Some(EMAIL.to_owned()))
                .build(),
        )
        .await
        .unwrap();
        let code = link.code.as_ref().unwrap().expose();
        let session = answer(self.request(Method::POST, "/v1/me/account").header("Lorebay-Device", SESSION_DEVICE)
            .json(&json!({"name":"Alice", "username":"alice", "email":EMAIL, "password":PASSWORD, "time_zone":"UTC", "code":code})), StatusCode::CREATED).await;
        answer(
            self.request(Method::POST, "/v1/namespaces/team/people")
                .bearer_auth(session["access_token"].as_str().unwrap())
                .json(&json!({"setup_link":link.id, "revision":link.revision, "code":code})),
            StatusCode::CREATED,
        )
        .await;
        session
    }

    async fn code(&self, count: usize) -> String {
        let mails = self
            .mail
            .wait_for_messages(count, MAIL_BUDGET)
            .await
            .unwrap();
        let mail = &mails[count - 1];
        assert_eq!(mail.to.as_deref(), Some(EMAIL));
        assert_eq!(mail.domain, "sec.example.com");
        assert_eq!(mail.subject.as_deref(), Some("Reset your Lorebay password"));
        let url = mail
            .text
            .as_deref()
            .unwrap()
            .split_whitespace()
            .filter_map(|word| Url::parse(word).ok())
            .find(|url| url.query_pairs().any(|(key, _)| key == "code"))
            .unwrap();
        assert_eq!(url.path(), "/web/auth/confirm");
        assert!(
            url.query_pairs()
                .any(|(key, value)| key == "kind" && value == "recovery")
        );
        url.query_pairs()
            .find(|(key, _)| key == "code")
            .unwrap()
            .1
            .into_owned()
    }

    async fn close(self) {
        stop(self.fixture, self.serving).await;
    }
}

async fn answer(request: RequestBuilder, status: StatusCode) -> Value {
    let response = request.send().await.unwrap();
    let actual = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(actual, status, "{body}");
    body
}

async fn done(request: RequestBuilder) {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome":"done"})
    );
}

async fn missing(request: RequestBuilder) {
    assert_eq!(
        answer(request, StatusCode::NOT_FOUND).await["code"],
        "not_found.generic"
    );
}

#[tokio::test]
async fn recovery_link_goes_only_to_an_address_an_account_uses() {
    let server = RecoveryServer::start(|_| {}).await;
    server.sign_up().await;
    let discovery = answer(server.request(Method::GET, "/v1/discovery"), StatusCode::OK).await;
    assert_eq!(discovery["capabilities"]["flow_modes"]["recovery"], "run");
    for email in ["unknown@example.com", EMAIL] {
        let began = Instant::now();
        done(server.recovery(email)).await;
        assert!(began.elapsed() >= server.auth.database.write_time());
    }
    server.code(1).await;
    assert_eq!(server.mail.messages().len(), 1);
    server.close().await;
}

#[tokio::test]
async fn recovery_link_signs_in_for_a_new_password() {
    let server = RecoveryServer::start(|_| {}).await;
    let other = server.sign_up().await;
    missing(server.confirm("unknown-recovery-code")).await;
    done(server.recovery(EMAIL)).await;
    let code = server.code(1).await;
    let recovered = answer(server.confirm(&code), StatusCode::CREATED).await;
    assert_eq!(recovered["session"]["method"], "recovery");
    assert!(recovered["recovery_expires_at"].is_string());
    assert!(recovered["recovery_reference"].is_string());
    answer(server.request(Method::PATCH, "/v1/me/password").bearer_auth(recovered["access_token"].as_str().unwrap())
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"password":NEW_PASSWORD, "recovery_reference":recovered["recovery_reference"]})), StatusCode::OK).await;
    assert_eq!(
        sign_in(&server.client, server.addresses.1, "alice", NEW_PASSWORD, 2)
            .await
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        sign_in(&server.client, server.addresses.1, "alice", PASSWORD, 3)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        answer(
            server
                .request(Method::GET, "/v1/me/profile")
                .bearer_auth(other["access_token"].as_str().unwrap()),
            StatusCode::UNAUTHORIZED
        )
        .await["code"],
        "session.ended"
    );
    missing(server.confirm(&code)).await;
    server.close().await;
}

#[tokio::test]
async fn unused_recovery_link_ends_on_expiry_reset_and_email_change() {
    let server =
        RecoveryServer::start(|config| config.sign_in.fresh_for = Some("15m".into())).await;
    let session = server.sign_up().await;
    let profile = answer(
        server
            .request(Method::GET, "/v1/me/profile")
            .bearer_auth(session["access_token"].as_str().unwrap()),
        StatusCode::OK,
    )
    .await;
    let account = profile["id"].as_str().unwrap().parse().unwrap();

    // 1. Seeded expiry invalidates an unused recovery code.
    done(server.recovery(EMAIL)).await;
    let expired = server.code(1).await;
    let tx = server.auth.database.begin_write().await.unwrap();
    let expire = Query::update()
        .table(Alias::new("account_link"))
        .value(
            Alias::new("expires_at"),
            Utc::now().fixed_offset() - TimeDelta::days(1),
        )
        .and_where(Expr::col(Alias::new("purpose")).eq("recovery"))
        .to_owned();
    tx.execute(&expire).await.unwrap();
    server.auth.database.commit_write(tx).await.unwrap();
    missing(server.confirm(&expired)).await;

    // 2. Confirmed address change ends an unused recovery code.
    done(server.recovery(EMAIL)).await;
    let after_email = server.code(2).await;
    AccountInbound::new(server.auth.clone())
        .change_account_email(account, "alice-new@example.com", Utc::now())
        .await
        .unwrap();
    missing(server.confirm(&after_email)).await;

    // 3. Recovery + password change invalidates a pending email-change code.
    assert_recovery_ends_email_change(&server, &session).await;

    // 4. Password reset via setup link ends an unused recovery code.
    let before = server.mail.messages().len();
    done(server.recovery("alice-new@example.com")).await;
    let after_reset = mail_code(&server.mail, before, "alice-new@example.com", "recovery").await;
    give_server_admin_link(
        &server.auth,
        server.auth.org_tenant.get().unwrap(),
        account,
        async |_| Ok(true),
    )
    .await
    .unwrap();
    missing(server.confirm(&after_reset)).await;
    server.close().await;
}

async fn assert_recovery_ends_email_change(server: &RecoveryServer, session: &Value) {
    let before = server.mail.messages().len();
    answer(
        server
            .request(Method::PATCH, "/v1/me/profile")
            .bearer_auth(session["access_token"].as_str().unwrap())
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({"email": "alice-third@example.com"})),
        StatusCode::OK,
    )
    .await;
    let email_change_code = mail_code(&server.mail, before, "alice-third@example.com", "").await;
    let before = server.mail.messages().len();
    done(server.recovery("alice-new@example.com")).await;
    let recovery_code = mail_code(&server.mail, before, "alice-new@example.com", "recovery").await;
    let recovered = answer(server.confirm(&recovery_code), StatusCode::CREATED).await;
    answer(
        server
            .request(Method::PATCH, "/v1/me/password")
            .bearer_auth(recovered["access_token"].as_str().unwrap())
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({
                "password": NEW_PASSWORD,
                "recovery_reference": recovered["recovery_reference"],
            })),
        StatusCode::OK,
    )
    .await;
    missing(
        server
            .request(Method::POST, "/v1/me/email-changes/confirm")
            .json(&json!({"code": email_change_code})),
    )
    .await;
}

async fn mail_code(mail: &MailStub, after: usize, to: &str, kind: &str) -> String {
    let deadline = Instant::now() + MAIL_BUDGET;
    let mut seen = after;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for {kind} mail to {to}"
        );
        let mails = mail.wait_for_messages(seen + 1, remaining).await.unwrap();
        if let Some(code) = mails[seen..]
            .iter()
            .filter(|msg| msg.to.as_deref() == Some(to))
            .find_map(|msg| code_in_mail(msg, kind))
        {
            return code;
        }
        seen = mails.len();
    }
}

fn code_in_mail(msg: &lorebay_testkit::RecordedMail, kind: &str) -> Option<String> {
    let url = msg
        .text
        .as_deref()?
        .split_whitespace()
        .filter_map(|word| Url::parse(word).ok())
        .find(|url| {
            url.query_pairs().any(|(k, _)| k == "code")
                && (kind.is_empty() || url.query_pairs().any(|(k, v)| k == "kind" && v == kind))
        })?;
    url.query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())
}

#[tokio::test]
async fn recovery_link_state_reports_live_without_consuming_link() {
    let server = RecoveryServer::start(|_| {}).await;
    let session = server.sign_up().await;
    let profile = answer(
        server
            .request(Method::GET, "/v1/me/profile")
            .bearer_auth(session["access_token"].as_str().unwrap()),
        StatusCode::OK,
    )
    .await;
    done(server.recovery(EMAIL)).await;
    let code = server.code(1).await;
    let expected = json!({"state":"live", "email":EMAIL, "account_id":profile["id"]});
    for _ in 0..2 {
        let response = server.link_state(&code).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.json::<Value>().await.unwrap(), expected);
    }
    answer(server.confirm(&code), StatusCode::CREATED).await;
    assert_eq!(
        answer(server.link_state(&code), StatusCode::OK).await,
        json!({"state":"ended"})
    );
    server.close().await;
}

#[tokio::test]
async fn recovery_link_state_reports_ended_and_validates_blank_code() {
    let server = RecoveryServer::start(|_| {}).await;
    let session = server.sign_up().await;
    let profile = answer(
        server
            .request(Method::GET, "/v1/me/profile")
            .bearer_auth(session["access_token"].as_str().unwrap()),
        StatusCode::OK,
    )
    .await;
    let account = profile["id"].as_str().unwrap().parse().unwrap();

    assert_eq!(
        answer(server.link_state("unknown-code"), StatusCode::OK).await,
        json!({"state":"ended"})
    );
    assert_eq!(
        answer(server.link_state("   "), StatusCode::UNPROCESSABLE_ENTITY).await["code"],
        "validation.failed"
    );
    assert_eq!(
        answer(
            server
                .request(Method::POST, "/v1/me/recovery-links/state")
                .json(&json!({})),
            StatusCode::BAD_REQUEST
        )
        .await["code"],
        "validation.malformed"
    );

    done(server.recovery(EMAIL)).await;
    let first = server.code(1).await;
    done(server.recovery(EMAIL)).await;
    let second = server.code(2).await;
    assert_ended(&server, &first).await;
    assert_ended_after_expiry_email_and_stop(&server, account, &second).await;
    server.close().await;
}

async fn assert_ended(server: &RecoveryServer, code: &str) {
    assert_eq!(
        answer(server.link_state(code), StatusCode::OK).await,
        json!({"state":"ended"})
    );
}

async fn assert_ended_after_expiry_email_and_stop(
    server: &RecoveryServer,
    account: Uuid,
    second: &str,
) {
    let tx = server.auth.database.begin_write().await.unwrap();
    let expire = Query::update()
        .table(Alias::new("account_link"))
        .value(
            Alias::new("expires_at"),
            Utc::now().fixed_offset() - TimeDelta::days(1),
        )
        .and_where(Expr::col(Alias::new("purpose")).eq("recovery"))
        .to_owned();
    tx.execute(&expire).await.unwrap();
    server.auth.database.commit_write(tx).await.unwrap();
    assert_ended(server, second).await;

    let before = server.mail.messages().len();
    done(server.recovery(EMAIL)).await;
    let after_email = mail_code(&server.mail, before, EMAIL, "recovery").await;
    AccountInbound::new(server.auth.clone())
        .change_account_email(account, "alice-new@example.com", Utc::now())
        .await
        .unwrap();
    assert_ended(server, &after_email).await;

    let before = server.mail.messages().len();
    done(server.recovery("alice-new@example.com")).await;
    let stopped_code = mail_code(&server.mail, before, "alice-new@example.com", "recovery").await;
    let tx = server.auth.database.begin_write().await.unwrap();
    let stop_account = Query::update()
        .table(Alias::new("account"))
        .value(Alias::new("stopped_at"), Utc::now().fixed_offset())
        .and_where(Expr::col(Alias::new("id")).eq(account))
        .to_owned();
    tx.execute(&stop_account).await.unwrap();
    server.auth.database.commit_write(tx).await.unwrap();
    assert_ended(server, &stopped_code).await;
}

#[tokio::test]
async fn recovery_requests_are_limited_per_network_address() {
    let server =
        RecoveryServer::start(|config| config.sign_in.advanced.links.tries_per_hour = Some(1))
            .await;
    server.sign_up().await;
    done(server.recovery(EMAIL)).await;
    for email in [EMAIL, "unknown@example.com"] {
        let response = server.recovery(email).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(response.headers().contains_key("retry-after"));
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "sign_in.locked"
        );
    }
    server.close().await;
}

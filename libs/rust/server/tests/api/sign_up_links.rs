use std::future::pending;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::FromRef;
use lorebay_auth::{
    AccountInbound, AuthState, NewSetupLink, OrgRole, OutsideAccount, SignUpMode, create_setup_link,
};
use lorebay_database::{Backend, DatabaseOptions};
use lorebay_server::{Server, ServerConfig, ServerListeners};
use lorebay_testkit::{MailStub, RecordedMail};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use sea_orm::sea_query::{Alias, Expr, LockType, Query};
use sea_orm::{ConnectionTrait, SqliteTransactionMode, TransactionOptions, TransactionTrait};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout};
use url::Url;
use uuid::Uuid;

use crate::auth_boundary::SESSION_DEVICE;
use crate::database_accounts::{sign_in, stop};
use crate::helpers::{Fixture, ListenerAddresses};
use crate::listeners::configure;
use crate::notifications::configure_security_email;

mod email_changes;

const EMAIL: &str = "alice@example.com";
const PASSWORD: &str = "test-password";

struct SignUpServer {
    fixture: Fixture,
    serving: JoinHandle<anyhow::Result<()>>,
    addresses: ListenerAddresses,
    auth: AuthState,
    client: Client,
    mail: MailStub,
}

impl SignUpServer {
    async fn start(change: impl FnOnce(&mut ServerConfig)) -> Self {
        let mail = MailStub::start().await.unwrap();
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        fixture.config.bases.web = Some("http://localhost:8080/web".into());
        configure_security_email(&mut fixture.config, &mail).unwrap();
        change(&mut fixture.config);
        let captured = Arc::new(OnceLock::new());
        let saved = captured.clone();
        let initialized = Arc::new(Notify::new());
        let ready = initialized.clone();
        let builder = Server::builder(fixture.config.clone()).initialize(move |state| {
            saved.set(AuthState::from_ref(state)).unwrap();
            ready.notify_one();
            Ok(())
        });
        let listeners = ServerListeners::builder()
            .public(TcpListener::bind("127.0.0.1:0").await.unwrap())
            .internal(TcpListener::bind("127.0.0.1:0").await.unwrap())
            .render(TcpListener::bind("127.0.0.1:0").await.unwrap())
            .build();
        let addresses = (
            Some(listeners.public.as_ref().unwrap().local_addr().unwrap()),
            listeners.internal.local_addr().unwrap(),
            listeners
                .render
                .as_ref()
                .map(|listener| listener.local_addr().unwrap()),
        );
        let mut serving = tokio::spawn(builder.serve(listeners, pending()));
        tokio::select! {
            result = timeout(crate::STARTUP_TIMEOUT, initialized.notified()) => {
                result.expect("timed out waiting for sign-up server initialization");
            }
            outcome = &mut serving => {
                panic!("sign-up server exited before initialization: {outcome:?}");
            }
        }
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
            .header("Lorebay-Device", SESSION_DEVICE)
    }

    fn signup(&self, email: &str, username: &str, extra: Value) -> RequestBuilder {
        let mut body = json!({"name":"Alice", "email":email, "username":username, "password":PASSWORD, "time_zone":"UTC"});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        self.request(Method::POST, "/v1/me/account").json(&body)
    }

    fn confirm(&self, code: &str) -> RequestBuilder {
        self.request(Method::POST, "/v1/me/sessions")
            .json(&json!({"method":"email_link", "code":code}))
    }

    async fn mail(&self, count: usize) -> RecordedMail {
        self.mail
            .wait_for_messages(count, Duration::from_secs(60))
            .await
            .unwrap()[count - 1]
            .clone()
    }

    async fn setup(&self, email: Option<&str>, username: &str) -> Value {
        let link = create_setup_link(
            &self.auth,
            NewSetupLink::builder()
                .tenant_id(self.auth.org_tenant.get().unwrap().parse::<Uuid>().unwrap())
                .role(OrgRole::Admin)
                .email(email.map(str::to_owned))
                .build(),
        )
        .await
        .unwrap();
        answer(
            self.signup(
                EMAIL,
                username,
                json!({"code":link.code.as_ref().unwrap().expose()}),
            ),
            StatusCode::CREATED,
        )
        .await
    }

    async fn administrator(&self) -> Value {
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
        let session = answer(
            self.signup(EMAIL, "administrator", json!({"code":code})),
            StatusCode::CREATED,
        )
        .await;
        answer(
            self.request(Method::POST, "/v1/namespaces/team/people")
                .bearer_auth(session["access_token"].as_str().unwrap())
                .json(&json!({"setup_link":link.id, "revision":link.revision, "code":code})),
            StatusCode::CREATED,
        )
        .await;
        session
    }

    async fn password(&self, login: &str, password: &str, status: StatusCode) -> Value {
        let response = sign_in(&self.client, self.addresses.1, login, password, 2).await;
        let actual = response.status();
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(actual, status, "{body}");
        body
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

async fn answer_no_store(request: RequestBuilder, status: StatusCode) -> Value {
    let response = request.send().await.unwrap();
    let actual = response.status();
    let cache_control = response
        .headers()
        .get("cache-control")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(actual, status, "{body}");
    assert_eq!(cache_control.as_deref(), Some("no-store"));
    body
}

fn code(mail: &RecordedMail) -> String {
    assert_eq!(mail.domain, "sec.example.com");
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
            .any(|(key, value)| key == "kind" && value == "sign_up")
    );
    url.query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned()
}

async fn missing(request: RequestBuilder) {
    assert_eq!(
        answer(request, StatusCode::NOT_FOUND).await["code"],
        "not_found.generic"
    );
}

#[tokio::test]
async fn sign_up_sends_a_confirmation_link() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    let signup = answer_no_store(
        server.signup(EMAIL, "alice", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let discovery = answer(server.request(Method::GET, "/v1/discovery"), StatusCode::OK).await;
    assert_eq!(discovery["capabilities"]["sign_up"], "open");
    assert_eq!(signup["outcome"], "done");
    assert_eq!(signup["email_confirmation"], "link_sent");
    assert!(signup["session"].is_null());
    assert_eq!(
        server
            .password(EMAIL, "wrong password", StatusCode::UNAUTHORIZED)
            .await["code"],
        "sign_in.failed"
    );
    for login in [EMAIL, "alice"] {
        assert_eq!(
            server
                .password(login, PASSWORD, StatusCode::FORBIDDEN)
                .await["code"],
            "sign_in.email_unconfirmed"
        );
    }
    let mail = server.mail(1).await;
    assert_eq!(mail.to.as_deref(), Some(EMAIL));
    assert_eq!(
        mail.subject.as_deref(),
        Some("Confirm your email for Lorebay")
    );
    let code = code(&mail);
    let session = answer(server.confirm(&code), StatusCode::CREATED).await;
    assert_eq!(session["session"]["method"], "email_link");
    server.password(EMAIL, PASSWORD, StatusCode::CREATED).await;
    missing(server.confirm(&code)).await;
    server.close().await;
}

#[tokio::test]
async fn sign_up_for_an_address_with_an_account_gets_the_same_answer() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    server.setup(Some(EMAIL), "alice").await;
    let mut previous = None;
    for (index, (email, username)) in [("new@example.com", "new-person"), (EMAIL, "another-person")]
        .into_iter()
        .enumerate()
    {
        let began = Instant::now();
        let result = answer(
            server.signup(email, username, json!({})),
            StatusCode::CREATED,
        )
        .await;
        assert!(began.elapsed() >= server.auth.database.write_time());
        let members: Vec<_> = result.as_object().unwrap().keys().cloned().collect();
        if let Some(previous) = &previous {
            assert_eq!(previous, &members);
        }
        previous = Some(members);
        assert_eq!(result["email_confirmation"], "link_sent");
        server.mail(index + 1).await;
    }
    let mail = server.mail(2).await;
    assert_eq!(mail.to.as_deref(), Some(EMAIL));
    assert_eq!(
        mail.subject.as_deref(),
        Some("You already have a Lorebay account")
    );
    assert!(
        mail.html
            .as_deref()
            .unwrap()
            .contains("You already have an account")
    );
    let text = mail.text.as_deref().unwrap();
    assert!(
        text.contains("Sign in the way you usually do, or ignore this email if it wasn't you.")
    );
    assert!(text.contains("/web/sign-in"));
    assert!(!text.contains("code="));
    server.close().await;
}

#[tokio::test]
async fn sign_up_replaces_an_unconfirmed_sign_up() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    let first = answer(
        server.signup(EMAIL, "alice", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let first_code = code(&server.mail(1).await);
    answer(
        server.signup("other@example.com", "other-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let second_code = code(&server.mail(2).await);
    answer(
        server.signup(
            "other@example.com",
            "alice",
            json!({"replaces":first["sign_up"]}),
        ),
        StatusCode::CREATED,
    )
    .await;
    let replacement = code(&server.mail(3).await);
    missing(server.confirm(&first_code)).await;
    missing(server.confirm(&second_code)).await;
    answer(server.confirm(&replacement), StatusCode::CREATED).await;
    server
        .password("alice", PASSWORD, StatusCode::CREATED)
        .await;
    server.close().await;
}

#[tokio::test]
async fn second_sign_up_for_an_address_ends_the_first() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    answer(
        server.signup(EMAIL, "alice", json!({"password":"the first password"})),
        StatusCode::CREATED,
    )
    .await;
    let first = code(&server.mail(1).await);
    answer(
        server.signup(EMAIL, "alice", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let replacement = code(&server.mail(2).await);
    missing(server.confirm(&first)).await;
    answer(server.confirm(&replacement), StatusCode::CREATED).await;
    server
        .password("alice", "the first password", StatusCode::UNAUTHORIZED)
        .await;
    server
        .password("alice", PASSWORD, StatusCode::CREATED)
        .await;
    server.close().await;
}

#[tokio::test]
async fn confirmation_link_is_sent_again_only_for_an_unconfirmed_sign_up() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    server.setup(Some(EMAIL), "alice").await;
    answer(
        server.signup("new@example.com", "new-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let first = code(&server.mail(1).await);
    for email in ["unknown@example.com", EMAIL, "new@example.com"] {
        let began = Instant::now();
        let result = answer_no_store(
            server
                .request(Method::POST, "/v1/me/account/confirmation-links")
                .json(&json!({"email":email})),
            StatusCode::OK,
        )
        .await;
        assert_eq!(result, json!({"outcome":"done"}));
        assert!(began.elapsed() >= server.auth.database.write_time());
    }
    let replacement = code(&server.mail(2).await);
    assert_eq!(server.mail.messages().len(), 2);
    missing(server.confirm(&first)).await;
    answer(server.confirm(&replacement), StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn setup_link_sign_up_confirms_an_unnamed_address() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    answer(
        server.signup(EMAIL, "first-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let first = code(&server.mail(1).await);
    let signup = server.setup(None, "alice").await;
    assert_eq!(signup["outcome"], "done");
    assert!(signup["session"].is_object());
    assert_eq!(signup["email_confirmation"], "link_sent");
    server
        .password("alice", PASSWORD, StatusCode::CREATED)
        .await;
    let confirmation = code(&server.mail(2).await);
    answer(server.confirm(&confirmation), StatusCode::CREATED).await;
    missing(server.confirm(&first)).await;
    server.password(EMAIL, PASSWORD, StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn confirming_an_address_another_account_confirmed_is_refused() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    server.setup(None, "alice").await;
    let first = code(&server.mail(1).await);
    answer(
        server.signup(EMAIL, "other-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let second = code(&server.mail(2).await);
    answer(server.confirm(&second), StatusCode::CREATED).await;
    missing(server.confirm(&first)).await;
    server
        .password("alice", PASSWORD, StatusCode::CREATED)
        .await;
    server.close().await;
}

#[tokio::test]
async fn sign_up_without_a_code_is_refused_by_default() {
    let server = SignUpServer::start(|_| {}).await;
    assert_eq!(
        answer(
            server.signup(EMAIL, "alice", json!({})),
            StatusCode::FORBIDDEN
        )
        .await["code"],
        "sign_up.not_allowed"
    );
    assert!(server.mail.messages().is_empty());
    server.close().await;
}

#[tokio::test]
async fn unconfirmed_sign_up_cannot_join_an_org_by_username() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    let administrator = server.administrator().await;
    answer(
        server.signup("pending@example.com", "pending-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let add = || {
        server
            .request(Method::POST, "/v1/namespaces/team/people")
            .bearer_auth(administrator["access_token"].as_str().unwrap())
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({"id":"pending-person", "name":"Alice"}))
    };
    missing(add()).await;
    let code = code(&server.mail(1).await);
    answer(server.confirm(&code), StatusCode::CREATED).await;
    answer(add(), StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn open_sign_up_timeout_keeps_the_username_and_email_allowance() {
    let server = SignUpServer::start(|config| {
        config.capacity.advanced.quick_request_timeout = Some("1800ms".into());
        config.capacity.advanced.database.write_time = Some("5s".into());
        config.sign_in.advanced.links.emails_per_address_per_day = Some(2);
        config.identity.sign_up = SignUpMode::Open;
    })
    .await;
    answer(
        server.signup(EMAIL, "alice", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let first = code(&server.mail(1).await);
    let options =
        DatabaseOptions::from_url(server.fixture.config.database_url.clone().unwrap()).unwrap();
    let holder = options.connect_for_migrations().await.unwrap();
    let tx = match server.auth.database.backend() {
        Backend::Postgres => {
            let tx = holder.begin().await.unwrap();
            tx.query_all(
                Query::select()
                    .expr(Expr::val(1))
                    .from(Alias::new("account"))
                    .lock(LockType::Update),
            )
            .await
            .unwrap();
            tx
        }
        Backend::Sqlite => holder
            .begin_with_options(TransactionOptions {
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .unwrap(),
    };
    let timed_out = answer(
        server.signup(EMAIL, "alice-two", json!({})),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(timed_out["code"], "server.timeout");
    tx.rollback().await.unwrap();
    holder.close().await.unwrap();
    assert_eq!(server.mail.messages().len(), 1);
    answer(
        server.signup(EMAIL, "alice-two", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let second = code(&server.mail(2).await);
    missing(server.confirm(&first)).await;
    answer(server.confirm(&second), StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn replaces_works_after_daily_email_limit_is_reached() {
    let server = SignUpServer::start(|config| {
        config.sign_in.advanced.links.emails_per_address_per_day = Some(1);
        config.identity.sign_up = SignUpMode::Open;
    })
    .await;
    answer(
        server.signup(EMAIL, "other-person", json!({})),
        StatusCode::CREATED,
    )
    .await;
    server.mail(1).await;
    let limited = answer(
        server.signup(EMAIL, "alice", json!({})),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(server.mail.messages().len(), 1);
    answer(
        server.signup(
            "corrected@example.com",
            "alice",
            json!({"replaces":limited["sign_up"]}),
        ),
        StatusCode::CREATED,
    )
    .await;
    let confirmation = code(&server.mail(2).await);
    answer(server.confirm(&confirmation), StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn setup_link_confirmation_works_when_sign_up_surface_is_off() {
    let server = SignUpServer::start(|config| {
        config.release.insert("sign_up".into(), false);
    })
    .await;
    let signup = server.setup(None, "alice").await;
    assert_eq!(signup["email_confirmation"], "link_sent");
    let first = code(&server.mail(1).await);
    answer(
        server
            .request(Method::POST, "/v1/me/account/confirmation-links")
            .json(&json!({"email":EMAIL})),
        StatusCode::OK,
    )
    .await;
    let resent = code(&server.mail(2).await);
    missing(server.confirm(&first)).await;
    answer(server.confirm(&resent), StatusCode::CREATED).await;
    server.password(EMAIL, PASSWORD, StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn outside_account_takes_over_an_unconfirmed_sign_up() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    answer(
        server.signup(EMAIL, "alice", json!({})),
        StatusCode::CREATED,
    )
    .await;
    let first = code(&server.mail(1).await);
    let inbound = AccountInbound::new(server.auth.clone());
    let created = inbound
        .ensure_account(
            OutsideAccount::builder()
                .issuer("https://id.example.com")
                .subject("sub-1")
                .email(Some(EMAIL.to_owned()))
                .email_verified(true)
                .username(Some("alice".to_owned()))
                .build(),
        )
        .await
        .unwrap();
    let linked = inbound
        .ensure_account(
            OutsideAccount::builder()
                .issuer("https://id.example.com")
                .subject("sub-2")
                .email(Some(EMAIL.to_owned()))
                .email_verified(true)
                .build(),
        )
        .await
        .unwrap();
    assert_eq!(created, linked);
    missing(server.confirm(&first)).await;
    server.close().await;
}

#[tokio::test]
async fn unconfirmed_sign_up_cannot_join_an_org_by_unique_name() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    let administrator = server.administrator().await;
    answer(
        server.signup(
            "pending@example.com",
            "pending-person",
            json!({"name":"Pending"}),
        ),
        StatusCode::CREATED,
    )
    .await;
    let add = || {
        server
            .request(Method::POST, "/v1/namespaces/team/people")
            .bearer_auth(administrator["access_token"].as_str().unwrap())
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({"name":"Pending"}))
    };
    let refused = answer(add(), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(refused["code"], "person.username_required");
    let code = code(&server.mail(1).await);
    answer(server.confirm(&code), StatusCode::CREATED).await;
    answer(add(), StatusCode::CREATED).await;
    server.close().await;
}

#[tokio::test]
async fn ambiguous_name_omits_pending_sign_up_until_confirmation() {
    let server = SignUpServer::start(|config| config.identity.sign_up = SignUpMode::Open).await;
    let administrator = server.administrator().await;
    for (count, username) in [(1, "first"), (2, "second")] {
        answer(
            server.signup(
                &format!("{username}@example.com"),
                username,
                json!({"name":"Shared Name"}),
            ),
            StatusCode::CREATED,
        )
        .await;
        answer(
            server.confirm(&code(&server.mail(count).await)),
            StatusCode::CREATED,
        )
        .await;
    }
    answer(
        server.signup(
            "pending@example.com",
            "pending-person",
            json!({"name":"Shared Name"}),
        ),
        StatusCode::CREATED,
    )
    .await;
    let add = || {
        server
            .request(Method::POST, "/v1/namespaces/team/people")
            .bearer_auth(administrator["access_token"].as_str().unwrap())
            .json(&json!({"name":"Shared Name"}))
    };
    let choices = answer(add(), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(choices["errors"].as_array().unwrap().len(), 2);
    assert!(!choices.to_string().contains("pending-person"));
    answer(
        server.confirm(&code(&server.mail(3).await)),
        StatusCode::CREATED,
    )
    .await;
    let choices = answer(add(), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(choices["errors"].as_array().unwrap().len(), 3);
    assert!(choices.to_string().contains("pending-person"));
    server.close().await;
}

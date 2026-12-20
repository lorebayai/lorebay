use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use axum::extract::FromRef;
use chrono::{DateTime, Utc};
use lorebay_auth::{
    AccountInbound, AuthState, NewAccount, NewSetupLink, OrgRole, PasswordSet, PreparedPassword,
    SetupLinkGiven, SignUpMode, create_setup_link, default_account_store, delete_account,
    prepare_password, set_password_in,
};
use lorebay_server::{Server, ServerBuilder, ServerConfig};
use lorebay_types::Secret;
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::auth_boundary::SESSION_DEVICE;
use crate::helpers::Fixture;
use crate::listeners::{configure, serve};

const EMAIL: &str = "alice@example.com";
const PASSWORD: &str = "café station password";
const REPLACEMENT: &str = "the replacement password";

#[tokio::test]
async fn password_sign_in_checks_the_stored_hash() {
    let (fixture, serving, internal, auth) = start(|builder, _| builder).await;
    let account = create_account(&auth).await;
    let client = Client::builder().no_proxy().build().unwrap();
    let attempt = async |login: &str, password: &str, address: u8| {
        sign_in(&client, internal, login, password, address).await
    };

    for login in ["alice", " alice "] {
        assert_signed_in(attempt(login, "cafe\u{301} station password", 1).await);
    }
    let failure = failed(attempt("alice", "wrong password", 1).await).await;
    assert_eq!(failed(attempt("unknown", PASSWORD, 1).await).await, failure);
    assert_eq!(failed(attempt(EMAIL, PASSWORD, 1).await).await, failure);

    let unchanged = prepare(&auth, account, PASSWORD).await;
    assert_signed_in(attempt("alice", PASSWORD, 1).await);
    assert_eq!(
        apply(&auth, account, &unchanged).await,
        PasswordSet::Unchanged
    );
    let replacement = prepare(&auth, account, REPLACEMENT).await;
    assert_eq!(
        apply(&auth, account, &replacement).await,
        PasswordSet::Changed
    );
    assert_signed_in(attempt("alice", REPLACEMENT, 1).await);
    assert_eq!(failed(attempt("alice", PASSWORD, 1).await).await, failure);

    AccountInbound::new(auth.clone())
        .change_account_email(account, EMAIL, DateTime::<Utc>::from(auth.clock.now()))
        .await
        .unwrap();
    assert_signed_in(attempt(" Alice@Example.COM ", REPLACEMENT, 1).await);
    for index in 0..9 {
        let login = if index % 2 == 0 {
            " Alice@EXAMPLE.com "
        } else {
            EMAIL
        };
        assert_eq!(
            failed(attempt(login, "wrong password", index + 10).await).await,
            failure
        );
    }
    let locked = attempt("ALICE@example.com", REPLACEMENT, 30).await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        locked.json::<Value>().await.unwrap()["code"],
        "sign_in.locked"
    );
    stop(fixture, serving).await;
}

#[tokio::test]
async fn deleted_account_has_no_password() {
    let (fixture, serving, internal, auth) = start(|builder, _| builder).await;
    let account = create_account(&auth).await;
    let client = Client::builder().no_proxy().build().unwrap();
    assert_signed_in(sign_in(&client, internal, "alice", PASSWORD, 1).await);
    delete_account(&auth, account).await.unwrap();
    failed(sign_in(&client, internal, "alice", PASSWORD, 1).await).await;
    stop(fixture, serving).await;
}

#[tokio::test]
async fn password_sign_in_succeeds_when_host_supplies_default_account_store() {
    let (fixture, serving, internal, auth) =
        start(|builder, config| builder.account_store(default_account_store(&config.identity)))
            .await;
    create_account(&auth).await;
    let client = Client::builder().no_proxy().build().unwrap();
    let response = sign_in(&client, internal, "alice", PASSWORD, 1).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let session = response.json::<Value>().await.unwrap();
    assert_eq!(session["outcome"], "done");
    assert_eq!(session["session"]["method"], "password");
    stop(fixture, serving).await;
}

#[tokio::test]
async fn setup_link_creates_a_database_account() {
    let (fixture, serving, internal, auth) = start(|builder, config| {
        assert_eq!(config.identity.sign_up, SignUpMode::InviteOnly);
        builder
    })
    .await;
    let client = Client::builder().no_proxy().build().unwrap();
    let link = give_link(&auth, None).await;
    let invited =
        signed_up(sign_up(&client, internal, &link, "ren", "réne@example.com").await).await;
    let repeated = sign_up(&client, internal, &link, "ren-again", "new@example.com").await;
    assert_problem(repeated, StatusCode::CONFLICT, "setup_link.ended").await;

    create_account(&auth).await;
    let other = sign_in(&client, internal, "alice", PASSWORD, 1)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let refused = accept_link(&client, internal, &other, &link).await;
    assert_problem(refused, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_joined(accept_link(&client, internal, &invited, &link).await, "ren").await;
    assert_signed_in(sign_in(&client, internal, "ren", PASSWORD, 1).await);
    failed(sign_in(&client, internal, "réne@example.com", PASSWORD, 1).await).await;

    check_addressed_sign_up(&auth, &client, internal).await;
    stop(fixture, serving).await;
}

async fn check_addressed_sign_up(auth: &AuthState, client: &Client, internal: SocketAddr) {
    let named = give_link(auth, Some("Réne@example.com".into())).await;
    let wrong = sign_up(client, internal, &named, "rene", "other@example.com").await;
    assert_problem(wrong, StatusCode::FORBIDDEN, "sign_up.not_allowed").await;
    let invited = signed_up(
        sign_up(
            client,
            internal,
            &named,
            "rene",
            " Re\u{301}NE@EXAMPLE.COM ",
        )
        .await,
    )
    .await;
    assert_eq!(invited["email"], "réne@example.com");
    assert_signed_in(sign_in(client, internal, "RE\u{301}NE@example.com", PASSWORD, 1).await);
    assert_joined(
        accept_link(client, internal, &invited, &named).await,
        "rene",
    )
    .await;

    let duplicate = give_link(auth, None).await;
    let response = sign_up(client, internal, &duplicate, "ren-next", "réne@example.com").await;
    let body = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(body["errors"][0]["field"], "email");
    assert_eq!(
        body["errors"][0]["detail"],
        "An account already uses this address."
    );
}

async fn give_link(auth: &AuthState, email: Option<String>) -> SetupLinkGiven {
    create_setup_link(
        auth,
        NewSetupLink::builder()
            .tenant_id(Uuid::parse_str(auth.org_tenant.get().unwrap()).unwrap())
            .role(OrgRole::Member)
            .email(email)
            .build(),
    )
    .await
    .unwrap()
}

async fn sign_up(
    client: &Client,
    internal: SocketAddr,
    link: &SetupLinkGiven,
    username: &str,
    email: &str,
) -> Response {
    client
        .post(format!("http://{internal}/v1/me/account"))
        .header("Lorebay-Client-Address", "192.0.2.1")
        .header("Lorebay-Device", SESSION_DEVICE)
        .json(&json!({
            "code": link.code,
            "email": email,
            "name": "Ren Park",
            "password": Secret::from(PASSWORD),
            "time_zone": "Asia/Seoul",
            "username": username
        }))
        .send()
        .await
        .unwrap()
}

async fn signed_up(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["outcome"], "done");
    assert_eq!(body["email_confirmation"], "not_needed");
    assert_eq!(body["session"]["method"], "password");
    assert_eq!(body["sign_up"].as_str().unwrap().len(), 43);
    for field in ["access_token", "refresh_token", "expires_at"] {
        assert!(
            body[field].as_str().is_some_and(|value| !value.is_empty()),
            "{field}"
        );
    }
    body
}

async fn accept_link(
    client: &Client,
    internal: SocketAddr,
    session: &Value,
    link: &SetupLinkGiven,
) -> Response {
    client
        .post(format!("http://{internal}/v1/namespaces/team/people"))
        .bearer_auth(session["access_token"].as_str().unwrap())
        .json(&json!({"setup_link":link.id, "revision":link.revision, "code":link.code}))
        .send()
        .await
        .unwrap()
}

async fn assert_joined(response: Response, username: &str) {
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response.json::<Value>().await.unwrap()["person"]["username"],
        username
    );
}

async fn assert_problem(response: Response, status: StatusCode, code: &str) -> Value {
    assert_eq!(response.status(), status);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["code"], code);
    body
}

async fn start(
    build_host: impl FnOnce(ServerBuilder, &ServerConfig) -> ServerBuilder,
) -> (
    Fixture,
    JoinHandle<anyhow::Result<()>>,
    SocketAddr,
    AuthState,
) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let auth = Arc::new(OnceLock::new());
    let captured = Arc::clone(&auth);
    let builder = build_host(Server::builder(fixture.config.clone()), &fixture.config);
    let (serving, (_, internal, _)) = serve(builder.initialize(move |state| {
        captured.set(AuthState::from_ref(state)).unwrap();
        Ok(())
    }))
    .await;
    (fixture, serving, internal, auth.get().unwrap().clone())
}

async fn stop(fixture: Fixture, serving: JoinHandle<anyhow::Result<()>>) {
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn create_account(auth: &AuthState) -> Uuid {
    auth.account_store()
        .create(
            None,
            NewAccount::builder()
                .username("alice")
                .email(Some(EMAIL.to_owned()))
                .password(Some(Secret::from(PASSWORD.to_owned())))
                .build(),
        )
        .await
        .unwrap()
        .parse()
        .unwrap()
}

async fn prepare(auth: &AuthState, account: Uuid, password: &str) -> PreparedPassword {
    prepare_password(auth, Some(account), Secret::from(password.to_owned()))
        .await
        .unwrap()
}

async fn apply(auth: &AuthState, account: Uuid, prepared: &PreparedPassword) -> PasswordSet {
    let transaction = auth.database.begin_write().await.unwrap();
    let outcome = set_password_in(&transaction, account, prepared)
        .await
        .unwrap();
    auth.database.commit_write(transaction).await.unwrap();
    outcome
}

async fn sign_in(
    client: &Client,
    internal: SocketAddr,
    login: &str,
    password: &str,
    address: u8,
) -> Response {
    client
        .post(format!("http://{internal}/v1/me/sessions"))
        .header("Lorebay-Client-Address", format!("192.0.2.{address}"))
        .header("Lorebay-Device", SESSION_DEVICE)
        .json(&json!({"method":"password","login":login,"password":Secret::from(password)}))
        .send()
        .await
        .unwrap()
}

async fn failed(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["code"], "sign_in.failed");
    body
}

fn assert_signed_in(response: Response) {
    assert_eq!(response.status(), StatusCode::CREATED);
}

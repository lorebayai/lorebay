use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use axum::extract::FromRef;
use chrono::{DateTime, Utc};
use lorebay_auth::{
    AccountInbound, AuthState, NewAccount, PasswordSet, PreparedPassword, default_account_store,
    delete_account, prepare_password, set_password_in,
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

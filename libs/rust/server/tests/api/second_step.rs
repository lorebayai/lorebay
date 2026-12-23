use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use axum::Router;
use axum::routing::get;
use futures_util::future::{BoxFuture, ready};
use lorebay_auth::{
    AccountChangeError, AccountFeature, AccountFlow, AccountInbound, AccountStore,
    AccountStoreCapabilities, AuthState, DatabaseAccounts, EmailChange, EmailChangeReason,
    EndedCounts, FlowMode, NewAccount, OutsideIdentity, PasswordChangeReason, PersonAccount,
    SecondStep, SecondStepPass, WaysToSignIn, default_account_store,
};
use lorebay_http::IdempotencyKey;
use lorebay_server::{AppState, HostRoute, Listener};
use lorebay_types::{Secret, Surface, Unsupported};
use reqwest::{Client, Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::Value;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::database_accounts::{assert_problem, create_account, sign_in, start, stop};
use crate::helpers::Fixture;

const HELD: &str = "session.second_step_required";

#[tokio::test]
async fn held_session_reaches_only_second_step_routes_and_sign_out() {
    let store = Arc::new(StepStore::new(true));
    let server = Served::start(&store).await;
    create_account(&server.auth).await;

    let session = server.sign_in().await;
    for (method, path) in [
        (Method::GET, "/v1/ordinary/value"),
        (Method::GET, "/v1/closed/value"),
        (Method::DELETE, "/v1/me/sessions/others"),
    ] {
        let refused = server.call(method, path, &session).await;
        assert_problem(refused, StatusCode::FORBIDDEN, HELD).await;
    }
    let step = server.call(Method::GET, "/v1/step/value", &session).await;
    assert_eq!(step.status(), StatusCode::OK);
    for path in ["/v1/me/sessions/current", "/v1/sign-in"] {
        let session = server.sign_in().await;
        let signed_out = server.call(Method::DELETE, path, &session).await;
        assert_eq!(signed_out.status(), StatusCode::OK, "{path}");
    }
    server.stop().await;
}

#[tokio::test]
async fn session_is_served_only_while_store_and_record_say_passed() {
    let store = Arc::new(StepStore::new(true));
    let server = Served::start(&store).await;
    let account = create_account(&server.auth).await;
    let session = server.sign_in().await;
    let ordinary = async || {
        server
            .call(Method::GET, "/v1/ordinary/value", &session)
            .await
    };

    store.answer(SecondStep::Passed);
    assert_problem(ordinary().await, StatusCode::FORBIDDEN, HELD).await;
    AccountInbound::new(server.auth.clone())
        .change_session(account, session.id, SecondStepPass::Passed)
        .await
        .unwrap();
    assert_eq!(ordinary().await.status(), StatusCode::OK);
    let listed = server
        .call(Method::GET, "/v1/me/sessions", &session)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(listed["items"][0]["second_step_passed_at"].is_string());
    store.answer(SecondStep::Required);
    assert_problem(ordinary().await, StatusCode::FORBIDDEN, HELD).await;
    store.fail();
    let failed = ordinary().await;
    assert_problem(failed, StatusCode::INTERNAL_SERVER_ERROR, "server.internal").await;
    store.answer(SecondStep::Required);
    mark_passkey(&server.auth, session.id).await;
    assert_eq!(ordinary().await.status(), StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn session_is_served_without_asking_when_store_offers_no_second_step() {
    let store = Arc::new(StepStore::new(false));
    let server = Served::start(&store).await;
    create_account(&server.auth).await;
    let session = server.sign_in().await;

    let served = server
        .call(Method::GET, "/v1/ordinary/value", &session)
        .await;
    assert_eq!(served.status(), StatusCode::OK);
    assert_eq!(store.asked.load(Ordering::SeqCst), 0);
    server.stop().await;
}

struct Session {
    id: Uuid,
    bearer: Secret<String>,
}

struct Served {
    fixture: Fixture,
    serving: JoinHandle<Result<()>>,
    internal: SocketAddr,
    auth: AuthState,
    client: Client,
}

impl Served {
    async fn start(store: &Arc<StepStore>) -> Self {
        let store = Arc::clone(store);
        let (fixture, serving, internal, auth) = start(move |builder, config| {
            *store.inner.lock().unwrap() = Some(default_account_store(&config.identity));
            builder.account_store(store).routes(vec![
                probe("/v1/ordinary", None, false),
                probe("/v1/closed", Some(Surface("unreleased")), false),
                probe("/v1/step", None, true),
            ])
        })
        .await;
        let client = Client::builder().no_proxy().build().unwrap();
        Self {
            fixture,
            serving,
            internal,
            auth,
            client,
        }
    }

    async fn sign_in(&self) -> Session {
        let body = sign_in(
            &self.client,
            self.internal,
            "alice",
            "café station password",
            1,
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
        Session {
            id: body["session"]["id"].as_str().unwrap().parse().unwrap(),
            bearer: body["access_token"].as_str().unwrap().to_owned().into(),
        }
    }

    async fn call(&self, method: Method, path: &str, session: &Session) -> Response {
        self.client
            .request(method, format!("http://{}{path}", self.internal))
            .bearer_auth(session.bearer.expose())
            .send()
            .await
            .unwrap()
    }

    async fn stop(self) {
        stop(self.fixture, self.serving).await;
    }
}

fn probe(path: &'static str, surface: Option<Surface>, second_step: bool) -> HostRoute {
    let handler = |_: PersonAccount| async { "reached" };
    HostRoute::builder()
        .listener(Listener::Internal)
        .path(path)
        .router(Router::<AppState>::new().route("/value", get(handler)))
        .surface(surface)
        .second_step(second_step)
        .build()
}

async fn mark_passkey(auth: &AuthState, session: Uuid) {
    let write = auth.database.begin_write().await.unwrap();
    let update = Query::update()
        .table(Alias::new("session"))
        .value(Alias::new("method"), "passkey")
        .and_where(Expr::col(Alias::new("id")).eq(session))
        .to_owned();
    write.execute(&update).await.unwrap();
    auth.database.commit_write(write).await.unwrap();
}

/// The database account store, offering the second step with a switchable answer.
struct StepStore {
    inner: Mutex<Option<Arc<dyn AccountStore>>>,
    offered: bool,
    answer: Mutex<Option<SecondStep>>,
    asked: AtomicUsize,
}

impl StepStore {
    fn new(offered: bool) -> Self {
        Self {
            inner: Mutex::new(None),
            offered,
            answer: Mutex::new(Some(SecondStep::Required)),
            asked: AtomicUsize::new(0),
        }
    }

    fn answer(&self, answer: SecondStep) {
        *self.answer.lock().unwrap() = Some(answer);
    }

    fn fail(&self) {
        *self.answer.lock().unwrap() = None;
    }

    fn inner(&self) -> Arc<dyn AccountStore> {
        self.inner.lock().unwrap().clone().unwrap()
    }
}

impl AccountStore for StepStore {
    fn capabilities(&self) -> AccountStoreCapabilities {
        let mut capabilities = self.inner().capabilities();
        if self.offered {
            capabilities.features.push(AccountFeature::SecondStep);
        }
        capabilities
    }

    fn second_step<'a>(
        &'a self,
        _: Option<&'a Secret<String>>,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<SecondStep>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let answer = *self.answer.lock().unwrap();
        Box::pin(async move { answer.context("the store failed") })
    }

    fn change_email<'a>(
        &'a self,
        _: Option<&'a Secret<String>>,
        _: &'a str,
        _: &'a str,
        _: Option<&'a str>,
        _: IdempotencyKey,
        _: EmailChangeReason,
    ) -> BoxFuture<'a, Result<EmailChange, AccountChangeError>> {
        Box::pin(ready(Err(AccountChangeError::Unsupported)))
    }

    fn check_password<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        username: &'a str,
        password: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        let inner = self.inner();
        Box::pin(async move { inner.check_password(credential, username, password).await })
    }

    fn create<'a>(
        &'a self,
        credential: Option<&'a Secret<String>>,
        account: NewAccount,
    ) -> BoxFuture<'a, Result<String>> {
        let inner = self.inner();
        Box::pin(async move { inner.create(credential, account).await })
    }

    fn database_accounts(self: Arc<Self>) -> Option<Arc<DatabaseAccounts>> {
        self.inner().database_accounts()
    }

    fn delete<'a>(
        &'a self,
        _: Option<&'a Secret<String>>,
        _: &'a OutsideIdentity,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Err(Unsupported("account store").into())))
    }

    fn end_other_sessions<'a>(
        &'a self,
        _: Option<&'a Secret<String>>,
        _: &'a str,
        _: IdempotencyKey,
    ) -> BoxFuture<'a, Result<(), AccountChangeError>> {
        Box::pin(ready(Err(AccountChangeError::Unsupported)))
    }

    fn flow_mode(&self, flow: AccountFlow) -> Option<FlowMode> {
        self.inner().flow_mode(flow)
    }

    fn set_password<'a>(
        &'a self,
        _: Option<&'a Secret<String>>,
        _: &'a str,
        _: Secret<String>,
        _: Option<&'a str>,
        _: IdempotencyKey,
        _: PasswordChangeReason,
    ) -> BoxFuture<'a, Result<EndedCounts, AccountChangeError>> {
        Box::pin(ready(Err(AccountChangeError::Unsupported)))
    }

    fn start_recovery<'a>(
        &'a self,
        _: Option<&'a Secret<String>>,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Err(Unsupported("account store").into())))
    }

    fn ways_to_sign_in<'a>(
        &'a self,
        _: &'a str,
    ) -> BoxFuture<'a, Result<WaysToSignIn, AccountChangeError>> {
        Box::pin(ready(Err(AccountChangeError::Unsupported)))
    }
}
